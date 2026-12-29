//! A single reusable, top-down BGRA DIB and an event-driven frame clock.
use crate::atlas::{Atlas, Scale};
use mirelle_core::{
    Code, Result,
    motion::{Bounds, Player, Pose},
};
use std::{mem::size_of, ptr::null_mut, time::Instant};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};

include!(concat!(env!("OUT_DIR"), "/table.rs"));
const ART: Atlas<'static> = Atlas {
    strips: include_bytes!(concat!(env!("OUT_DIR"), "/strips.bin")),
    index: include_bytes!(concat!(env!("OUT_DIR"), "/index.bin")),
};

pub(super) fn work_area() -> Bounds {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return Bounds {
                x: 0,
                y: 0,
                width: GetSystemMetrics(SM_CXSCREEN).max(1),
                height: GetSystemMetrics(SM_CYSCREEN).max(1),
            };
        }
    }
    let a = info.rcWork;
    Bounds {
        x: a.left,
        y: a.top,
        width: (a.right - a.left).max(1),
        height: (a.bottom - a.top).max(1),
    }
}

pub(super) fn system_animation() -> bool {
    let mut enabled = 0i32;
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut enabled as *mut i32).cast(),
            0,
        ) != 0
            && enabled != 0
    }
}

// Wine 10's X11 driver sends the layered window with XShmPutImage, then
// XFlush returns before the server has finished reading the shared image.
// The following update can clear it mid-transfer. Neither GdiFlush nor
// Wine's DwmFlush stub waits for the server. In winex11.drv this read-only
// query makes XGetScreenSaver on the same gdi_display connection. The
// reply orders all earlier transfers. We never change or use the setting.
// See docs/animation-investigation.md for the driver sources and controls.
fn finish_x11_transfer() -> Result<()> {
    let mut enabled = 0i32;
    // SAFETY: SPI_GETSCREENSAVEACTIVE writes one BOOL. No persistent change.
    if unsafe {
        SystemParametersInfoW(
            SPI_GETSCREENSAVEACTIVE,
            0,
            (&mut enabled as *mut i32).cast(),
            0,
        )
    } == 0
    {
        return Err(Code::Art);
    }
    Ok(())
}

struct Surface {
    memory: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u8,
    scale: Scale,
}
impl Surface {
    fn create(side: usize) -> Result<Self> {
        let scale = Scale::new(side).ok_or(Code::Art)?;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: side as i32,
                biHeight: -(side as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: a successful DIB owns side*side*4 bytes, top-down. Restore
        // the stock bitmap before releasing either GDI object.
        unsafe {
            let memory = CreateCompatibleDC(null_mut());
            if memory.is_null() {
                return Err(Code::Art);
            }
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(memory, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                DeleteDC(memory);
                return Err(Code::Art);
            }
            let previous = SelectObject(memory, bitmap);
            if previous.is_null() {
                DeleteObject(bitmap);
                DeleteDC(memory);
                return Err(Code::Art);
            }
            Ok(Self {
                memory,
                bitmap,
                previous,
                bits: bits.cast(),
                scale,
            })
        }
    }
    fn draw(&mut self, frame: (Pose, u8), region: Option<[i32; 4]>) -> Result<()> {
        if frame.1 >= frame.0.frames() {
            return Err(Code::Art);
        }
        let number = START[frame.0 as usize] + frame.1 as usize;
        let dim = self.scale.side();
        // Synchronize only if GDI still has a batched operation on this DIB.
        if unsafe { GdiFlush() } == 0 {
            return Err(Code::Art);
        }
        // SAFETY: the selected top-down DIB owns dim*dim BGRA pixels and
        // no GDI operation can touch this buffer while we have the slice.
        let out = unsafe { std::slice::from_raw_parts_mut(self.bits, dim * dim * 4) };
        match region {
            Some(rect) => self.scale.draw_region(ART, number, out, rect),
            None => self.scale.draw(ART, number, out),
        }
        .ok_or(Code::Art)
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.memory, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.memory);
        }
    }
}

pub(super) struct Pet {
    hwnd: HWND,
    surface: Option<Surface>,
    bounds: Bounds,
    player: Player,
    start: Instant,
    visible: bool,
    animate: bool,
    wine_x11: bool,
    shown: Option<(Pose, u8)>,
    #[cfg(test)]
    pub(super) trial: MotionTrial,
}
#[cfg(test)]
#[derive(Default)]
pub(super) struct MotionTrial {
    pub system_allows: Option<bool>,
    pub refuse_timer: bool,
    pub missing_art: bool,
    since: Option<Instant>,
    submissions: Vec<Submission>,
}

