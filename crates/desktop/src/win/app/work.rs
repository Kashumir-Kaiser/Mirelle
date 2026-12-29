//! A single, short-lived Rust broker thread per request. Never post references
//! into Win32 memory. Mailbox ownership outlives any pending wakeup.
use super::super::trace::{Activity, Mark, mark};
use super::*;
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    thread,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Task {
    Intake,
    Process,
    Preview,
    Publish,
}

impl From<Task> for Activity {
    fn from(value: Task) -> Self {
        match value {
            Task::Intake => Self::Intake,
            Task::Process => Self::Process,
            Task::Preview => Self::Preview,
            Task::Publish => Self::Save,
        }
    }
}
pub(super) struct Busy {
    pub job: Job,
    pub task: Task,
    pub title: String,
    pub operation: Operation,
    pub progress: Option<Progress>,
    pub last_voice: Option<Instant>,
    pub last_paint: Option<Instant>,
    pub last_elapsed: u64,
}

pub(super) enum Outcome {
    Inspected(Intake),
    Compared(Box<Review>),
    Preview(Box<Review>, usize, Viewport, Result<Preview>),
    Published(Success),
    Taken(Box<Review>, PathBuf),
}
pub(super) enum Mail {
    Boot(Result<Broker>),
    Progress(Progress),
    Finishing(Ticket),
    Finished(Ticket, Result<Outcome>),
    Export(Result<()>),
}

#[derive(Clone)]
pub(super) struct SendTo {
    pub tx: std::sync::mpsc::Sender<Mail>,
    pub hwnd: usize,
}
impl SendTo {
    pub fn send(&self, m: Mail) {
        if self.tx.send(m).is_ok() {
            unsafe {
                PostMessageW(self.hwnd as HWND, super::super::WAKE, 0, 0);
            }
        }
    }
    pub fn start(
        &self,
        job: &Job,
        f: impl FnOnce(&SendTo, &Job) -> Result<Outcome> + Send + 'static,
    ) {
        let ticket = job.ticket();
        let job = job.clone();
        let dest = self.clone();
        if thread::Builder::new()
            .name("File broker".into())
            .spawn(move || {
                let outcome = catch_unwind(AssertUnwindSafe(|| f(&dest, &job)))
                    .unwrap_or(Err(Code::Internal));
                dest.send(Mail::Finished(ticket, outcome));
            })
            .is_err()
        {
            self.send(Mail::Finished(ticket, Err(Code::Internal)));
        }
    }
    pub fn boot(&self, paths: Arc<Paths>) {
        let dest = self.clone();
        if thread::Builder::new()
            .name("Local cache".into())
            .spawn(move || {
                let result = catch_unwind(AssertUnwindSafe(|| paths.broker()))
                    .unwrap_or(Err(Code::Internal));
                dest.send(Mail::Boot(result));
            })
            .is_err()
        {
            self.send(Mail::Boot(Err(Code::Internal)));
        }
    }
    pub fn export(&self, broker: Broker, path: PathBuf, log: mirelle_core::diagnostics::Snapshot) {
        let dest = self.clone();
        if thread::Builder::new()
            .name("Save diagnostics".into())
            .spawn(move || {
                let result = catch_unwind(AssertUnwindSafe(|| broker.export(&path, &log)))
                    .unwrap_or(Err(Code::Internal));
                dest.send(Mail::Export(result));
            })
            .is_err()
        {
            self.send(Mail::Export(Err(Code::Internal)));
        }
    }
}

