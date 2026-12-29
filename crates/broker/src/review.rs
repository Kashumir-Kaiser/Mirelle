use super::{
    Broker, Job, Progress, Reservation, Row,
    files::{self, Directory, Fingerprint, Folder, Hash},
    job::Budget,
    platform,
    process::Payload,
};
use mirelle_core::{
    Action, Approval, Code, Format, Plan, Result, TOTAL_BYTES,
    diagnostics::Stage,
    names, savings,
    state::{Event, Phase},
};
use mirelle_wire::{self as wire, Crop, Task};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    sync::Mutex,
};

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Comparison {
    pub name: String,
    pub before: u64,
    pub after: u64,
    pub skipped: bool,
}

/// Raw, checked BGRA pixels. One before image followed by one after image.
pub struct Preview {
    pub crop: Crop,
    pub pixels: Vec<u8>,
}

/// A short-lived receipt for Open folder. It keeps no usage history and
/// holds no lock while the user is reading the success screen.
pub struct SavedFolder {
    path: PathBuf,
    id: files::FileId,
}
impl SavedFolder {
    /// Recheck every component, reject a different directory at the same
    /// name and keep the Windows path pinned while Explorer is invoked.
    pub fn visit<T>(&self, open: impl FnOnce(&Path) -> T) -> Result<T> {
        let live = Directory::new(&self.path).map_err(|_| Code::Destination)?;
        if live.id() != self.id {
            return Err(Code::Destination);
        }
        let value = open(&self.path);
        drop(live);
        Ok(value)
    }
}

mod preview;

struct Seal {
    path: PathBuf,
    fingerprint: Fingerprint,
    digest: Hash,
    guard: File,
}

/// An immutable plan plus its exact private candidates. Dropping a review
/// releases its guards and scratch, with no publication.
pub struct Review {
    broker: Broker,
    job: Job,
    originals: Vec<Row>,
    plan: Plan,
    parent: Directory,
    destination: PathBuf,
    base_name: String,
    directory: bool,
    staged: PathBuf,
    detail: Mutex<Option<preview::Detail>>,
    comparisons: Vec<Comparison>,
    files: Vec<Option<Seal>>,
    _folder: Folder,
    _reservation: Reservation,
}

fn recheck(rows: &[Row], budget: &Budget<'_>) -> Result<Vec<File>> {
    let mut opened = Vec::new();
    let mut checked = std::collections::BTreeSet::new();
    for (index, row) in rows.iter().enumerate() {
        budget.job.set_row(Some(index));
        // Still open and compare every path, including distinct hard links.
        // Hold the first read handle while checking aliases of the same file.
        opened.push(row.recheck(budget, checked.insert(row.entry().source))?);
    }
    budget.job.set_row(None);
    Ok(opened)
}
fn leaf(path: &Path, expected: Option<Format>) -> Result<&str> {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or(Code::BadName)?;
    names::validate(name, expected)?;
    Ok(name)
}

