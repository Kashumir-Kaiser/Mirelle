use crate::{
    Broker, Job, Progress,
    files::{self, FileId, Fingerprint, Folder, Hash},
    job::Budget,
    process::{self, Payload},
};
use mirelle_core::{
    Code, Document, Entry, FILE_BYTES, Format, PATH_UNITS, ROWS, Result, SELECTION_BYTES,
    TOTAL_BYTES, diagnostics::Stage,
};
use std::{
    collections::HashMap,
    fs::File,
    path::{Path, PathBuf},
    sync::Arc,
};

struct Snapshot {
    _folder: Folder,
    alias: PathBuf,
    source: u64,
    stamp: Fingerprint,
    digest: Hash,
    doc: Document,
}

/// Paths stay in the broker and UI. Clones share a single immutable snapshot.
#[derive(Clone)]
pub struct Row {
    original: PathBuf,
    occurrence: u64,
    snapshot: Arc<Snapshot>,
}
impl Row {
    pub fn path(&self) -> &Path {
        &self.original
    }
    pub fn bytes(&self) -> u64 {
        self.snapshot.stamp.bytes
    }
    pub fn doc(&self) -> Document {
        self.snapshot.doc
    }
    pub fn entry(&self) -> Entry {
        Entry {
            row: self.occurrence,
            source: self.snapshot.source,
            document: self.doc(),
        }
    }
    pub(crate) fn payload(&self, slot: usize) -> Payload<'_> {
        Payload {
            alias: mirelle_wire::input(slot, self.doc().format()),
            source: &self.snapshot.alias,
            size: self.bytes(),
            digest: self.snapshot.digest,
        }
    }
    pub(crate) fn recheck(&self, budget: &Budget<'_>, check_digest: bool) -> Result<File> {
        let (source, stamp) = files::read_source(&self.original)
            .map_err(|e| if e == Code::Busy { e } else { Code::Changed })?;
        if stamp != self.snapshot.stamp
            || (check_digest
                && files::copy_hash(&source, None, stamp.bytes, budget)? != self.snapshot.digest)
        {
            return Err(Code::Changed);
        }
        Ok(source)
    }
}

pub struct Intake {
    pub accepted: Vec<Row>,
    pub skipped: Vec<(PathBuf, Code)>,
}

pub fn selection_size(paths: &[PathBuf], current: usize) -> Result<()> {
    if paths.is_empty() || paths.len().saturating_add(current) > ROWS {
        return Err(Code::TooMany);
    }
    let mut bytes = 0usize;
    for p in paths {
        let units = p.to_str().ok_or(Code::Unsupported)?.encode_utf16().count() + 1;
        if units > PATH_UNITS {
            return Err(Code::Limit);
        }
        bytes += units * 2;
        if bytes > SELECTION_BYTES {
            return Err(Code::Limit);
        }
    }
    Ok(())
}

impl Broker {
    pub fn inspect(
        &self,
        job: &Job,
        keep: &[Row],
        paths: &[PathBuf],
        mut notify: impl FnMut(Progress),
    ) -> Result<Intake> {
        let _active = self.reserve()?;
        selection_size(paths, keep.len())?;
        let mut known: HashMap<FileId, Arc<Snapshot>> = keep
            .iter()
            .map(|r| (r.snapshot.stamp.id, r.snapshot.clone()))
            .collect();
        let mut unique = known.values().map(|s| s.stamp.bytes).sum::<u64>();
        let budget = job.measure();
        let mut accepted = Vec::new();
        let mut skipped = Vec::new();
        for (index, path) in paths.iter().enumerate() {
            budget.check()?;
            job.set_row(Some(index));
            notify(budget.progress(Stage::Inspect, index, paths.len()));
            let mut snapshot = || -> Result<Arc<Snapshot>> {
                let fmt = Format::from_extension(
                    path.extension()
                        .and_then(|s| s.to_str())
                        .ok_or(Code::Unsupported)?,
                )?;
                let (source, stamp) = files::read_source(path)?;
                if let Some(prev) = known.get(&stamp.id) {
                    if stamp != prev.stamp {
                        return Err(Code::Changed);
                    }
                    if fmt != prev.doc.format() {
                        return Err(Code::Unsupported);
                    }
                    return Ok(prev.clone());
                }
                if stamp.bytes == 0 {
                    return Err(Code::Unsupported);
                }
                if stamp.bytes > FILE_BYTES || unique.saturating_add(stamp.bytes) > TOTAL_BYTES {
                    return Err(Code::FileSize);
                }
                files::space(&self.session.cache, stamp.bytes * 2)?;
                let folder = self.session.folder()?;
                let alias = folder.path.join("source");
                let digest = files::copy_hash(&source, Some(&alias), stamp.bytes, &budget)?;
                if stamp != files::fingerprint(&source)? {
                    return Err(Code::Changed);
                }
                drop(source);
                let doc =
                    process::inspect(&self.session, &budget, fmt, &alias, stamp.bytes, digest)?;
                let snap = Arc::new(Snapshot {
                    _folder: folder,
                    source: self.next_id(),
                    alias,
                    stamp,
                    digest,
                    doc,
                });
                unique += stamp.bytes;
                known.insert(stamp.id, snap.clone());
                Ok(snap)
            };
            match snapshot() {
                Ok(s) => accepted.push(Row {
                    original: path.clone(),
                    occurrence: self.next_id(),
                    snapshot: s,
                }),
                Err(
                    e @ (Code::Cancelled
                    | Code::Isolation
                    | Code::Worker
                    | Code::Protocol
                    | Code::NoSpace
                    | Code::Invalid
                    | Code::Timeout),
                ) => return Err(e),
                Err(e) => skipped.push((path.clone(), e)),
            }
        }
        job.set_row(None);
        budget.check()?;
        Ok(Intake { accepted, skipped })
    }
}
