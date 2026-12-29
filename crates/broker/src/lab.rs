//! Test-only numeric job counters. No observers, paths or persistent records.
//! One synchronous benchmark runs on a single broker thread. The real worker
//! and the release desktop do not request this feature.
use mirelle_core::{Code, Result};

#[cfg(windows)]
use windows_sys::Win32::System::Threading::*;

/// Cumulative CPU time converted to 100 ns on both supported systems.
#[derive(Default)]
struct Snapshot {
    parent: u64,
    #[cfg(unix)]
    waited: u64,
}
#[cfg(unix)]
fn snapshot() -> Result<Snapshot> {
    fn time(v: libc::timeval) -> u64 {
        v.tv_sec as u64 * 10_000_000 + v.tv_usec as u64 * 10
    }
    fn usage(which: libc::c_int) -> Result<u64> {
        let mut snapshot = std::mem::MaybeUninit::uninit();
        // SAFETY: the OS fills the full rusage on success.
        if unsafe { libc::getrusage(which, snapshot.as_mut_ptr()) } != 0 {
            return Err(Code::Internal);
        }
        let r = unsafe { snapshot.assume_init() };
        Ok(time(r.ru_utime) + time(r.ru_stime))
    }
    Ok(Snapshot {
        parent: usage(libc::RUSAGE_SELF)?,
        waited: usage(libc::RUSAGE_CHILDREN)?,
    })
}

#[cfg(windows)]
fn snapshot() -> Result<Snapshot> {
    use windows_sys::Win32::Foundation::FILETIME;
    let mut created = FILETIME::default();
    let mut exited = created;
    let mut user = created;
    let mut kernel = created;
    // SAFETY: all pointers address distinct writable FILETIME records.
    if unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    } == 0
    {
        return Err(Code::Internal);
    }
    let time = |v: FILETIME| u64::from(v.dwHighDateTime) << 32 | u64::from(v.dwLowDateTime);
    Ok(Snapshot {
        parent: time(user) + time(kernel),
    })
}

/// The exact Job Object values are available on Windows only. Multiple
/// invocations for one request are sequential. Peak memory is their maximum.
#[derive(Clone, Copy, Debug, Default)]
pub struct Usage {
    pub parent_cpu_100ns: u64,
    pub worker_cpu_100ns: u64,
    pub on_windows: Option<WindowsJobs>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsJobs {
    pub jobs: u32,
    pub processes: u32,
    pub peak_commit: usize,
    pub read_bytes: u64,
    pub written_bytes: u64,
}

#[cfg(any(windows, test))]
impl Usage {
    fn add(&mut self, processes: u32, peak: usize, cpu: u64, read: u64, written: u64) {
        let record = self.on_windows.get_or_insert_default();
        record.jobs += 1;
        record.processes += processes;
        record.peak_commit = record.peak_commit.max(peak);
        record.read_bytes += read;
        record.written_bytes += written;
        self.worker_cpu_100ns += cpu;
    }
}

#[cfg(windows)]
thread_local! {
    static CURRENT: std::cell::Cell<Option<Usage>> = const { std::cell::Cell::new(None) };
}

#[cfg(windows)]
pub(crate) fn finished(job: &std::os::windows::io::OwnedHandle) -> Result<()> {
    use std::{mem::size_of_val, os::windows::io::AsRawHandle, ptr::null_mut};
    use windows_sys::Win32::System::JobObjects::*;
    let Some(mut usage) = CURRENT.get() else {
        return Ok(());
    };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    let mut totals = JOBOBJECT_BASIC_AND_IO_ACCOUNTING_INFORMATION::default();
    // SAFETY: the job is still owned by the caller and already quiescent.
    // Each buffer's type and size correspond to its information class.
    if unsafe {
        QueryInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&mut limits as *mut JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            size_of_val(&limits) as u32,
            null_mut(),
        ) == 0
            || QueryInformationJobObject(
                job.as_raw_handle(),
                JobObjectBasicAndIoAccountingInformation,
                (&mut totals as *mut JOBOBJECT_BASIC_AND_IO_ACCOUNTING_INFORMATION).cast(),
                size_of_val(&totals) as u32,
                null_mut(),
            ) == 0
    } {
        return Err(Code::Internal);
    }
    let counts = totals.BasicInfo;
    if limits.JobMemoryLimit != mirelle_core::JOB_MEMORY
        || !(1..=mirelle_core::JOB_MEMORY).contains(&limits.PeakJobMemoryUsed)
        || counts.ActiveProcesses != 0
        || counts.TotalProcesses == 0
        || counts.TotalKernelTime < 0
        || counts.TotalUserTime < 0
    {
        return Err(Code::Isolation);
    }
    usage.add(
        counts.TotalProcesses,
        limits.PeakJobMemoryUsed,
        counts.TotalUserTime as u64 + counts.TotalKernelTime as u64,
        totals.IoInfo.ReadTransferCount,
        totals.IoInfo.WriteTransferCount,
    );
    CURRENT.set(Some(usage));
    Ok(())
}

/// Deliberately non-Send. The start and stop must bracket a single request
/// on the same thread as the instrumented worker launches.
pub struct Meter {
    start: Snapshot,
    _thread: std::marker::PhantomData<std::rc::Rc<()>>,
}

impl Meter {
    pub fn start() -> Result<Self> {
        let start = snapshot()?;
        #[cfg(windows)]
        {
            if CURRENT.get().is_some() {
                return Err(Code::Internal);
            }
            CURRENT.set(Some(Usage::default()));
        }
        Ok(Self {
            start,
            _thread: std::marker::PhantomData,
        })
    }

    pub fn stop(self) -> Result<Usage> {
        let end = snapshot()?;
        let parent = end
            .parent
            .checked_sub(self.start.parent)
            .ok_or(Code::Internal)?;
        #[cfg(unix)]
        let result = Usage {
            parent_cpu_100ns: parent,
            worker_cpu_100ns: end
                .waited
                .checked_sub(self.start.waited)
                .ok_or(Code::Internal)?,
            on_windows: None,
        };
        #[cfg(windows)]
        let result = Usage {
            parent_cpu_100ns: parent,
            ..CURRENT.take().ok_or(Code::Internal)?
        };
        Ok(result)
    }
}

#[cfg(windows)]
impl Drop for Meter {
    fn drop(&mut self) {
        CURRENT.set(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peaks_are_not_summed_across_sequential_jobs() {
        let mut counts = Usage::default();
        counts.add(1, 200, 990, 300, 500);
        counts.add(2, 600, 1400, 123, 404);
        counts.add(1, 400, 10, 20, 30);
        let jobs = counts.on_windows.unwrap();
        assert_eq!((jobs.jobs, jobs.processes), (3, 4));
        assert_eq!(jobs.peak_commit, 600);
        assert_eq!((jobs.read_bytes, jobs.written_bytes), (443, 934));
        assert_eq!(counts.worker_cpu_100ns, 2400);
    }

    #[test]
    fn no_launch_does_not_create_a_job_measurement() {
        for _ in 0..2 {
            let meter = Meter::start().unwrap();
            #[cfg(windows)]
            assert!(Meter::start().is_err());
            assert!(meter.stop().unwrap().on_windows.is_none());
        }
    }
}
