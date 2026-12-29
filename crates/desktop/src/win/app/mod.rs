mod actions;
mod screens;
#[cfg(test)]
mod tests;
mod work;

use super::{
    Event, Windows, access, dialogs,
    paper::Paper,
    pet::Pet,
    storage::Paths,
    tray::{self, Tray},
    wide,
};
use crate::{
    draft::{Draft, Mode, files},
    panel::{Id, Panel},
    viewport::{Change, Viewport},
};
use mirelle_broker::{Broker, Comparison, Intake, Job, Preview, Progress, Review};
use mirelle_core::{
    Code, Result,
    diagnostics::{Log, Operation, Preferences, Stage},
    motion::Pose,
    plan::Group,
    state::{Phase, Ticket},
};
use std::{
    path::{Path, PathBuf},
    ptr::null_mut,
    rc::Rc,
    sync::{Arc, mpsc},
    time::Instant,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        UI::{HiDpi::*, Shell::ShellExecuteW, WindowsAndMessaging::*},
    },
    core::w,
};
use work::{Busy, Mail, SendTo, Task};

struct Input {
    paths: Vec<PathBuf>,
    append: bool,
    refresh: bool,
}
struct ComparisonScreen {
    rows: Vec<Comparison>,
    destination: PathBuf,
    selected: usize,
    view: Option<Viewport>,
    pixels: Option<Rc<Preview>>,
    warning: Option<Code>,
    narrow: bool,
    after: bool,
}
impl ComparisonScreen {
    fn reset_view(&mut self) {
        self.pixels = None;
        self.view = None;
        self.warning = None;
    }

