use super::*;
use crate::draft::Item;
use mirelle_core::pages;

impl App {
    pub(super) fn choose(&mut self, append: bool) {
        if self.occupied() || self.diagnostics || self.question.is_some() || self.review.is_some() {
            return;
        }
        if self.success.is_some() {
            self.ask(Ask::New);
            return;
        }
        dialogs::allow_drop(false);
        let owner = if self.show_paper {
            self.paper.hwnd
        } else {
            self.owner
        };
        match dialogs::choose(owner) {
            Ok(Some(paths)) if !paths.is_empty() => {
                self.error = None;
                self.notice = None;
                self.selection = None;
                self.pending = None;
                self.show_paper = true;
                self.propose(paths, append);
            }
            Ok(_) => {}
            Err(e) => {
                self.show_paper = true;
                self.fail(e, None);
            }
        }
        self.paper.after_dialog(self.owner);
    }
    pub(super) fn propose(&mut self, paths: Vec<PathBuf>, append: bool) {
        self.pending = Some(Input {
            paths,
            append,
            refresh: false,
        });
        self.notice = None;
        self.error = None;
        if self.success.is_some() {
            self.question = Some(Ask::Finish);
            self.refresh(Some(Id::Keep), false);
            return;
        }
        if !append && self.draft.count() > 0 {
            self.refresh(Some(Id::Keep), false);
            self.pose(Pose::Turn, false);
        } else {
            self.inspect();
        }
    }
    pub(super) fn accept(&mut self, intake: Intake) {
        let Some(input) = self.pending.take() else {
            return;
        };
        if intake.accepted.is_empty() {
            self.restore();
            return;
        }
        let items = intake
            .accepted
            .into_iter()
            .map(Item::from)
            .collect::<Vec<_>>();
        if input.refresh && intake.skipped.is_empty() && self.draft.count() == items.len() {
            let mut iter = items.into_iter();
            let n = self.draft.pdf.items.len();
            self.draft.pdf.items = iter.by_ref().take(n).collect();
            self.draft.images.items = iter.collect();
            self.draft.pdf.invalidate();
            self.draft.images.invalidate();
            self.draft.changed();
            self.notice = Some("Files refreshed. Review the new counts and settings.".into());
        } else {
            self.draft.accept(items, input.append);
        }
        self.refresh(Some(self.draft.panel().focus), false);
        self.announce(&format!("{} ready.", files(self.draft.count())));
        // Do not restart a still-running page turn after a fast inspection.
        if !intake.skipped.is_empty() {
            self.pose(Pose::Turn, false);
        }
    }
    fn recheck(&mut self) {
        self.error = None;
        let paths = self
            .draft
            .pdf
            .items
            .iter()
            .chain(&self.draft.images.items)
            .map(|i| i.path.clone())
            .collect();
        self.pending = Some(Input {
            paths,
            append: false,
            refresh: true,
        });
        self.inspect();
    }
    fn destination(&mut self) {
        let sheet = self.draft.active();
        let (plan, action) = match sheet.ready() {
            Ok(pair) => pair,
            Err(e) => {
                self.notice = Some(e.message().into());
                self.refresh(Some(self.draft.panel().focus), false);
                return;
            }
        };
        let leaf = sheet.suggestion(&action, &plan);
        dialogs::allow_drop(false);
        let directory = plan.outputs.len() > 1;
        let pick = if directory {
            dialogs::folder(self.paper.hwnd)
        } else {
            dialogs::save(self.paper.hwnd, &leaf, action.compares())
        };
        match pick {
            Ok(Some(path)) if directory => {
                self.destination = Some(path.join(leaf));
                self.refresh(Some(Id::Back), false);
            }
            Ok(Some(path)) => self.process(path),
            Err(e) => self.fail(e, None),
            Ok(None) => {}
        }
        self.paper.after_dialog(self.owner);
    }
    fn open_folder(&mut self) {
        if let Some(s) = &self.success {
            // A removed folder, a substituted path or a junction must not be
            // handed off to Explorer. Never invoke the saved file itself.
            let opened = s.folder.as_ref().is_some_and(|folder| {
                folder
                    .visit(|p| unsafe {
                        ShellExecuteW(
                            self.paper.hwnd,
                            w!("open"),
                            wide(&p.to_string_lossy()).as_ptr(),
                            std::ptr::null(),
                            std::ptr::null(),
                            SW_SHOWNORMAL,
                        ) as isize
                            > 32
                    })
                    .unwrap_or(false)
            });
            if !opened {
                self.shell_fault(Code::Destination);
                self.notice =
                    Some("Saved successfully. Explorer couldn’t open that folder.".into());
                self.refresh(Some(Id::Open), false);
            }
        }
    }
    fn retire(&mut self) {
        self.success = None;
        self.notice = None;
        self.draft.retire();
    }
    fn clear_review(&mut self) {
        self.compare = None;
        self.proposal = None;
        if let Some(review) = self.review.take() {
            review.job().cancel();
        }
        self.draft.edit().invalidate();
        self.draft.changed();
        self.restore();
    }
    fn ask(&mut self, q: Ask) {
        self.question = Some(q);
        self.show(Some(Id::Keep));
    }
    fn answer(&mut self, confirm: bool) {
        let Some(q) = self.question.take() else {
            return;
        };
        if !confirm {
            if q == Ask::Finish {
                self.pending = None;
            }
            self.refresh(Some(self.panel().focus), false);
            return;
        }
        match q {
            Ask::Quit => self.exit = true,
            Ask::Cancel | Ask::Stop => self.cancel_job(q == Ask::Stop),
            Ask::Discard => {
                self.review = None;
                self.compare = None;
                self.proposal = None;
                self.destination = None;
                self.notice = None;
                self.error = None;
                self.pending = None;
                self.selection = None;
                self.draft.accept(vec![], false);
                self.restore();
            }
            Ask::Change => self.clear_review(),
            Ask::Clear => {
                self.log.clear();
                self.log_notice = Some("Session diagnostics cleared.".into());
                self.refresh(Some(Id::Clear), false);
            }
            Ask::New => {
                self.retire();
                self.restore();
                self.choose(false);
            }
            Ask::Finish => {
                self.retire();
                if self.draft.count() == 0 && self.pending.is_some() {
                    self.inspect();
                } else {
                    self.restore();
                }
            }
        }
    }
    fn quit(&mut self) {
        if self.exporting {
            self.quitting = true;
            return;
        }
        if self.occupied() {
            if self.busy.as_ref().is_some_and(|b| {
                matches!(
                    b.job.phase(),
                    Phase::Committing | Phase::Complete | Phase::Cancelled
                )
            }) {
                self.quitting = true;
                self.show(None);
            } else {
                self.ask(Ask::Stop);
            }
        } else if self.draft.count()
            > if self.success.is_some() {
                self.draft.active().items.len()
            } else {
                0
            }
        {
            self.ask(Ask::Quit)
        } else {
            self.exit = true;
        }
    }
    pub(super) fn escape(&mut self) {
        if self.question.is_some() {
            self.answer(false);
        } else if self.diagnostics {
            if !self.exporting {
                self.close_log();
            }
        } else if self.occupied() {
            if !self.busy.as_ref().is_some_and(|b| {
                matches!(
                    b.job.phase(),
                    Phase::Committing | Phase::Complete | Phase::Cancelled
                )
            }) {
                self.ask(Ask::Cancel);
            }
        } else if self.error.is_some() || self.pending.is_some() || self.destination.is_some() {
            self.back();
        } else if self.review.is_some() {
            self.ask(Ask::Change);
        } else if self.success.is_some() {
            self.retire();
            self.restore();
        } else if self.draft.count() > 0 {
            self.ask(Ask::Discard);
        } else {
            self.show_paper = false;
            self.refresh(None, false);
        }
    }
    fn back(&mut self) {
        if self.error.take().is_some() || self.pending.is_some() {
            self.selection = None;
            self.pending = None;
            self.notice = None;
        } else if self.destination.take().is_some() {
        } else if self.review.is_some() {
            self.clear_review();
            return;
        } else {
            self.draft.edit().set_mode(Mode::Choose);
            self.draft.changed();
        }
        self.restore();
    }
    fn open_log(&mut self) {
        if self.exporting || self.question.is_some() {
            return;
        }
        if !self.diagnostics {
            self.return_paper = self.show_paper;
        }
        self.diagnostics = true;
        self.log_notice = None;
        self.show(Some(Id::Detail));
    }
    fn close_log(&mut self) {
        self.diagnostics = false;
        self.show_paper = self.return_paper;
        self.log_notice = None;
        self.refresh(Some(self.panel().focus), false);
    }
    fn log_action(&mut self, id: Id) {
        // The background writer owns the approved snapshot. Changes to
        // session detail still apply immediately to the live log.
        if self.exporting && id != Id::Detail {
            return;
        }
        match id {
            Id::Close => self.close_log(),
            Id::Detail => {
                self.log.set_detail(!self.log.detailed());
                self.log_notice = None;
                self.refresh(Some(id), false);
            }
            Id::Clear => self.ask(Ask::Clear),
            Id::Export if !self.occupied() => {
                let text = self.log.freeze();
                match dialogs::save(self.paper.hwnd, "Mirelle-diagnostics.jsonl", false) {
                    Ok(Some(path)) => {
                        if let Some(Ok(b)) = self.broker.clone() {
                            self.exporting = true;
                            self.log_notice = None;
                            self.send.export(b, path, text);
                        } else {
                            self.log_notice =
                                Some("Local storage is unavailable. Try again.".into());
                        }
                    }
                    Err(e) => self.log_notice = Some(e.message().into()),
                    Ok(None) => {}
                }
                self.refresh(Some(Id::Export), false);
                self.paper.after_dialog(self.owner);
            }
            _ => {}
        }
    }
    fn editable(&self) -> bool {
        !self.occupied()
            && self.pending.is_none()
            && self.question.is_none()
            && !self.diagnostics
            && self.error.is_none()
            && self.review.is_none()
            && self.success.is_none()
            && self.destination.is_none()
    }
    pub(super) fn input(&mut self, id: Id, text: String) {
        if !self.editable() {
            return;
        }
        self.notice = None;
        let s = self.draft.edit();
        match id {
            Id::Cut => s.cut = text,
            Id::Range => {
                s.extract = text;
                s.approval.repeats = false;
            }
            Id::Quality | Id::Slider => {
                s.quality = text;
                s.approval.lossy = false;
            }
            _ => return,
        }
        self.draft.changed();
        self.refresh(None, false);
    }
    pub(super) fn reorder(&mut self, from: usize, to: usize, focus: Id) {
        if self.editable() && self.draft.edit().move_to(from, to) {
            self.draft.changed();
            self.notice = None;
            self.refresh(Some(focus), false);
            self.announce(&self.draft.active().announcement());
        }
    }
    pub(super) fn select(&mut self, id: Id, index: usize) {
        if self.question.is_some() || self.diagnostics {
            return;
        }
        let browsing = id == Id::CompareList
            && self
                .busy
                .as_ref()
                .is_some_and(|b| b.task == Task::Preview && b.job.phase() != Phase::Cancelled);
        if self.occupied() && !browsing {
            return;
        }
        if id == Id::Skipped
            && self
                .selection
                .as_ref()
                .is_some_and(|s| index < s.skipped.len())
        {
            self.skip_index = index;
            self.refresh(None, false);
            return;
        }
        if id == Id::CompareList
            && let Some(c) = &mut self.compare
            && index < c.rows.len()
        {
            if c.selected == index {
                return;
            }
            c.selected = index;
            c.reset_view();
            self.refresh(None, false);
            if !browsing {
                self.preview(Change::Fit);
            }
            return;
        }
        if !self.editable() {
            return;
        }
        let s = self.draft.edit();
        match id {
            Id::Sources if index < s.items.len() => s.selected = index,
            Id::Cuts if index <= s.cuts.len() => s.selected_cut = index,
            Id::ResultNames if index < s.items.len() => s.name_index = index,
            _ => return,
        }
        self.refresh(None, false);
    }

