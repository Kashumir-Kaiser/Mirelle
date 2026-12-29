use super::*;
use crate::draft::{copies, isolated, leaf, pages_label, path_display};
use crate::panel::{Line, Tone, btn};
use mirelle_core::{Document, saving_label, size};

impl Success {
    pub(super) fn title(&self) -> String {
        if self.compared {
            format!("{} saved", copies(self.count))
        } else {
            format!("{} saved", pages_label(self.pages))
        }
    }
}

impl Ask {
    fn panel(self) -> Panel {
        let (title, detail, positive, negative) = match self {
            Self::Discard => (
                "Discard this draft?",
                "This removes all files and settings from the draft. Originals stay unchanged.",
                "Discard all files",
                "Keep editing",
            ),
            Self::Quit => (
                "Discard the draft and quit?",
                "Temporary copies and all draft settings will be removed.",
                "Discard and quit",
                "Keep editing",
            ),
            Self::Cancel => (
                "Cancel this job?",
                "I’ll remove any unfinished copies and keep the draft.",
                "Cancel job",
                "Keep working",
            ),
            Self::Stop => (
                "Cancel and quit?",
                "I’ll stop the job, remove unfinished copies and discard the draft.",
                "Cancel job and quit",
                "Keep working",
            ),
            Self::Change => (
                "Discard the comparison?",
                "Changing settings removes the private copies. Your files and settings stay in the draft.",
                "Change settings",
                "Keep reviewing",
            ),
            Self::Clear => (
                "Clear diagnostics?",
                "This clears codes and details in memory. Exported files are unaffected.",
                "Clear",
                "Keep diagnostics",
            ),
            Self::Finish => (
                "Finish reviewing?",
                "The saved files will stay in place. I’ll remove this finished group from the draft.",
                "Done",
                "Keep reviewing",
            ),
            Self::New => (
                "Finish and choose files?",
                "I’ll keep the saved files in place and retire the finished group.",
                "Choose files…",
                "Keep reviewing",
            ),
        };
        let mut p = Panel::new(title, "Confirm", Id::Keep);
        p.label(Tone::Text, detail);
        p.footer = vec![btn(Id::Main, positive), btn(Id::Keep, negative).primary()];
        p
    }
}
impl ComparisonScreen {
    pub(super) fn panel(&self, sheet: &crate::draft::Sheet, loading: bool) -> Panel {
        let count = self.rows.iter().filter(|r| !r.skipped).count();
        let total = self.rows.len();
        let mut p = Panel::new(
            if count == 0 {
                "No smaller copies"
            } else {
                "Review the copies"
            },
            format!("{count} of {total} smaller"),
            Id::CompareList,
        );
        p.wide = true;
        if total > 1 {
            let items = self
                .rows
                .iter()
                .enumerate()
                .map(|(i, r)| {
                    format!(
                        "{:02}    {}   ·   {}",
                        i + 1,
                        isolated(&r.name),
                        if r.skipped {
                            "Skipped".into()
                        } else {
                            format!("{} → {}", size(r.before), size(r.after))
                        }
                    )
                })
                .collect();
            p.list(Id::CompareList, "Results", items, self.selected, 2);
        }
        if let Some(row) = self.rows.get(self.selected)
            && let Some(item) = sheet.items.get(self.selected)
        {
            let label = format!("{}  →  {}", leaf(&item.path), isolated(&row.name));
            if label.chars().count() > 52 {
                p.read(Id::Details, "Input and proposed output", label, 2);
            } else {
                p.label(Tone::Heading, label);
            }
            p.label(
                Tone::Text,
                format!(
                    "{} → {} bytes    ·    {}",
                    row.before,
                    row.after,
                    saving_label(row.before, row.after)
                ),
            );
            if let Some((w, h)) = item.doc().dimensions() {
                let format = match item.doc() {
                    Document::Jpeg { orientation, .. } => format!(
                        "JPEG quality {}  ·  EXIF orientation {orientation}",
                        sheet.quality
                    ),
                    _ => "PNG  ·  All pixel samples verified".into(),
                };
                p.label(Tone::Muted, format!("{w} × {h}  ·  {format}"));
                if !row.skipped {
                    if let Some(e) = self.warning {
                        p.label(Tone::Alert, format!("Preview unavailable. {}", e.message()));
                        p.buttons(vec![btn(Id::Fit, "Retry preview").when(!loading)]);
                    } else {
                        if self.narrow {
                            p.buttons(vec![
                                btn(Id::SelectBefore, "Before").when(!loading && self.after),
                                btn(Id::SelectAfter, "After").when(!loading && !self.after),
                            ]);
                        }
                        let zoom = self.view.map_or_else(|| "Fit".into(), Viewport::label);
                        p.lines.push(Line::Picture {
                            text: format!(
                                "Before and after at {zoom}. Arrow keys pan, plus and minus zoom."
                            ),
                            single: self.narrow.then_some(self.after),
                        });
                        p.buttons(vec![
                            btn(Id::Fit, "Fit").when(!loading),
                            btn(Id::Actual, "100%").when(!loading),
                            btn(Id::ZoomOut, "Zoom out").when(!loading),
                            btn(Id::ZoomIn, "Zoom in").when(!loading),
                        ]);
                        p.label(
                            Tone::Muted,
                            format!("{zoom}  ·  Focus the preview and use arrow keys to pan."),
                        );
                    }
                }
            }
        }
        if count == 0 {
            p.label(
                Tone::Text,
                "Originals unchanged. Try different settings or go back.",
            );
        } else {
            p.read(
                Id::Destination,
                "Save to",
                path_display(&self.destination),
                2,
            );
        }
        if loading {
            p.footer = vec![btn(Id::Cancel, "Cancel job")];
        } else {
            p.footer = vec![btn(Id::Change, "Change settings")];
            if count > 0 {
                p.footer
                    .push(btn(Id::Save, format!("Save {}", copies(count))).primary());
            } else {
                p.footer.push(btn(Id::Back, "Back").primary());
            }
        }
        p
    }
}