pub(super) fn publish(dest: &SendTo, mut review: Box<Review>) -> Result<Outcome> {
    let job = review.job();
    match review.publish_receipt(|| dest.send(Mail::Finishing(job.ticket()))) {
        Ok((path, folder)) => {
            let saved = Success {
                path,
                folder: Some(folder),
                pages: review.plan().total_pages,
                count: review.count(),
                directory: review.is_directory(),
                compared: job.compare(),
                skipped: review.comparisons().len() - review.count(),
            };
            Ok(Outcome::Published(saved))
        }
        Err(Code::NameTaken) => {
            let proposal = review.next_available()?;
            Ok(Outcome::Taken(review, proposal))
        }
        Err(code) => Err(code),
    }
}
impl App {
    pub(super) fn working(&mut self, job: Job, task: Task, title: String) {
        mark(Mark::Begin(task.into()));
        if task != Task::Preview && task != Task::Publish {
            self.attempt += 1;
        }
        let operation = if task == Task::Intake {
            Operation::None
        } else {
            self.draft
                .active()
                .current()
                .as_ref()
                .map(Operation::from)
                .unwrap_or(Operation::None)
        };
        if task == Task::Process {
            self.log
                .record(self.attempt, Stage::Confirm, operation, None, None);
        }
        let last_elapsed = job.elapsed_ms();
        self.busy = Some(Busy {
            job,
            task,
            title,
            operation,
            progress: None,
            last_voice: None,
            last_paint: None,
            last_elapsed,
        });
        self.notice = None;
        self.error = None;
        self.question = None;
        self.refresh(
            if task == Task::Preview {
                // Preserve keyboard focus on the list when browsing a batch.
                (!self.paper.focused(Id::CompareList)).then_some(Id::Image)
            } else {
                Some(Id::Cancel)
            },
            false,
        );
        if matches!(task, Task::Process | Task::Publish) {
            self.pose(Pose::Work, false);
        }
    }

    pub(super) fn inspect(&mut self) {
        let Some(input) = &self.pending else { return };
        let paths = input.paths.clone();
        let append = input.append;
        let keep = if append {
            match self.draft.snapshots() {
                Ok(rows) => rows,
                Err(e) => return self.fail(e, None),
            }
        } else {
            vec![]
        };
        if let Err(code) = mirelle_broker::selection_size(&paths, keep.len()) {
            return self.fail(code, None);
        }
        let Some(broker) = self.broker.clone() else {
            self.awaiting = true;
            self.refresh(Some(Id::Cancel), false);
            return;
        };
        let broker = match broker {
            Ok(b) => b,
            Err(e) => return self.fail(e, None),
        };
        let job = broker.job(self.draft.revision, false);
        self.working(
            job.clone(),
            Task::Intake,
            format!("Checking {}…", files(paths.len())),
        );
        self.pose(Pose::Turn, true);
        self.send.start(&job, move |dest, job| {
            broker
                .inspect(job, &keep, &paths, |p| dest.send(Mail::Progress(p)))
                .map(Outcome::Inspected)
        });
    }
    pub(super) fn process(&mut self, target: PathBuf) {
        let Some(Ok(broker)) = self.broker.as_ref() else {
            return self.fail(Code::Access, None);
        };
        let request = match self.draft.confirm(broker, target) {
            Ok(r) => r,
            Err(e) => return self.fail(e, None),
        };
        self.destination = None;
        let (width, height) = self.paper.preview_size(self.paper.narrow());
        let request = request.initial_view(width, height);
        let job = request.job();
        self.working(job.clone(), Task::Process, request.title());
        self.send.start(&job, move |dest, job| {
            let review = Box::new(request.prepare(|p| dest.send(Mail::Progress(p)))?);
            if job.compare() {
                Ok(Outcome::Compared(review))
            } else {
                publish(dest, review)
            }
        });
    }

    pub(super) fn commit(&mut self) {
        let Some(mut review) = self.review.take() else {
            return;
        };
        let target = self
            .proposal
            .take()
            .unwrap_or_else(|| review.destination().to_owned());
        if let Err(e) = review.approve(&target) {
            return self.fail(e, None);
        }
        let job = review.job();
        self.compare = None;
        self.working(
            job.clone(),
            Task::Publish,
            "Checking the reviewed copies…".into(),
        );
        self.send.start(&job, move |dest, _| publish(dest, review));
    }

    pub(super) fn preview(&mut self, op: Change) {
        if self.occupied() {
            return;
        }
        let Some(c) = self.compare.as_mut() else {
            return;
        };
        let index = c.selected;
        let Some(item) = self.draft.active().items.get(index) else {
            return;
        };
        let doc = item.doc();
        if doc.dimensions().is_none() || c.rows[index].skipped {
            c.view = None;
            c.pixels = None;
            c.warning = None;
            self.refresh(None, false);
            return;
        }
        let base = self.paper.preview_size(c.narrow);
        let next = match c.view {
            None => Viewport::new(doc, base.0, base.1),
            Some(v) => v.change(doc, op),
        };
        let view = match next {
            Ok(v) => v,
            Err(e) => {
                c.warning = Some(e);
                self.refresh(None, false);
                return;
            }
        };
        if !matches!(op, Change::Fit) && c.view == Some(view) && c.pixels.is_some() {
            return;
        }
        c.warning = None;
        if c.view.is_some_and(|v| v.crop == view.crop) && c.pixels.is_some() {
            c.view = Some(view);
            self.refresh(None, false);
            return;
        }
        c.pixels = None;
        c.view = Some(view);
        let Some(review) = self.review.take() else {
            return;
        };
        let job = review.job();
        self.working(job.clone(), Task::Preview, "Loading preview…".into());
        self.send.start(&job, move |_, job| {
            let image = review.preview(index, view.crop);
            if job.phase() == Phase::Cancelled {
                return Err(Code::Cancelled);
            }
            Ok(Outcome::Preview(review, index, view, image))
        });
    }