impl Broker {
    pub fn prepare(
        &self,
        job: &Job,
        rows: &[Row],
        action: &Action,
        approval: Approval,
        destination: &Path,
        mut notify: impl FnMut(Progress),
    ) -> Result<Review> {
        let reservation = self.reserve()?;
        if job.phase() != Phase::Running || job.compare() != action.compares() {
            job.check()?;
            return Err(Code::Protocol);
        }
        let budget = job.measure();
        let entries = rows.iter().map(Row::entry).collect::<Vec<_>>();
        let plan = Plan::build(&entries, action)?;
        plan.check(approval)?;
        let count = plan.outputs.len();
        let directory = count > 1;
        let parent = self.parent(destination)?;
        let top = leaf(
            destination,
            (!directory).then_some(plan.outputs[0].expected.format()),
        )?;
        let names = if directory {
            names::child_names(
                action,
                &rows
                    .iter()
                    .map(|r| (r.path(), r.doc().format()))
                    .collect::<Vec<_>>(),
                count,
            )?
        } else {
            vec![top.to_string()]
        };
        let folder = self.session.folder()?;
        let staged = folder.path.join("payload");
        if directory {
            fs::create_dir(&staged)?;
        }
        drop(recheck(rows, &budget)?);
        let sources: Vec<_> = rows.iter().map(Row::doc).collect();
        let mut files = Vec::with_capacity(count);
        let mut comparisons = Vec::with_capacity(count);
        let mut used = 0;
        let mut detail = None;
        for (index, output) in plan.outputs.iter().enumerate() {
            budget.check()?;
            let slots = output.recipe.slots();
            job.set_row(if slots.len() == 1 {
                Some(slots[0])
            } else {
                None
            });
            let fmt = output.expected.format();
            let mut payload: Vec<_> = slots.iter().map(|&slot| rows[slot].payload(slot)).collect();
            let before = payload.iter().map(|p| p.size).sum::<u64>();
            let limit = TOTAL_BYTES - used;
            files::space(
                &self.session.cache,
                before.saturating_add(before.min(limit)),
            )?;
            notify(budget.progress(Stage::Worker, index, count));
            let create = Task::Create {
                recipe: output.recipe.clone(),
                sources: sources.clone(),
            };
            let generated = self.session.invoke(&budget, create, &payload, limit)?;
            let candidate = generated.folder.path.join(wire::candidate(fmt, true));
            // Keep the original worker output pinned, not just its validator
            // snapshot. Deny writes and deletion until its checked bytes have
            // moved into a separate broker-owned, sealed staging object.
            let source = platform::open(&candidate, false)?;
            platform::plain(&source)?;
            let generated_stamp = files::fingerprint(&source)?;
            let after = generated_stamp.bytes;
            if after == 0 || after > limit {
                return Err(Code::Invalid);
            }
            let digest = files::copy_hash(&source, None, after, &budget)?;
            payload.push(Payload {
                alias: wire::candidate(fmt, false),
                source: &candidate,
                size: after,
                digest,
            });
            notify(budget.progress(Stage::Validate, index, count));
            let skipped = action.compares() && savings(before, after)?.is_none();
            // One selected JPEG only. A hint cannot change the plan, skip
            // validation or retain pixels from another row. Large inputs
            // keep the independent single-image validation path.
            let doc = output.expected;
            let early = job.first_fit().filter(|crop| {
                !skipped
                    && count == 1
                    && rows.len() == 1
                    && job.compare()
                    && before.max(after) <= 16 << 20
                    && doc.dimensions().is_some_and(|(w, h)| w * h <= 16_000_000)
                    && crop.fit_detail(doc).is_ok_and(|v| v.is_some())
            });
            if let Some(crop) = early
                && preview::eligible(&self.session.cache, doc, crop, &payload)
            {
                let task = Task::IndexedFit {
                    source: doc,
                    crop,
                    validate: Some(output.recipe.clone()),
                };
                let receipt =
                    self.session
                        .invoke(&budget, task, &payload, crop.indexed_bytes(doc)?)?;
                detail = Some(preview::Detail::indexed(receipt, doc, crop, &budget)?);
            } else if let Some(crop) = early {
                let size = crop.response_bytes(doc)? as u64;
                let validate = Task::ValidateFit {
                    recipe: output.recipe.clone(),
                    source: doc,
                    crop,
                };
                let receipt = self.session.invoke(&budget, validate, &payload, size)?;
                let pixels = files::checked_file(&receipt.folder.path.join(wire::PIXELS), size)?;
                detail = Some(preview::Detail::from_fit(pixels, doc, crop)?);
            } else {
                let validate = Task::Validate {
                    recipe: output.recipe.clone(),
                    sources: sources.clone(),
                };
                self.session.invoke(&budget, validate, &payload, 0)?;
            }
            let name = names[index].clone();
            if skipped {
                files.push(None);
            } else {
                used += after;
                files::space(&self.session.cache, after)?;
                let path = if directory {
                    staged.join(&name)
                } else {
                    staged.clone()
                };
                let candidate = files::checked_file(&candidate, after)?;
                if files::fingerprint(&candidate)? != generated_stamp
                    || files::copy_hash(&candidate, Some(&path), after, &budget)? != digest
                    || files::fingerprint(&source)? != generated_stamp
                {
                    return Err(Code::Invalid);
                }
                let output_file = File::options().write(true).open(&path)?;
                output_file.sync_all()?;
                drop(output_file);
                let guard = if directory {
                    platform::open(&path, false)?
                } else {
                    platform::seal(&path, false)?
                };
                platform::plain(&guard)?;
                let fingerprint = files::fingerprint(&guard)?;
                files.push(Some(Seal {
                    path,
                    fingerprint,
                    digest,
                    guard,
                }));
            }
            comparisons.push(Comparison {
                name,
                before,
                after,
                skipped,
            });
        }
        job.set_row(None);
        budget.check()?;
        job.transition(Event::Validated)?;
        Ok(Review {
            broker: self.clone(),
            job: job.clone(),
            originals: rows.to_vec(),
            plan,
            parent,
            destination: destination.to_owned(),
            base_name: top.into(),
            directory,
            staged,
            detail: Mutex::new(detail),
            comparisons,
            files,
            _folder: folder,
            _reservation: reservation,
        })
    }
}

impl Review {
    pub fn plan(&self) -> &Plan {
        &self.plan
    }
    pub fn destination(&self) -> &Path {
        &self.destination
    }
    pub fn comparisons(&self) -> &[Comparison] {
        &self.comparisons
    }
    pub fn count(&self) -> usize {
        self.comparisons.iter().filter(|c| !c.skipped).count()
    }
    pub fn is_directory(&self) -> bool {
        self.directory
    }
    pub fn job(&self) -> Job {
        self.job.clone()
    }

