use super::{
    files::{self, Folder, Hash, Session},
    job::Budget,
    platform,
};
#[cfg(not(test))]
use crate::platform::launch;
#[cfg(test)]
use crate::testing::launch;
use mirelle_core::{Code, Format, Result, TOTAL_BYTES};
use mirelle_wire::{self as wire, CONTROL_MAX, Command, Outcome, Reply, Stamp, Task};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

pub(crate) struct Payload<'a> {
    pub alias: PathBuf,
    pub source: &'a Path,
    pub size: u64,
    pub digest: Hash,
}

pub(crate) struct Receipt {
    pub outcome: Outcome,
    pub folder: Folder,
}

fn inventory(out: &Path, extras: &[PathBuf]) -> Result<()> {
    let md = fs::symlink_metadata(out).map_err(|_| Code::Invalid)?;
    if !md.is_dir() || platform::invalid(&md) {
        return Err(Code::Invalid);
    }
    let mut expected = BTreeSet::from([wire::RESPONSE.rsplit('/').next().unwrap().into()]);
    for name in extras {
        expected.insert(name.file_name().ok_or(Code::Protocol)?.to_owned());
    }
    for entry in fs::read_dir(out)? {
        let item = entry?;
        if !expected.remove(&item.file_name()) || !item.file_type()?.is_file() {
            return Err(Code::Invalid);
        }
    }
    if expected.is_empty() {
        Ok(())
    } else {
        Err(Code::Invalid)
    }
}

impl Session {
    pub(crate) fn invoke(
        self: &Arc<Self>,
        budget: &Budget<'_>,
        task: Task,
        payload: &[Payload<'_>],
        limit: u64,
    ) -> Result<Receipt> {
        self.invoke_prepared(budget, task, payload, limit, |_| Ok(()))
    }

    pub(crate) fn invoke_prepared(
        self: &Arc<Self>,
        budget: &Budget<'_>,
        task: Task,
        payload: &[Payload<'_>],
        limit: u64,
        prepare: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<Receipt> {
        budget.check()?;
        let ticket = budget.job.ticket();
        let command = Command {
            stamp: Stamp::new(ticket, budget.job.next_sequence()?),
            task,
        };
        command.verify()?;
        let (extra, seconds, allowed) = match &command.task {
            Task::Inspect(_) => (vec![], 30, 0),
            Task::Create { recipe, .. } => {
                (vec![wire::candidate(recipe.format(), true)], 120, limit)
            }
            Task::Validate { .. } => (vec![], 120, 0),
            Task::ValidateFit { source, crop, .. } => (
                vec![PathBuf::from(wire::PIXELS)],
                120,
                crop.response_bytes(*source)? as u64,
            ),
            Task::IndexedFit { source, crop, .. } => (
                vec![PathBuf::from(wire::PIXELS)],
                120,
                crop.indexed_bytes(*source)?,
            ),
            Task::BandPreview { source, crop } | Task::Preview { source, crop } => (
                vec![PathBuf::from(wire::PIXELS)],
                30,
                crop.response_bytes(*source)? as u64,
            ),
        };
        let required = payload
            .iter()
            .try_fold(0u64, |acc, p| acc.checked_add(p.size).ok_or(Code::Limit))?;
        let extra_pixels = match &command.task {
            Task::ValidateFit { .. } | Task::IndexedFit { .. } => allowed,
            Task::BandPreview { source, crop } => {
                2 * wire::Band::new(*source, *crop)?.bytes() + allowed
            }
            _ => 0,
        };
        files::space(
            &self.cache,
            required.checked_add(extra_pixels).ok_or(Code::Limit)?,
        )?;
        let folder = self.folder()?;
        let root = &folder.path;
        let (input, output) = (root.join("in"), root.join("out"));
        fs::create_dir(&input)?;
        fs::create_dir(&output)?;
        let output_id = files::Directory::new(&output)?.id();
        for p in payload {
            let src = files::checked_file(p.source, TOTAL_BYTES)?;
            if files::copy_hash(&src, Some(&root.join(&p.alias)), p.size, budget)? != p.digest {
                return Err(Code::Invalid);
            }
        }
        prepare(root)?;
        budget.check()?;
        wire::encode(File::create_new(root.join(wire::REQUEST))?, &command)?;
        launch(
            &self.worker,
            root,
            budget,
            Duration::from_secs(seconds),
            allowed,
        )?;
        budget.check()?;
        if files::Directory::new(&output)?.id() != output_id {
            return Err(Code::Invalid);
        }
        let reply: Reply = wire::decode(files::checked_file(
            &root.join(wire::RESPONSE),
            (CONTROL_MAX + 4) as u64,
        )?)?;
        let outcome = command.accept(reply)?;
        inventory(&output, &extra)?;
        for path in extra {
            files::checked_file(&root.join(path), allowed)?;
        }
        Ok(Receipt { folder, outcome })
    }
}

pub(crate) fn inspect(
    session: &Arc<Session>,
    budget: &Budget<'_>,
    fmt: Format,
    file: &Path,
    size: u64,
    digest: Hash,
) -> Result<mirelle_core::Document> {
    let payload = Payload {
        alias: wire::input(0, fmt),
        source: file,
        size,
        digest,
    };
    match session
        .invoke(budget, Task::Inspect(fmt), &[payload], 0)?
        .outcome
    {
        Outcome::Inspected(doc) => Ok(doc),
        _ => Err(Code::Protocol),
    }
}

#[cfg(test)]
#[path = "process_tests.rs"]
mod tests;