    pub(super) fn cancel_job(&mut self, quit: bool) {
        self.question = None;
        self.quitting = quit;
        if self.awaiting {
            self.awaiting = false;
            self.pending = None;
            if quit {
                self.exit = true;
            } else {
                self.restore();
            }
            return;
        }
        if let Some(busy) = &self.busy {
            let accepted = busy.job.cancel();
            mark(Mark::Cancel(accepted));
        }
        self.refresh(None, false);
    }

    fn advance(&mut self, p: Progress) {
        let Some(active) = &mut self.busy else { return };
        if active.job.ticket() != p.ticket || active.job.phase() == Phase::Cancelled {
            return;
        }
        mark(Mark::Phase(p.stage));
        if let Some(prev) = active.progress {
            // Intake failures are reported from the actual per-file results.
            if prev.stage != Stage::Inspect {
                self.log.record(
                    self.attempt,
                    prev.stage,
                    active.operation,
                    None,
                    Some(p.elapsed_ms.saturating_sub(prev.elapsed_ms)),
                );
            }
        }
        let now = Instant::now();
        // Fast batches alternate Worker/Validate for each row. Retain every
        // transition for diagnostics without generating a voice or redraw storm.
        active.progress = Some(p);
        if active
            .last_paint
            .is_some_and(|t| now.duration_since(t).as_millis() < 100)
        {
            return;
        }
        active.last_paint = Some(now);
        let speak = active
            .last_voice
            .is_none_or(|t| now.duration_since(t).as_secs() >= 1);
        if speak {
            active.last_voice = Some(now);
        }
        let label = progress_text(p);
        self.refresh(None, false);
        if speak {
            self.announce(&label);
        }
    }
    pub(super) fn mail(&mut self, mail: Mail) {
        match mail {
            Mail::Boot(result) => {
                if result.as_ref().is_ok_and(Broker::cleanup_pending) {
                    self.shell_fault(Code::Cleanup);
                }
                if let Err(e) = result.as_ref() {
                    self.shell_fault(*e);
                }
                self.broker = Some(result);
                if self.awaiting {
                    self.awaiting = false;
                    self.inspect();
                }
            }
            Mail::Progress(p) => self.advance(p),
            Mail::Finishing(ticket) => {
                if self.busy.as_ref().is_some_and(|b| b.job.ticket() == ticket) {
                    self.question = None;
                    self.refresh(None, false);
                    self.announce("Finishing save…");
                }
            }
            Mail::Export(r) => {
                self.exporting = false;
                self.log_notice = Some(match r {
                    Ok(()) => "Diagnostics saved.".into(),
                    Err(e) => format!("Export failed. {}", e.message()),
                });
                if self.quitting {
                    self.quitting = false;
                    self.click(Id::Quit);
                    return;
                }
                self.refresh(Some(Id::Export), false);
            }
            Mail::Finished(ticket, result) => {
                if self.busy.as_ref().is_none_or(|b| b.job.ticket() != ticket) {
                    return;
                }
                let Some(active) = self.busy.take() else {
                    return;
                };
                let stage = match active.task {
                    Task::Intake => Stage::Intake,
                    Task::Preview => Stage::Compare,
                    Task::Process if active.job.compare() => Stage::Compare,
                    _ => Stage::Publish,
                };
                let result = if active.job.phase() == Phase::Cancelled {
                    Err(Code::Cancelled)
                } else {
                    result
                };
                let code = match &result {
                    Ok(Outcome::Taken(..)) => Some(Code::NameTaken),
                    Ok(Outcome::Compared(review)) if review.count() == 0 => Some(Code::NoSavings),
                    Ok(Outcome::Preview(.., Err(e))) | Err(e) => Some(*e),
                    _ => None,
                };
                mark(Mark::Finish(
                    active.task.into(),
                    code.is_none() || code == Some(Code::NoSavings),
                ));
                let elapsed = active.job.elapsed_ms();
                if let Some(p) = active.progress
                    && p.stage != Stage::Inspect
                {
                    let fault = code.filter(|c| !matches!(c, Code::NoSavings | Code::NameTaken));
                    self.log.record(
                        self.attempt,
                        p.stage,
                        active.operation,
                        fault,
                        Some(elapsed.saturating_sub(p.elapsed_ms)),
                    );
                }
                self.log.record(
                    self.attempt,
                    if code == Some(Code::Cancelled) {
                        Stage::Cancel
                    } else {
                        stage
                    },
                    active.operation,
                    code,
                    Some(elapsed.saturating_sub(active.last_elapsed)),
                );
                self.question = None;
                if self.quitting {
                    self.exit = true;
                    return;
                }
                if ticket.revision != self.draft.revision {
                    return self.fail(Code::Choice, None);
                }
                match result {
                    Err(Code::Cancelled) => {
                        self.compare = None;
                        self.pending = None;
                        self.review = None;
                        self.proposal = None;
                        self.notice = Some(Code::Cancelled.message().into());
                        self.restore()
                    }
                    Err(e) => {
                        let row = active.job.row();
                        self.compare = None;
                        self.review = None;
                        self.proposal = None;
                        let path = if active.task == Task::Intake {
                            row.and_then(|n| self.pending.as_ref()?.paths.get(n).cloned())
                        } else {
                            row.and_then(|n| {
                                self.draft.active().items.get(n).map(|i| i.path.clone())
                            })
                        };
                        self.present_error(e, path);
                    }
                    Ok(Outcome::Inspected(intake)) => {
                        for (_, e) in &intake.skipped {
                            self.log.record(
                                self.attempt,
                                Stage::Inspect,
                                Operation::None,
                                Some(*e),
                                None,
                            );
                        }
                        if intake.skipped.is_empty() {
                            self.accept(intake);
                        } else {
                            self.selection = Some(intake);
                            self.skip_index = 0;
                            self.refresh(Some(Id::Skipped), false);
                            self.pose(Pose::Attention, false);
                            self.announce("Review the files that could not be added.");
                        }
                    }
                    Ok(Outcome::Compared(review)) => {
                        let show_image = self.draft.group == Group::Images;
                        let c = ComparisonScreen {
                            rows: review.comparisons().to_vec(),
                            destination: review.destination().to_owned(),
                            selected: 0,
                            pixels: None,
                            view: None,
                            warning: None,
                            narrow: self.paper.narrow(),
                            after: false,
                        };
                        self.review = Some(review);
                        self.compare = Some(c);
                        self.pose(Pose::Turn, false);
                        self.refresh(Some(Id::CompareList), false);
                        self.announce("Comparison ready.");
                        if show_image {
                            self.preview(Change::Fit);
                        }
                    }
                    Ok(Outcome::Preview(review, index, requested, image)) => {
                        self.review = Some(review);
                        if let Some(c) = &mut self.compare
                            && !c.receive(index, requested, image)
                        {
                            // Coalesce all intervening moves into one new request.
                            self.preview(Change::Fit);
                            return;
                        }
                        self.refresh(None, false);
                    }
                    Ok(Outcome::Taken(review, proposal)) => {
                        self.review = Some(review);
                        self.proposal = Some(proposal);
                        self.refresh(Some(Id::Back), false);
                        self.pose(Pose::Attention, false);
                        self.announce("Name already used. Review the new name.");
                    }
                    Ok(Outcome::Published(saved)) => {
                        let text = saved.title();
                        self.success = Some(saved);
                        self.refresh(Some(Id::Done), false);
                        self.pose(Pose::Saved, true);
                        self.announce(&text);
                    }
                }
            }
        }
    }
}
pub(super) fn progress_text(p: Progress) -> String {
    let unit = match p.stage {
        Stage::Inspect => "Checking file",
        Stage::Validate => "Checking result",
        _ => "Creating copy",
    };
    format!("{unit} {} of {}", p.index + 1, p.count)
}
