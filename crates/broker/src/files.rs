use crate::{job::Budget, platform};
use mirelle_core::{Code, RESERVED_BYTES, Result};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::SystemTime,
};

#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub(crate) struct FileId {
    pub volume: u64,
    pub index: u128,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) struct Fingerprint {
    pub id: FileId,
    pub bytes: u64,
    pub modified: SystemTime,
}

pub(crate) fn fingerprint(file: &File) -> Result<Fingerprint> {
    let md = file.metadata()?;
    if !md.is_file() || platform::invalid(&md) {
        return Err(Code::NotLocal);
    }
    Ok(Fingerprint {
        id: platform::identity(file)?,
        bytes: md.len(),
        modified: md.modified()?,
    })
}

/// Reject redirections before traversing them. The returned directory guard keeps
/// path components pinned against rename on Windows until the operation finishes.
pub(crate) struct Directory {
    path: PathBuf,
    guards: Vec<File>,
    id: FileId,
}
impl Directory {
    pub fn new(path: &Path) -> Result<Self> {
        if !path.is_absolute() {
            return Err(Code::NotLocal);
        }
        platform::valid_location(path)?;
        let mut current = PathBuf::new();
        let mut guards = vec![];
        for component in path.components() {
            match component {
                Component::Prefix(_) => {
                    current.push(component);
                    continue;
                }
                Component::Normal(_) | Component::RootDir => current.push(component),
                _ => return Err(Code::NotLocal),
            }
            let md = fs::symlink_metadata(&current)?;
            if !md.is_dir() || platform::invalid(&md) {
                return Err(Code::NotLocal);
            }
            let guard = platform::open(&current, true)?;
            let meta = guard.metadata()?;
            if !meta.is_dir() || platform::invalid(&meta) {
                return Err(Code::NotLocal);
            }
            guards.push(guard);
        }
        let id = platform::identity(guards.last().ok_or(Code::NotLocal)?)?;
        Ok(Self {
            path: path.to_owned(),
            guards,
            id,
        })
    }
    pub fn contains(&self, root: FileId) -> Result<bool> {
        for dir in &self.guards {
            if platform::identity(dir)? == root {
                return Ok(true);
            }
        }
        Ok(false)
    }
    pub fn id(&self) -> FileId {
        self.id
    }
    pub fn destination(&self, leaf: &str) -> Result<(PathBuf, &File)> {
        let dest = self.path.join(leaf);
        let live = Self::new(&self.path).map_err(|_| Code::Destination)?;
        if self.id != live.id {
            return Err(Code::Destination);
        }
        #[cfg(test)]
        crate::testing::checkpoint(crate::testing::Step::Rename)?;
        Ok((dest, self.guards.last().ok_or(Code::Destination)?))
    }

    pub fn publish(&self, src: &Path, leaf: &str, is_dir: bool, guard: &File) -> Result<()> {
        let (dest, parent) = self.destination(leaf)?;
        platform::publish(src, &dest, parent, is_dir, guard)
    }
}

pub fn read_source(path: &Path) -> Result<(File, Fingerprint)> {
    platform::valid_location(path)?;
    let _parent = Directory::new(path.parent().ok_or(Code::NotLocal)?)?;
    let md = fs::symlink_metadata(path)?;
    if !md.is_file() || platform::invalid(&md) {
        return Err(Code::NotLocal);
    }
    let handle = platform::open(path, false)?;
    let fp = fingerprint(&handle)?;
    Ok((handle, fp))
}

pub(crate) fn checked_file(path: &Path, max: u64) -> Result<File> {
    let meta = fs::symlink_metadata(path).map_err(|_| Code::Invalid)?;
    if !meta.is_file() || platform::invalid(&meta) {
        return Err(Code::Invalid);
    }
    let file = platform::reader(path)?;
    platform::plain(&file)?;
    let bytes = fingerprint(&file)?.bytes;
    if bytes == 0 || bytes > max {
        return Err(Code::Invalid);
    }
    Ok(file)
}

pub fn space(path: &Path, needed: u64) -> Result<()> {
    #[cfg(test)]
    crate::testing::checkpoint(crate::testing::Step::Reserve)?;
    if platform::free_space(path)? < needed.saturating_add(RESERVED_BYTES) {
        return Err(Code::NoSpace);
    }
    Ok(())
}

pub type Hash = [u8; 32];

/// Identical code for snapshot, byte-for-byte staging and revalidation.
pub fn copy_hash(
    mut source: &File,
    out: Option<&Path>,
    size: u64,
    budget: &Budget<'_>,
) -> Result<Hash> {
    let mut writer = out.map(File::create_new).transpose()?;
    let mut hash = Sha256::new();
    let mut buf = vec![0; 128 * 1024];
    let mut total = 0u64;
    loop {
        budget.check()?;
        let n = source.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > size {
            return Err(Code::Changed);
        }
        hash.update(&buf[..n]);
        if let Some(ref mut dest) = writer {
            #[cfg(test)]
            crate::testing::checkpoint(crate::testing::Step::Write)?;
            dest.write_all(&buf[..n])?;
        }
    }
    if total != size {
        return Err(Code::Changed);
    }
    Ok(hash.finalize().into())
}