#[cfg(test)]
struct Submission {
    drawing: (Pose, u8),
    begin: u128,
    ready: u128,
    submitted: u128,
    complete: u128,
    pixels: usize,
}

impl Pet {
    pub(super) fn new(hwnd: HWND, dpi: u32) -> Self {
        Self {
            hwnd,
            surface: None,
            bounds: work_area().pet(dpi),
            player: Player::default(),
            start: Instant::now(),
            visible: false,
            animate: system_animation(),
            // The window already exists. Check the active display driver
            // once without loading it. Native Windows skips the workaround.
            wine_x11: super::wine_x11(),
            shown: None,
            #[cfg(test)]
            trial: MotionTrial::default(),
        }
    }
    fn now(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }
    fn render(&mut self) -> Result<()> {
        if !self.visible || self.shown == Some(self.player.drawing()) {
            return Ok(());
        }
        #[cfg(test)]
        let begin = self.trial.since.map(|t| t.elapsed().as_micros());
        let side = self.bounds.width as usize;
        if self.surface.as_ref().is_none_or(|s| s.scale.side() != side) {
            self.surface = Some(Surface::create(side)?);
            self.shown = None;
        }
        let surface = self.surface.as_mut().ok_or(Code::Art)?;
        // Drawing mutates the retained pixels. If decoding, submitting or
        // waiting for the display fails, the next update must start fresh.
        let previous = self.shown.take();
        #[cfg(test)]
        if self.trial.missing_art {
            // A nonexistent frame must fail in the real drawing path.
            return surface.draw((Pose::Read, Pose::Read.frames()), None);
        }
        let (pose, frame) = self.player.drawing();
        // Compute the delta from the last successful submission. A skipped
        // timer or an interrupted gesture need not have an adjacent index.
        let region = previous.and_then(|(old_pose, old_frame)| {
            let from = START[old_pose as usize] + old_frame as usize;
            let to = START[pose as usize] + frame as usize;
            surface.scale.changed_rect(ART, from, to)
        });
        surface.draw((pose, frame), region)?;
        let dirty = region.map(|[left, top, right, bottom]| RECT {
            left,
            top,
            right,
            bottom,
        });
        let dest = POINT {
            x: self.bounds.x,
            y: self.bounds.y,
        };
        let size = SIZE {
            cx: side as i32,
            cy: side as i32,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let source = POINT::default();
        let update = UPDATELAYEREDWINDOWINFO {
            cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
            pptDst: &dest,
            psize: &size,
            hdcSrc: surface.memory,
            pptSrc: &source,
            pblend: &blend,
            dwFlags: ULW_ALPHA | if dirty.is_some() { ULW_EX_NORESIZE } else { 0 },
            prcDirty: dirty.as_ref().map_or(std::ptr::null(), std::ptr::from_ref),
            ..Default::default()
        };
        #[cfg(test)]
        let ready = self.trial.since.map(|t| t.elapsed().as_micros());
        // SAFETY: coordinates are local to the selected top-down bitmap.
        // All inputs remain alive for the call. Placement and scale changes
        // invalidate shown and always submit a complete surface.
        if unsafe { UpdateLayeredWindowIndirect(self.hwnd, &update) } == 0 {
            return Err(Code::Art);
        }
        // Stamp the successful submission before waiting for the display.
        // Several timer events may be delivered in one message pump.
        #[cfg(test)]
        let submitted = self.trial.since.map(|t| t.elapsed().as_micros());
        let transfer = if self.wine_x11 {
            finish_x11_transfer()
        } else {
            Ok(())
        };
        #[cfg(test)]
        if let Some(start) = self.trial.since {
            self.trial.submissions.push(Submission {
                drawing: (pose, frame),
                begin: begin.unwrap(),
                ready: ready.unwrap(),
                submitted: submitted.unwrap(),
                complete: start.elapsed().as_micros(),
                pixels: region.map_or(side * side, |[l, t, r, b]| ((r - l) * (b - t)) as usize),
            });
        }
        transfer?;
        super::trace::mark(super::trace::Mark::Frame(pose, frame));
        self.shown = Some((pose, frame));
        // Round the completion up and timer reads down. This prevents a
        // sub-millisecond truncation from shortening a guarded interval.
        if self.player.timer().is_some() {
            self.player
                .submitted(self.start.elapsed().as_nanos().div_ceil(1_000_000) as u64);
        }
        Ok(())
    }
    fn stop(&mut self) {
        if let Some(id) = self.player.timer() {
            unsafe {
                KillTimer(self.hwnd, id);
            }
        }
        self.player.settle();
    }
    pub(super) fn settings(&mut self, dpi: u32, reduced: bool, top: bool) -> Result<()> {
        self.animate = !reduced && system_animation();
        #[cfg(test)]
        if let Some(enabled) = self.trial.system_allows {
            self.animate = enabled && !reduced;
        }
        if !self.animate {
            self.stop()
        }
        let bounds = work_area().pet(dpi);
        if bounds != self.bounds {
            self.shown = None;
            self.bounds = bounds;
        }
        super::set_top(self.hwnd, top);
        self.render()
    }
    pub(super) fn visibility(&mut self, show: bool) -> Result<()> {
        self.visible = show;
        if !show {
            self.stop();
            self.shown = None;
        } else {
            self.render()?;
        }
        unsafe {
            ShowWindow(self.hwnd, if show { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
        Ok(())
    }
    fn schedule(&self, id: usize, delay_ms: u32) -> bool {
        #[cfg(test)]
        if self.trial.refuse_timer {
            return false;
        }
        unsafe { SetCoalescableTimer(self.hwnd, id, delay_ms, None, 5) != 0 }
    }
    fn arm(&mut self) -> Result<()> {
        if let Some((id, delay)) = self.player.next_timer(self.now())
            && !self.schedule(id, delay)
        {
            self.stop();
            return Err(Code::Art);
        }
        Ok(())
    }
    pub(super) fn pose(&mut self, pose: Pose, play: bool) -> Result<()> {
        self.stop();
        self.player
            .play(pose, self.now(), play && self.animate && self.visible);
        // The id changes on every clip. A late tick cannot revive an interrupted one.
        self.arm()?;
        self.render()
    }
    pub(super) fn tick(&mut self, id: usize) -> Result<()> {
        if !self.visible || self.player.timer() != Some(id) {
            return Ok(());
        }
        let changed = self.player.tick(id, self.now());
        if self.player.timer().is_none() {
            unsafe {
                KillTimer(self.hwnd, id);
            }
        }
        if changed {
            self.render()?;
        }
        // Reset this clip's timer even for an early message already in
        // the queue. A settled pose has no timer to arm.
        self.arm()
    }

    #[cfg(test)]
    pub(super) fn observed(&self) -> (Option<(Pose, u8)>, Option<usize>) {
        (self.shown, self.player.timer())
    }
}
impl Drop for Pet {
    fn drop(&mut self) {
        self.stop()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win::{Event, Windows, dialogs, pop};
    use std::{fs, io::Write, path::PathBuf, ptr::null, time::Duration};

    fn drain(pet: &mut Pet) {
        let mut msg = MSG::default();
        while unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) } != 0 {
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            while let Some(e) = pop() {
                if let Event::Tick(id) = e {
                    pet.tick(id).unwrap();
                }
            }
        }
    }

    #[test]
    #[ignore = "Use an isolated interactive test desktop"]
    fn b06_each_successful_update_has_one_marker() {
        let _ole = dialogs::Apartment::new().unwrap();
        let windows = Windows::open().unwrap();
        let mut pet = Pet::new(windows.pet, 96);
        pet.visibility(true).unwrap();
        pet.trial.since = Some(Instant::now());
        pet.pose(Pose::Turn, false).unwrap();
        pet.pose(Pose::Turn, false).unwrap();
        pet.pose(Pose::Work, false).unwrap();
        pet.trial.missing_art = true;
        assert_eq!(pet.pose(Pose::Attention, false), Err(Code::Art));
        assert!(pet.shown.is_none());
        pet.trial.missing_art = false;
        pet.pose(Pose::Saved, false).unwrap();
        assert!(pet.trial.submissions[0].pixels < 192 * 192);
        assert_eq!(pet.trial.submissions[2].pixels, 192 * 192);
        assert_eq!(
            pet.trial
                .submissions
                .iter()
                .map(|row| row.drawing)
                .collect::<Vec<_>>(),
            [Pose::Turn.still(), Pose::Work.still(), Pose::Read.still()]
        );
    }

    #[test]
    #[ignore = "Use an isolated interactive test desktop"]
    fn b06_submissions() {
        let root = PathBuf::from(crate::win::measurement_output("MIRELLE_TIMED_CLIPS"));
        let _ole = dialogs::Apartment::new().unwrap();
        let windows = Windows::open().unwrap();
        let mut pet = Pet::new(windows.pet, 96);
        pet.visibility(true).unwrap();
        fs::create_dir_all(&root).unwrap();
        let mut stream = fs::File::create_new(root.join("clips.csv")).unwrap();
        writeln!(stream, "dpi,clip,play,frame,elapsed_us,submitted").unwrap();
        let mut misses = 0;
        let mut errors = vec![];
        for dpi in [96, 192] {
            pet.settings(dpi, true, false).unwrap();
            for pose in [Pose::Look, Pose::Turn, Pose::Saved] {
                pet.pose(pose, true).unwrap();
                assert_eq!(pet.shown, Some(pose.still()));
                assert!(pet.player.timer().is_none());
            }
            // Test the renderer with its clock enabled on an explicitly
            // selected, isolated test surface. Never change OS policy.
            pet.animate = true;
            let stalled = Instant::now();
            pet.pose(Pose::Turn, true).unwrap();
            let stale = pet.player.timer().unwrap();
            std::thread::sleep(Duration::from_millis(350));
            let elapsed = stalled.elapsed().as_millis();
            pet.tick(stale).unwrap();
            assert!(
                elapsed < 395,
                "A scheduler delay invalidated the 350 ms sample"
            );
            assert_eq!(pet.shown, Some((Pose::Turn, 3)));
            pet.pose(Pose::Look, true).unwrap();
            pet.tick(stale).unwrap();
            assert_eq!(pet.shown, Some((Pose::Look, 0)));
            pet.visibility(false).unwrap();
            assert!(pet.player.timer().is_none());
            pet.visibility(true).unwrap();
            assert_eq!(pet.shown, Some(Pose::Look.still()));
            for play in 0..=100 {
                for pose in [Pose::Look, Pose::Turn, Pose::Saved] {
                    pet.pose(Pose::Read, false).unwrap();
                    drain(&mut pet);
                    let mut times = vec![None; pose.frames() as usize];
                    pet.trial.submissions.clear();
                    pet.trial.submissions.reserve(8);
                    let start = Instant::now();
                    pet.trial.since = Some(start);
                    pet.pose(pose, true).unwrap();
                    assert_eq!(pet.shown, Some((pose, 0)));
                    while pet.player.timer().is_some() {
                        assert!(
                            start.elapsed() < Duration::from_secs(3),
                            "Clip timer stalled"
                        );
                        unsafe {
                            MsgWaitForMultipleObjectsEx(
                                0,
                                null(),
                                250,
                                QS_ALLINPUT,
                                MWMO_INPUTAVAILABLE,
                            );
                        }
                        drain(&mut pet);
                    }
                    pet.trial.since = None;
                    for row in &pet.trial.submissions {
                        let (tag, index) = row.drawing;
                        let us = row.submitted;
                        assert!(tag == pose || (pose == Pose::Saved && tag == Pose::Read));
                        let n = if tag == Pose::Read {
                            pose.frames() - 1
                        } else {
                            index
                        } as usize;
                        assert!(times[n].replace(us).is_none(), "Duplicate frame");
                    }
                    assert!(times[0].is_some());
                    assert_eq!(pet.shown, Some(pose.still()));
                    for (i, elapsed) in times.into_iter().enumerate() {
                        let us = elapsed.unwrap_or(0);
                        writeln!(
                            stream,
                            "{dpi},{pose:?},{play},{i},{us},{}",
                            u8::from(elapsed.is_some())
                        )
                        .unwrap();
                        if play > 0 {
                            if elapsed.is_some() {
                                errors.push(us.abs_diff(i as u128 * 100_000));
                            } else {
                                misses += 1;
                            }
                        }
                    }
                }
            }
        }
        errors.sort_unstable();
        assert_eq!(errors.len() + misses, 3200);
        let p95 = errors[(95 * errors.len()).div_ceil(100) - 1];
        println!(
            "B06 timed submissions, {} recorded, {misses} missed, p95 absolute error {p95} us",
            errors.len()
        );
        // These are UpdateLayeredWindow submissions. Composited frames
        // require the independent screen trace specified in the lab plan.
        if std::env::var_os("MIRELLE_UI_NATIVE").is_some() {
            assert!(misses <= 32 && p95 <= 35_000);
        }
    }

    mod presentation;
}
