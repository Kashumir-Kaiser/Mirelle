//! Storage and process boundary. Document bytes are only parsed in mirelle-worker.
mod files;
mod intake;
mod job;
#[cfg(feature = "lab-counters")]
pub mod lab;
#[cfg(unix)]
#[path = "unix.rs"]
mod platform;
#[cfg(windows)]
#[path = "windows/mod.rs"]
mod platform;
mod process;
mod review;
#[cfg(test)]
mod testing;

use files::{Directory, Session};
pub use intake::{Intake, Row, selection_size};
pub use job::{Job, Progress};
use mirelle_core::{Code, Result, names, state::Ticket};
pub use mirelle_wire::Crop;
pub use review::{Comparison, Preview, Review, SavedFolder};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

static NEXT: AtomicU64 = AtomicU64::new(1);

#[derive(Clone)]
pub struct Broker {
    session: Arc<Session>,
    busy: Arc<AtomicBool>,
}

struct Reservation(Arc<AtomicBool>);
impl Drop for Reservation {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Broker {
    /// Cache is a private subdirectory whose parent exists. Protected roots
    /// include user settings, package storage and the installation directory.
    pub fn open(cache: &Path, worker: &Path, protected: &[PathBuf]) -> Result<Self> {
        if !worker.is_absolute() {
            return Err(Code::Worker);
        }
        Ok(Self {
            session: Session::open(cache, worker, protected)?,
            busy: Arc::new(AtomicBool::new(false)),
        })
    }

    fn reserve(&self) -> Result<Reservation> {
        if self.busy.swap(true, Ordering::AcqRel) {
            return Err(Code::Busy);
        }
        Ok(Reservation(self.busy.clone()))
    }

    fn next_id(&self) -> u64 {
        NEXT.fetch_add(1, Ordering::Relaxed)
    }
    pub fn job(&self, revision: u64, compare: bool) -> Job {
        Job::new(
            Ticket {
                job: self.next_id(),
                revision,
            },
            compare,
        )
    }
    pub fn cleanup_pending(&self) -> bool {
        self.session.pending()
    }

    fn parent(&self, path: &Path) -> Result<Directory> {
        platform::valid_location(path)?;
        let dir = Directory::new(path.parent().ok_or(Code::Destination)?)?;
        for &blocked in &self.session.protected {
            if dir.contains(blocked)? {
                return Err(Code::Destination);
            }
        }
        if dir.id().volume != self.session.cache_id.volume {
            return Err(Code::WrongVolume);
        }
        Ok(dir)
    }

    pub fn export(
        &self,
        path: &Path,
        snapshot: &mirelle_core::diagnostics::Snapshot,
    ) -> Result<()> {
        let snapshot = snapshot.as_str();
        if snapshot.is_empty() || snapshot.len() > 96 * 1024 {
            return Err(Code::Limit);
        }
        let leaf = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or(Code::BadName)?;
        names::validate(leaf, None)?;
        if !leaf.to_ascii_lowercase().ends_with(".jsonl") {
            return Err(Code::BadName);
        }
        let dir = self.parent(path)?;
        let folder = self.session.folder()?;
        let staging = folder.path.join("log");
        #[cfg(windows)]
        {
            platform::export_log(&dir, &staging, leaf, snapshot.as_bytes())
        }
        #[cfg(unix)]
        {
            use std::io::Write;
            let mut output = std::fs::File::create_new(&staging)?;
            output.write_all(snapshot.as_bytes())?;
            output.sync_all()?;
            drop(output);
            let handle = platform::seal(&staging, false)?;
            dir.publish(&staging, leaf, false, &handle)
        }
    }
}