fn nonce() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| Code::Internal)?;
    Ok(format!("{:032x}", u128::from_be_bytes(bytes)))
}

pub(crate) struct Session {
    pub cache: PathBuf,
    pub cache_id: FileId,
    pub worker: PathBuf,
    pub protected: Vec<FileId>,
    path: PathBuf,
    id: FileId,
    lease: Option<File>,
    pending: AtomicBool,
}

fn marker(name: &str, id: FileId) -> String {
    format!("MIRELLE1 {name} {:016x} {:032x}", id.volume, id.index)
}

fn verified_cleanup(path: &Path, id: FileId) -> Result<()> {
    let dir = Directory::new(path)?;
    if dir.id != id {
        return Err(Code::Cleanup);
    }
    drop(dir);
    // std::fs does not follow directory symlinks in remove_dir_all. No final
    // output ever lives beneath a session after its successful rename.
    fs::remove_dir_all(path).map_err(|_| Code::Cleanup)
}

fn recover(path: &Path, name: &str) -> Result<bool> {
    let dir = Directory::new(path)?;
    let lease_path = path.join("lease");
    let md = fs::symlink_metadata(&lease_path)?;
    if platform::invalid(&md) || !md.is_file() || md.len() > 160 {
        return Err(Code::Cleanup);
    }
    let mut lease = OpenOptions::new().read(true).write(true).open(lease_path)?;
    match lease.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => return Ok(false),
        Err(_) => return Err(Code::Cleanup),
    }
    platform::plain(&lease)?;
    let mut data = String::new();
    (&mut lease).take(161).read_to_string(&mut data)?;
    if data != marker(name, dir.id) {
        return Err(Code::Cleanup);
    }
    let id = dir.id;
    drop(dir);
    // Claim the abandoned entry while locked. A second sweep cannot claim it.
    let mut remaining = fs::read_dir(path)?;
    remaining.try_for_each(|entry| -> Result<()> {
        let item = entry?;
        if item.file_name() == "lease" {
            return Ok(());
        }
        let md = fs::symlink_metadata(item.path())?;
        if platform::invalid(&md) {
            return Err(Code::Cleanup);
        }
        if md.is_dir() {
            fs::remove_dir_all(item.path())?;
        } else {
            fs::remove_file(item.path())?;
        }
        Ok(())
    })?;
    drop(lease);
    verified_cleanup(path, id)?;
    Ok(true)
}

impl Session {
    pub fn open(cache: &Path, worker: &Path, protected: &[PathBuf]) -> Result<Arc<Self>> {
        let parent = cache.parent().ok_or(Code::Access)?;
        let _pinned = Directory::new(parent)?;
        match platform::private_dir(cache) {
            Ok(()) | Err(Code::NameTaken) => {}
            Err(code) => return Err(code),
        }
        let directory = Directory::new(cache)?;
        let mut blocked = vec![directory.id];
        for path in protected {
            blocked.push(Directory::new(path)?.id);
        }
        let mut outstanding = 0;
        let mut pending = false;
        for entry in fs::read_dir(cache)? {
            let item = entry?;
            let name = item.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            if !name
                .strip_prefix("session-")
                .is_some_and(|s| s.len() == 32 && s.bytes().all(|c| c.is_ascii_hexdigit()))
            {
                continue;
            }
            match recover(&item.path(), name) {
                Ok(true) => {}
                Ok(false) => outstanding += 1,
                Err(_) => {
                    outstanding += 1;
                    pending = true;
                }
            }
            if outstanding >= 32 {
                return Err(Code::Cleanup);
            }
        }
        let name = format!("session-{}", nonce()?);
        let path = cache.join(&name);
        platform::private_dir(&path)?;
        let id = Directory::new(&path)?.id;
        let mut lease = File::create_new(path.join("lease"))?;
        lease.try_lock().map_err(|_| Code::Cleanup)?;
        lease.write_all(marker(&name, id).as_bytes())?;
        lease.sync_all()?;
        Ok(Arc::new(Self {
            cache: cache.to_owned(),
            cache_id: directory.id,
            protected: blocked,
            worker: worker.to_owned(),
            path,
            id,
            lease: Some(lease),
            pending: AtomicBool::new(pending),
        }))
    }

    pub fn folder(self: &Arc<Self>) -> Result<Folder> {
        let path = self.path.join(nonce()?);
        platform::private_dir(&path)?;
        let id = Directory::new(&path)?.id;
        Ok(Folder {
            owner: self.clone(),
            path,
            id,
        })
    }
    pub fn pending(&self) -> bool {
        self.pending.load(Ordering::Relaxed)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.lease.take();
        let _ = verified_cleanup(&self.path, self.id);
    }
}

pub(crate) struct Folder {
    pub owner: Arc<Session>,
    pub path: PathBuf,
    id: FileId,
}
impl Drop for Folder {
    fn drop(&mut self) {
        if verified_cleanup(&self.path, self.id).is_err() {
            self.owner.pending.store(true, Ordering::Relaxed);
        }
    }
}