impl App {
    fn diagnostics_panel(&self) -> Panel {
        let mut p = Panel::new("Diagnostics", "This session", Id::Detail);
        p.wide = true;
        p.label(Tone::Text,"Only recent error codes are kept by default. Optional detail adds operation, stage, result and approximate duration for future events.");
        p.label(Tone::Muted,"No paths, document names, contents or uploads. Turning detail off clears its entries. Everything in memory clears on exit.");
        p.check(
            Id::Detail,
            "Detailed diagnostics for this session",
            self.log.detailed(),
        );
        p.read(
            Id::Log,
            "Export preview · JSON Lines",
            self.log.snapshot().replace('\n', "\r\n"),
            6,
        );
        if self.busy.is_some() || self.awaiting {
            p.label(
                Tone::Muted,
                "Close to return to the job. Export is available when it finishes.",
            );
        }
        if let Some(msg) = &self.log_notice {
            p.label(Tone::Accent, msg);
        }
        p.footer = if self.exporting {
            vec![btn(Id::Export, "Saving…").when(false)]
        } else {
            vec![
                btn(Id::Clear, "Clear"),
                btn(Id::Close, "Close"),
                btn(Id::Export, "Export…").primary().when(!self.occupied()),
            ]
        };
        p
    }
    fn error_panel(&self, code: Code, path: Option<&Path>) -> Panel {
        let mut p = Panel::new(
            if code == Code::Changed {
                "Review this file again"
            } else if self.pending.is_some() {
                "Couldn’t add files"
            } else {
                "Let’s try again"
            },
            code.label(),
            Id::Back,
        );
        if let Some(path) = path {
            p.read(Id::Details, "File", path_display(path), 2);
        }
        p.label(Tone::Alert, code.message());
        if code == Code::TooMany {
            let existing = if self.pending.as_ref().is_some_and(|v| v.append) {
                self.draft.count()
            } else {
                0
            };
            p.label(
                Tone::Text,
                format!(
                    "You can add {} more. No files from this selection were added.",
                    mirelle_core::ROWS - existing
                ),
            );
        }
        if self.pending.is_some() {
            p.footer = vec![btn(Id::Back, "Back")];
            if code != Code::TooMany {
                p.footer.push(btn(Id::Retry, "Retry"));
            }
            p.footer.push(
                btn(
                    Id::Choose,
                    if code == Code::TooMany {
                        "Choose fewer files…"
                    } else {
                        "Choose files…"
                    },
                )
                .primary(),
            );
        } else if self.draft.count() > 0 {
            p.footer = vec![btn(Id::Back, "Back to draft")];
            if path.is_some() {
                p.footer.push(btn(Id::Remove, "Remove file"));
            }
            if matches!(code, Code::Changed | Code::Busy | Code::Access) {
                p.footer.push(btn(Id::Refresh, "Review again").primary());
            }
        } else {
            p.footer = vec![
                btn(Id::Back, "Close"),
                btn(Id::Choose, "Choose files…").primary(),
            ];
        }
        p
    }
    fn working_panel(&self, b: &Busy) -> Panel {
        let (title, line, allow) = match b.job.phase() {
            Phase::Committing | Phase::Complete => (
                "Finishing save…".into(),
                "Moving the verified result into place.".into(),
                false,
            ),
            Phase::Cancelled => (
                "Cancelling…".into(),
                "Removing unfinished copies.".into(),
                false,
            ),
            _ => (
                b.title.clone(),
                b.progress
                    .map_or_else(|| "Preparing local files…".into(), work::progress_text),
                true,
            ),
        };
        let mut p = Panel::new(title, "Local processing", Id::Cancel);
        p.label(Tone::Text, line);
        p.label(Tone::Muted, "Originals stay unchanged.");
        p.footer = vec![btn(Id::Cancel, "Cancel job").when(allow)];
        p
    }
    pub(super) fn panel(&self) -> Panel {
        if let Some(q) = self.question {
            return q.panel();
        }
        if self.diagnostics {
            return self.diagnostics_panel();
        }
        if let Some((code, path)) = &self.error {
            return self.error_panel(*code, path.as_deref());
        }
        if let Some(b) = &self.busy
            && (b.task != Task::Preview || b.job.phase() == Phase::Cancelled)
        {
            return self.working_panel(b);
        }
        if self.awaiting {
            let mut p = Panel::new("Preparing local storage…", "Checking files", Id::Cancel);
            p.footer = vec![btn(Id::Cancel, "Cancel job")];
            return p;
        }
        if let Some(saved) = &self.success {
            let mut p = Panel::new(saved.title(), "Saved", Id::Done);
            if saved.directory {
                p.label(
                    Tone::Text,
                    format!("{} in the new folder.", files(saved.count)),
                );
            }
            p.read(Id::Destination, "Saved to", path_display(&saved.path), 3);
            if saved.skipped > 0 {
                p.label(
                    Tone::Muted,
                    format!("Skipped {} with no size reduction.", files(saved.skipped)),
                );
            }
            p.label(Tone::Accent, "Your originals are unchanged.");
            if let Some(msg) = &self.notice {
                p.label(Tone::Alert, msg);
            }
            p.footer = vec![
                btn(Id::Open, "Open folder"),
                btn(Id::Done, "Done").primary(),
            ];
            return p;
        }
        if let Some(target) = &self.proposal {
            let mut p = Panel::new("Name already used", "Choose a new name", Id::Back);
            p.label(Tone::Text,"The existing item will stay in place. Save the verified result with this new name?");
            p.read(Id::Destination, "New destination", path_display(target), 3);
            p.footer = vec![
                btn(Id::Back, "Back"),
                btn(Id::Save, "Use new name").primary(),
            ];
            return p;
        }
        if let Some(c) = &self.compare {
            return c.panel(self.draft.active(), self.busy.is_some());
        }
        if let Some(target) = &self.destination {
            let mut p = Panel::new("Create a new folder?", "Destination", Id::Back);
            p.read(Id::Destination, "New folder", path_display(target), 3);
            let compare = self.draft.active().current().is_ok_and(|a| a.compares());
            p.label(
                Tone::Text,
                if compare {
                    "Only smaller copies you approve will be saved."
                } else {
                    "All parts will be checked before the folder is saved."
                },
            );
            p.footer = vec![
                btn(Id::Back, "Back"),
                btn(
                    Id::Main,
                    if compare {
                        "Compare sizes"
                    } else {
                        "Create PDFs"
                    },
                )
                .primary(),
            ];
            return p;
        }
        if let Some(s) = &self.selection {
            let n = s.accepted.len();
            let mut p = Panel::new(
                "Some files couldn’t be added",
                format!("{} skipped", s.skipped.len()),
                Id::Skipped,
            );
            let list = s
                .skipped
                .iter()
                .map(|(path, e)| format!("{}   ·   {}", leaf(path), e.label()))
                .collect();
            p.list(Id::Skipped, "Skipped files", list, self.skip_index, 4);
            if let Some((path, code)) = s.skipped.get(self.skip_index) {
                p.read(Id::Details, "Full path", path_display(path), 1);
                p.label(Tone::Alert, code.message());
            }
            p.buttons(vec![
                btn(Id::Retry, "Retry"),
                btn(Id::Choose, "Choose files…"),
            ]);
            p.footer = vec![btn(Id::Back, "Back")];
            if n > 0 {
                p.footer.push(
                    btn(
                        Id::Main,
                        format!(
                            "Continue with {n} supported {}",
                            if n == 1 { "file" } else { "files" }
                        ),
                    )
                    .primary(),
                );
            }
            return p;
        }
        if let Some(input) = &self.pending {
            let n = input.paths.len();
            let mut p = Panel::new("Add these files?", "Draft open", Id::Keep);
            p.label(
                Tone::Text,
                format!(
                    "Your draft has {}. You selected {}.",
                    files(self.draft.count()),
                    files(n)
                ),
            );
            p.label(
                Tone::Muted,
                "The current draft stays intact until the new files pass inspection.",
            );
            p.buttons(vec![
                btn(Id::Append, "Append").when(self.draft.count() + n <= mirelle_core::ROWS),
                btn(Id::Replace, "Replace draft"),
            ]);
            if self.draft.count() + n > mirelle_core::ROWS {
                p.label(
                    Tone::Alert,
                    format!(
                        "Only {} more files fit in this draft.",
                        mirelle_core::ROWS - self.draft.count()
                    ),
                );
            }
            p.footer = vec![btn(Id::Keep, "Keep current").primary()];
            return p;
        }
        if self.draft.count() == 0 {
            let mut p = Panel::new("Choose local files", "Ready", Id::Choose);
            p.label(Tone::Text,"Drop PDFs, PNGs or JPEGs onto Mirelle, or choose files to begin. Only new copies are saved.");
            p.footer = vec![
                btn(Id::Close, "Close"),
                btn(Id::Choose, "Choose files…").primary(),
            ];
            if !self.tray.live {
                p.buttons(vec![
                    btn(Id::Diagnostics, "Diagnostics…"),
                    btn(Id::Quit, "Quit"),
                ]);
            }
            if let Some(msg) = &self.notice {
                p.alert(msg);
            }
            return p;
        }
        let mut p = self.draft.panel();
        if let Some(msg) = &self.notice {
            p.alert(msg);
        }
        p
    }
}