    pub fn next_available(&self) -> Result<PathBuf> {
        let initial = &self.base_name;
        for n in 2..=10_000 {
            let suggestion =
                self.destination
                    .with_file_name(names::numbered(initial, self.directory, n));
            if !suggestion.try_exists()? {
                return Ok(suggestion);
            }
        }
        Err(Code::NameTaken)
    }

    /// Explicit approval required for every comparison and every new name.
    pub fn approve(&mut self, target: &Path) -> Result<()> {
        if self.count() == 0 {
            return Err(Code::NoSavings);
        }
        if target.parent() != self.destination.parent() {
            return Err(Code::Destination);
        }
        let name = leaf(
            target,
            (!self.directory).then_some(self.plan.outputs[0].expected.format()),
        )?;
        self.job.transition(Event::Approve)?;
        *self.detail.get_mut().unwrap_or_else(|e| e.into_inner()) = None;
        self.destination = target.to_owned();
        if !self.directory {
            self.comparisons[0].name = name.to_owned();
        }
        Ok(())
    }

    fn verify(&self, budget: &Budget<'_>) -> Result<()> {
        if self.directory {
            let dir = Directory::new(&self.staged).map_err(|_| Code::Invalid)?;
            if dir.id().volume != self.parent.id().volume {
                return Err(Code::Invalid);
            }
            let mut seen = 0;
            for entry in fs::read_dir(&self.staged)? {
                let entry = entry?;
                if !entry.file_type()?.is_file()
                    || !self.files.iter().flatten().any(|s| s.path == entry.path())
                {
                    return Err(Code::Invalid);
                }
                seen += 1;
            }
            if seen != self.count() {
                return Err(Code::Invalid);
            }
        }
        for item in self.files.iter().flatten() {
            let file = files::checked_file(&item.path, TOTAL_BYTES)?;
            if item.fingerprint != files::fingerprint(&file)?
                || item.fingerprint != files::fingerprint(&item.guard)?
                || files::copy_hash(&file, None, item.fingerprint.bytes, budget)? != item.digest
            {
                return Err(Code::Invalid);
            }
        }
        Ok(())
    }

    pub fn publish(&mut self) -> Result<PathBuf> {
        self.publish_with(|| {})
    }

    pub fn publish_with(&mut self, committing: impl FnOnce()) -> Result<PathBuf> {
        self.publish_receipt(committing).map(|(path, _)| path)
    }

    /// Notify the UI at the exact cancellation boundary without waiting for it.
    pub fn publish_receipt(&mut self, committing: impl FnOnce()) -> Result<(PathBuf, SavedFolder)> {
        self.job.check()?;
        if self.count() == 0 {
            return Err(Code::NoSavings);
        }
        if self.job.phase() != Phase::Ready {
            return Err(Code::Choice);
        }
        let budget = self.job.measure();
        let _sources = recheck(&self.originals, &budget)?;
        self.verify(&budget)?;
        let name = leaf(&self.destination, None)?;
        // For a file, the sealed handle stays live from validation through
        // every approved rename attempt. NTFS requires a directory's children
        // to be closed before a rename. Open and pin the directory first.
        let dir_handle = if self.directory {
            Some(platform::seal(&self.staged, true)?)
        } else {
            None
        };
        let receipt = match &dir_handle {
            Some(folder) => SavedFolder {
                path: self.destination.clone(),
                id: platform::identity(folder)?,
            },
            None => SavedFolder {
                path: self
                    .destination
                    .parent()
                    .ok_or(Code::Destination)?
                    .to_owned(),
                id: self.parent.id(),
            },
        };
        budget.check()?;
        self.job.transition(Event::BeginSave)?;
        committing();
        let mut identities = Vec::new();
        let handle = if let Some(ref handle) = dir_handle {
            identities = std::mem::take(&mut self.files)
                .into_iter()
                .map(|s| s.map(|s| (s.path, s.fingerprint, s.digest)))
                .collect();
            handle
        } else {
            &self.files[0].as_ref().ok_or(Code::Invalid)?.guard
        };
        let result = self
            .parent
            .publish(&self.staged, name, self.directory, handle);
        drop(dir_handle);
        match result {
            Ok(()) => {
                self.job.transition(Event::Saved)?;
                self.files.clear();
                Ok((self.destination.clone(), receipt))
            }
            Err(Code::NameTaken) => {
                for seal in identities {
                    self.files
                        .push(if let Some((path, fingerprint, digest)) = seal {
                            let guard = platform::open(&path, false)?;
                            platform::plain(&guard)?;
                            if files::fingerprint(&guard)? != fingerprint {
                                return Err(Code::Invalid);
                            }
                            Some(Seal {
                                path,
                                fingerprint,
                                digest,
                                guard,
                            })
                        } else {
                            None
                        });
                }
                self.job.transition(Event::Collision)?;
                Err(Code::NameTaken)
            }
            Err(code) => {
                self.job.transition(Event::Fail)?;
                Err(code)
            }
        }
    }
}