    pub(super) fn click(&mut self, id: Id) {
        match id {
            Id::Quit => return self.quit(),
            Id::Show => {
                self.hidden = !self.hidden;
                if self.hidden {
                    self.show_paper = false;
                }
                self.visibility();
                return;
            }
            Id::Return => {
                if self.diagnostics && !self.exporting {
                    self.diagnostics = false;
                }
                self.show(None);
                return;
            }
            Id::ToggleTop => {
                self.prefs.topmost = !self.prefs.topmost;
                self.settings(true);
                return;
            }
            Id::ToggleMotion => {
                self.prefs.reduced_motion = !self.prefs.reduced_motion;
                self.settings(true);
                return;
            }
            Id::Diagnostics => {
                self.open_log();
                return;
            }
            _ => {}
        }
        if self.question.is_some() {
            if matches!(id, Id::Main | Id::Keep) {
                self.answer(id == Id::Main);
            }
            return;
        }
        if self.diagnostics {
            return self.log_action(id);
        }
        if self.occupied() {
            if id == Id::Cancel {
                self.cancel_job(false);
            }
            return;
        }
        match id {
            Id::Choose => {
                self.choose(self.pending.as_ref().is_some_and(|p| p.append));
                return;
            }
            Id::Close => {
                self.escape();
                return;
            }
            Id::Done if self.success.is_some() => {
                self.retire();
                self.restore();
                return;
            }
            Id::Open => {
                self.open_folder();
                return;
            }
            Id::Back | Id::Keep => {
                self.back();
                return;
            }
            Id::Discard => {
                self.ask(Ask::Discard);
                return;
            }
            Id::Append | Id::Replace | Id::Retry if self.pending.is_some() => {
                if id != Id::Retry
                    && let Some(input) = &mut self.pending
                {
                    input.append = id == Id::Append;
                }
                self.selection = None;
                self.error = None;
                self.inspect();
                return;
            }
            Id::Refresh => {
                self.recheck();
                return;
            }
            Id::Main if self.selection.is_some() => {
                if let Some(s) = self.selection.take() {
                    self.accept(s);
                }
                return;
            }
            Id::Main if self.destination.is_some() => {
                if let Some(path) = self.destination.take() {
                    self.process(path);
                }
                return;
            }
            Id::Save if self.review.is_some() => return self.commit(),
            Id::Change if self.review.is_some() => {
                if self.review.as_ref().is_some_and(|r| r.count() == 0) {
                    self.clear_review();
                } else {
                    self.ask(Ask::Change);
                }
                return;
            }
            Id::Actual | Id::Fit | Id::ZoomIn | Id::ZoomOut if self.compare.is_some() => {
                self.preview(match id {
                    Id::Fit => Change::Fit,
                    Id::Actual => Change::Actual,
                    Id::ZoomIn => Change::Closer,
                    _ => Change::Further,
                });
                return;
            }
            Id::SelectBefore | Id::SelectAfter => {
                if let Some(c) = &mut self.compare {
                    c.after = id == Id::SelectAfter;
                }
                self.refresh(None, false);
                return;
            }
            Id::Remove if self.error.is_some() => {
                if let Some((_, Some(path))) = self.error.take()
                    && let Some(index) = self
                        .draft
                        .active()
                        .items
                        .iter()
                        .position(|i| i.path == path)
                {
                    self.draft.edit().remove(index);
                    self.draft.changed();
                }
                self.restore();
                return;
            }
            _ => {}
        }
        if !self.editable() {
            return;
        }
        self.notice = None;
        let selected = self.draft.active().selected;
        let mut focus = id;
        match id {
            Id::Add => return self.choose(true),
            Id::Main => return self.destination(),
            Id::Up => return self.reorder(selected, selected.saturating_sub(1), Id::Up),
            Id::Down => return self.reorder(selected, selected + 1, Id::Down),
            Id::Pdf | Id::Images => {
                self.draft.group = if id == Id::Pdf {
                    Group::Pdf
                } else {
                    Group::Images
                };
                self.draft.edit().invalidate();
                focus = self.draft.panel().focus;
            }
            Id::Remove | Id::RemoveRepeat => {
                let s = self.draft.edit();
                let pos = if id == Id::Remove {
                    selected
                } else {
                    s.first_repeat().map_or(selected, |r| r.0)
                };
                s.remove(pos);
                focus = Id::Sources;
            }
            Id::Merge | Id::Compress | Id::Optimize | Id::Split | Id::Extract => {
                let mode = match id {
                    Id::Merge => Mode::Merge,
                    Id::Compress => Mode::Compress,
                    Id::Split => Mode::Split,
                    Id::Extract => Mode::Extract,
                    _ => Mode::Images,
                };
                self.draft.edit().set_mode(mode);
                focus = self.draft.panel().focus;
            }
            Id::PdfLossy => {
                let s = self.draft.edit();
                s.pdf_lossy = !s.pdf_lossy;
                s.approval.lossy = false;
            }
            Id::Consent => {
                let s = self.draft.edit();
                s.approval.lossy = !s.approval.lossy;
            }
            Id::Repeat => {
                let s = self.draft.edit();
                s.approval.repeats = !s.approval.repeats;
            }
            Id::AddCut => {
                if let Err(e) = self.draft.edit().add_cut() {
                    self.announce(e.message());
                }
                focus = Id::Cut;
            }
            Id::RemoveCut => {
                self.draft.edit().remove_cut();
                focus = Id::Cut;
            }
            Id::Range => {
                let s = self.draft.active();
                if let Err(e) = pages::extract(&s.extract, s.pages()) {
                    let start = s
                        .extract
                        .split(',')
                        .take(e.token - 1)
                        .map(|v| v.encode_utf16().count() + 1)
                        .sum::<usize>();
                    let end = start
                        + s.extract
                            .split(',')
                            .nth(e.token - 1)
                            .unwrap_or("")
                            .encode_utf16()
                            .count();
                    self.paper.mark_error(id, start, end);
                    self.announce(e.code.message());
                } else {
                    self.announce("Page selection is valid.");
                }
                return;
            }
            Id::Quality => {
                if let Err(code) = self.draft.active().current() {
                    self.announce(code.message());
                }
                return;
            }
            _ => return,
        }
        self.draft.changed();
        if self.draft.count() == 0 {
            self.pose(Pose::Read, false);
            focus = Id::Choose;
        }
        self.refresh(Some(focus), false);
    }
}