    /// A rapid list selection or a display change can supersede a decode.
    /// Reuse neither the old pixels nor its error for the new selection.
    fn receive(&mut self, index: usize, requested: Viewport, image: Result<Preview>) -> bool {
        if self.selected != index || self.view != Some(requested) {
            return false;
        }
        self.pixels = None;
        self.warning = None;
        match image {
            Ok(p) if p.crop == requested.crop => self.pixels = Some(Rc::new(p)),
            Ok(_) => self.warning = Some(Code::Invalid),
            Err(e) => self.warning = Some(e),
        }
        true
    }
}
struct Success {
    path: PathBuf,
    folder: Option<mirelle_broker::SavedFolder>,
    pages: u32,
    count: usize,
    directory: bool,
    compared: bool,
    skipped: usize,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ask {
    Discard,
    Quit,
    Cancel,
    Stop,
    Change,
    Clear,
    Finish,
    New,
}

pub(super) struct App {
    owner: HWND,
    tray: Tray,
    pet: Pet,
    paper: Paper,
    prefs: Preferences,
    paths: Option<Arc<Paths>>,
    broker: Option<Result<Broker>>,
    send: SendTo,
    receive: mpsc::Receiver<Mail>,
    draft: Draft,
    pending: Option<Input>,
    selection: Option<Intake>,
    skip_index: usize,
    awaiting: bool,
    busy: Option<Busy>,
    destination: Option<PathBuf>,
    proposal: Option<PathBuf>,
    review: Option<Box<Review>>,
    compare: Option<ComparisonScreen>,
    success: Option<Success>,
    error: Option<(Code, Option<PathBuf>)>,
    notice: Option<String>,
    question: Option<Ask>,
    show_paper: bool,
    hidden: bool,
    locked: bool,
    suspended: bool,
    diagnostics: bool,
    return_paper: bool,
    log: Log,
    log_notice: Option<String>,
    exporting: bool,
    attempt: u64,
    quitting: bool,
    exit: bool,
    hover_hint: bool,
    visual_ok: bool,
}

impl App {
    pub(super) fn new(handles: &Windows, drop_enabled: bool) -> Result<Self> {
        let dpi = unsafe { GetDpiForSystem() }.max(96);
        let owner = handles.pet;
        let (tx, receive) = mpsc::channel();
        let send = SendTo {
            tx,
            hwnd: owner as usize,
        };
        let mut log = Log::default();
        let paths = Paths::open().map(Arc::new);
        let prefs = paths.as_ref().ok().and_then(|p| p.load().ok());
        if prefs.is_none() {
            log.record(0, Stage::Shell, Operation::None, Some(Code::Prefs), None);
        }
        let prefs = prefs.unwrap_or_default();
        let mut tray = Tray::new(owner, handles.icon);
        let tray_ok = tray.update(tray::IDLE, false);
        let mut pet = Pet::new(owner, dpi);
        let visual_ok = pet
            .settings(dpi, prefs.reduced_motion, prefs.topmost)
            .and_then(|_| pet.visibility(true))
            .is_ok();
        let paper = Paper::open(handles.icon, dpi, prefs.topmost)?;
        let broker = match &paths {
            Ok(p) => {
                send.boot(p.clone());
                None
            }
            Err(e) => Some(Err(*e)),
        };
        let mut app = Self {
            owner,
            tray,
            pet,
            paper,
            prefs,
            paths: paths.ok(),
            broker,
            send,
            receive,
            log,
            draft: Draft::default(),
            pending: None,
            selection: None,
            skip_index: 0,
            awaiting: false,
            busy: None,
            destination: None,
            proposal: None,
            review: None,
            compare: None,
            success: None,
            error: None,
            notice: None,
            question: None,
            show_paper: !visual_ok && !tray_ok,
            hidden: false,
            locked: false,
            suspended: false,
            diagnostics: false,
            return_paper: false,
            log_notice: None,
            exporting: false,
            attempt: 0,
            quitting: false,
            exit: false,
            hover_hint: false,
            visual_ok,
        };
        if !tray_ok {
            app.shell_fault(Code::Tray);
        }
        if !visual_ok {
            app.shell_fault(Code::Art);
        }
        if !drop_enabled {
            app.shell_fault(Code::Internal);
        }
        app.log.record(0, Stage::Ready, Operation::None, None, None);
        app.refresh(None, app.show_paper);
        Ok(app)
    }
    pub(super) fn run(&mut self) -> Result<()> {
        let mut msg = MSG::default();
        loop {
            // No worker, periodic timer, frame submission, or polling at rest.
            let status = unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) };
            if status < 0 {
                return Err(Code::Internal);
            }
            if status == 0 {
                return Ok(());
            }
            if !self.paper.key(&msg) {
                unsafe {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            while let Some(e) = super::pop() {
                self.event(e);
                if self.exit {
                    return Ok(());
                }
            }
            while let Ok(mail) = self.receive.try_recv() {
                self.mail(mail);
                if self.exit {
                    return Ok(());
                }
            }
            self.sync_drop();
        }
    }
    fn occupied(&self) -> bool {
        self.awaiting || self.busy.is_some() || self.exporting
    }
    fn asleep(&self) -> bool {
        self.locked || self.suspended
    }
    fn shell_fault(&mut self, e: Code) {
        self.log
            .record(0, Stage::Shell, Operation::None, Some(e), None)
    }
    fn announce(&self, s: &str) {
        if self.show_paper && !self.asleep() {
            access::speak(self.paper.hwnd, s);
        }
    }
    fn accepts_drop(&self) -> bool {
        !self.occupied()
            && !self.asleep()
            && !self.hidden
            && self.question.is_none()
            && !self.diagnostics
            && self.review.is_none()
            && self.pending.is_none()
            && self.error.is_none()
            && self.destination.is_none()
    }
    fn sync_drop(&self) {
        dialogs::allow_drop(self.accepts_drop());
    }
    fn pose(&mut self, pose: Pose, play: bool) {
        if self.pet.pose(pose, play).is_err() {
            self.shell_fault(Code::Art);
            self.visual_ok = self.pet.pose(Pose::Read, false).is_ok();
            if !self.visual_ok && !self.tray.live {
                self.show_paper = true;
                self.refresh(None, false);
            }
        }
    }
    fn still(&mut self) {
        let pose = if self.error.is_some() || self.selection.is_some() || self.proposal.is_some() {
            Pose::Attention
        } else if self
            .busy
            .as_ref()
            .is_some_and(|b| matches!(b.task, Task::Process | Task::Publish))
        {
            Pose::Work
        } else if self.success.is_some() || self.draft.count() == 0 {
            Pose::Read
        } else {
            Pose::Turn
        };
        self.pose(pose, false);
    }
    fn update_tray(&mut self, reset: bool) {
        let text = if self.occupied() {
            "Mirelle\nWorking locally"
        } else if self.success.is_some() {
            "Mirelle\nSaved · View result"
        } else if self.error.is_some() || self.selection.is_some() {
            "Mirelle\nReview needed"
        } else if self.draft.count() > 0 {
            "Mirelle\nReturn to draft"
        } else {
            tray::IDLE
        };
        let live = self.tray.live;
        if !self.tray.update(text, reset) {
            if live {
                self.shell_fault(Code::Tray);
            }
            self.hidden = false;
            if !self.asleep() {
                let _ = self.pet.visibility(true);
            }
            if !self.visual_ok {
                self.show_paper = true;
            }
        }
    }
    fn refresh(&mut self, focus: Option<Id>, activate: bool) {
        self.sync_drop();
        self.update_tray(false);
        if self.asleep() || !self.show_paper {
            self.paper.hide();
            return;
        }
        let panel = self.panel();
        let picture = self
            .compare
            .as_ref()
            .and_then(|c| Some((c.pixels.clone()?, c.view?)));
        if let Err(e) = self.paper.draw(
            panel,
            !self.hidden && self.visual_ok,
            picture,
            focus,
            activate,
        ) {
            self.shell_fault(e);
            self.paper.hide();
            self.show_paper = false;
            unsafe {
                MessageBoxW(
                    self.owner,
                    wide(e.message()).as_ptr(),
                    w!("Mirelle"),
                    MB_ICONERROR,
                );
            }
        }
    }
    fn show(&mut self, focus: Option<Id>) {
        self.show_paper = true;
        self.refresh(focus, true);
    }
    fn restore(&mut self) {
        self.still();
        if self.draft.count() == 0
            && self.pending.is_none()
            && self.error.is_none()
            && (self.visual_ok || self.tray.live)
        {
            self.show_paper = false;
            self.notice = None;
        }
        self.refresh(Some(self.panel().focus), false);
    }
    fn fail(&mut self, e: Code, path: Option<PathBuf>) {
        self.shell_fault(e);
        self.present_error(e, path);
    }
    fn present_error(&mut self, e: Code, path: Option<PathBuf>) {
        self.error = Some((e, path));
        self.question = None;
        self.destination = None;
        self.refresh(Some(Id::Back), false);
        self.pose(Pose::Attention, false);
        self.announce(e.message());
    }
    fn settings(&mut self, save: bool) {
        if save
            && self
                .paths
                .as_ref()
                .is_none_or(|p| p.save(self.prefs).is_err())
        {
            self.shell_fault(Code::Prefs);
            self.notice = Some(Code::Prefs.message().into());
        }
        let dpi = unsafe { GetDpiForSystem() }.max(96);
        if self
            .pet
            .settings(dpi, self.prefs.reduced_motion, self.prefs.topmost)
            .is_err()
        {
            self.shell_fault(Code::Art);
        }
        if self.paper.restyle(dpi, self.prefs.topmost).is_err() {
            self.shell_fault(Code::Internal);
        }
        if let Some(c) = &mut self.compare {
            c.narrow = self.paper.narrow();
            c.reset_view();
        }
        self.visibility();
        if self.compare.is_some() && !self.occupied() {
            self.preview(Change::Fit);
        }
    }
    fn visibility(&mut self) {
        self.visual_ok = self.pet.visibility(!self.hidden && !self.asleep()).is_ok();
        self.refresh(None, false);
    }
    fn menu(&mut self, point: Option<POINT>) {
        if self.asleep() {
            return;
        }
        dialogs::allow_drop(false);
        let caption = if self.occupied() {
            Some("View job")
        } else if self.success.is_some() {
            Some("View result")
        } else if self.draft.count() > 0 || self.pending.is_some() || self.error.is_some() {
            Some("Return to draft")
        } else {
            None
        };
        let busy = self.occupied()
            || self.diagnostics
            || self.question.is_some()
            || self.review.is_some()
            || self.destination.is_some()
            || self.selection.is_some();
        if let Some(id) = self
            .tray
            .menu(point, caption, self.prefs, self.hidden, busy)
        {
            self.click(id);
        }
    }
    fn activate(&mut self) {
        if self.asleep() {
            return;
        }
        if self.show_paper
            || self.draft.count() > 0
            || self.occupied()
            || self.pending.is_some()
            || self.error.is_some()
            || self.diagnostics
            || self.question.is_some()
        {
            self.show(None);
        } else {
            self.choose(false);
        }
    }
    fn event(&mut self, event: Event) {
        match event {
            Event::Activate => self.activate(),
            Event::Menu(pt) => self.menu(pt),
            Event::Click(id) => self.click(id),
            Event::Select(id, i) => self.select(id, i),
            Event::Input(id, text) => self.input(id, text),
            Event::Reorder(from, to) => self.reorder(from, to, Id::Sources),
            Event::Focus(id) => self.paper.reveal(id),
            Event::Scroll(d) => self.paper.scroll(d),
            Event::Escape => self.escape(),
            Event::Zoom(op) => self.preview(op),
            Event::Tick(id) => {
                #[cfg(test)]
                super::trace::observations::increment(3);
                if self.pet.tick(id).is_err() {
                    self.shell_fault(Code::Art);
                    self.pose(Pose::Read, false);
                }
            }
            Event::Geometry => {
                #[cfg(test)]
                super::trace::observations::increment(4);
                self.settings(false);
            }
            Event::Lock(lock) => {
                self.locked = lock;
                self.visibility();
            }
            Event::Suspend(suspend) => {
                self.suspended = suspend;
                if suspend {
                    self.visibility();
                } else {
                    self.settings(false);
                }
            }
            Event::TrayCreated => {
                self.update_tray(true);
                self.visibility();
            }
            Event::End => {
                if let Some(active) = &self.busy {
                    active.job.cancel();
                }
                self.exit = true;
            }
            Event::Hover(valid) => {
                if self.hover_hint {
                    self.hover_hint = false;
                    if !self.show_paper {
                        self.paper.hide();
                    }
                }
                match valid {
                    Some(true) => self.pose(Pose::Look, true),
                    None => self.still(),
                    Some(false) if !self.show_paper && !self.asleep() && !self.hidden => {
                        self.still();
                        self.hover_hint = true;
                        let p = Panel::new(
                            if self.occupied() {
                                "Finish this job first"
                            } else {
                                "Choose a local copy instead"
                            },
                            "Drop files",
                            Id::Close,
                        );
                        let _ = self.paper.draw(p, true, None, None, false);
                    }
                    _ => {}
                }
            }
            Event::Drop(result) => {
                if self.accepts_drop() {
                    self.show_paper = true;
                    match result {
                        Ok(paths) => self.propose(paths, false),
                        Err(e) => self.fail(e, None),
                    }
                }
            }
        }
    }
}
impl Drop for App {
    fn drop(&mut self) {
        dialogs::allow_drop(false);
        if let Some(active) = &self.busy {
            active.job.cancel();
        }
        self.log.clear();
    }
}
