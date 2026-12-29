//! I12 native NTFS checks. Use only disposable files owned by this test.
use super::{access_text, apply_dir, private_dir};
use crate::{files::Directory, platform};
use mirelle_core::Code;
use std::{
    fs,
    io::ErrorKind,
    path::Path,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

/// Compare the full ordered list of ACEs, including inheritance flags.
/// The published root's DACL is protected during the move from private
/// staging. The DACL's control flags are separate from its access entries.
fn assert_same_access(actual: &Path, reference: &Path) {
    let actual = access_text(actual).unwrap();
    let reference = access_text(reference).unwrap();
    let (_, expected) = reference.split_once('(').expect("empty reference DACL");
    // Print rights and flags only, never account identifiers.
    let flags = |s: &str| {
        s.split('(')
            .skip(1)
            .map(|a| a.split(';').take(3).collect::<Vec<_>>().join(";"))
            .collect::<Vec<_>>()
    };
    assert_eq!(flags(&actual), flags(&reference));
    assert!(actual.split_once('(').is_some_and(|(_, s)| s == expected));
}

fn file(parent: &Directory, cache: &Path, destination: &Path) {
    let staged = cache.join("one");
    let occupied = destination.join("taken.pdf");
    let output = destination.join("copy.pdf");
    fs::write(&occupied, b"keep").unwrap();
    fs::write(&staged, b"approved").unwrap();
    let guard = platform::seal(&staged, false).unwrap();
    assert_eq!(
        parent.publish(&staged, "taken.pdf", false, &guard),
        Err(Code::NameTaken)
    );
    assert_eq!(fs::read(&occupied).unwrap(), b"keep");
    assert!(!output.try_exists().unwrap());
    let id = platform::identity(&guard).unwrap();
    parent.publish(&staged, "copy.pdf", false, &guard).unwrap();
    drop(guard);
    assert!(!staged.try_exists().unwrap());
    let observed = platform::open(&output, false).unwrap();
    assert_eq!(platform::identity(&observed).unwrap(), id);
    platform::plain(&observed).unwrap();
    assert_eq!(fs::read(&output).unwrap(), b"approved");
    assert_same_access(&output, &occupied);
}

fn observe(folder: &Path, ready: mpsc::SyncSender<()>) {
    assert!(!folder.try_exists().unwrap());
    ready.send(()).unwrap();
    let started = Instant::now();
    loop {
        match fs::read_dir(folder) {
            Ok(entries) => {
                let mut seen = [false; 100];
                for entry in entries {
                    let entry = entry.unwrap();
                    assert!(entry.file_type().unwrap().is_file());
                    let data = fs::read(entry.path()).unwrap();
                    assert_eq!(data.len(), 1);
                    let n = data[0];
                    assert_eq!(
                        entry.file_name().to_str(),
                        Some(format!("part-{n:03}.pdf").as_str())
                    );
                    assert!(!std::mem::replace(&mut seen[n as usize], true));
                }
                assert!(seen.iter().all(|s| *s));
                return;
            }
            Err(err) if err.kind() == ErrorKind::NotFound => {
                assert!(started.elapsed() < Duration::from_secs(15));
                thread::yield_now();
            }
            Err(err) => panic!("observer failed with {:?}", err.kind()),
        }
    }
}

fn group(parent: &Directory, cache: &Path, destination: &Path) {
    let staged = cache.join("several");
    let occupied = destination.join("taken");
    let output = destination.join("parts");
    let reference = occupied.join("prior.pdf");
    fs::create_dir(&occupied).unwrap();
    fs::write(&reference, b"keep").unwrap();
    fs::create_dir(&staged).unwrap();
    for n in 0..100u8 {
        fs::write(staged.join(format!("part-{n:03}.pdf")), [n]).unwrap();
    }
    let guard = platform::seal(&staged, true).unwrap();
    assert_eq!(
        parent.publish(&staged, "taken", true, &guard),
        Err(Code::NameTaken)
    );
    assert_eq!(fs::read(&reference).unwrap(), b"keep");
    assert_eq!(fs::read_dir(&occupied).unwrap().count(), 1);
    let id = platform::identity(&guard).unwrap();
    let (ready, start) = mpsc::sync_channel(0);
    thread::scope(|s| {
        let observer = s.spawn(|| observe(&output, ready));
        start.recv_timeout(Duration::from_secs(15)).unwrap();
        parent.publish(&staged, "parts", true, &guard).unwrap();
        drop(guard);
        observer.join().unwrap();
    });
    assert!(!staged.try_exists().unwrap());
    assert_eq!(Directory::new(&output).unwrap().id(), id);
    assert_same_access(&output, &occupied);
    for entry in fs::read_dir(&output).unwrap() {
        let path = entry.unwrap().path();
        platform::plain(&platform::open(&path, false).unwrap()).unwrap();
        assert_same_access(&path, &reference);
    }
}

#[test]
#[ignore = "I12 needs NTFS alternate streams and hard links on Windows"]
fn i12_ntfs_verifies_the_staged_file_before_publication() {
    let lab = tempfile::tempdir().unwrap();
    let path = lab.path().join("review.jsonl");
    let body = b"approved\n";
    fs::write(&path, body).unwrap();
    drop(platform::seal(&path, false).unwrap());

    // Identical visible bytes. Only a handle-level stream query reveals the
    // second stream. A query failure must not pass as a single unnamed one.
    let stream = lab.path().join("review.jsonl:private");
    fs::write(&stream, b"not approved").unwrap();
    assert_eq!(fs::read(&path).unwrap(), body);
    assert_eq!(fs::read(&stream).unwrap(), b"not approved");
    assert!(matches!(platform::seal(&path, false), Err(Code::Invalid)));
    fs::remove_file(&stream).unwrap();
    drop(platform::seal(&path, false).unwrap());

    let alias = lab.path().join("link.jsonl");
    fs::hard_link(&path, &alias).unwrap();
    assert!(matches!(platform::seal(&path, false), Err(Code::Invalid)));
    fs::remove_file(alias).unwrap();
    drop(platform::seal(&path, false).unwrap());
    assert_eq!(fs::read(&path).unwrap(), body);
    lab.close().unwrap();
}

#[test]
#[ignore = "I12 needs actual NTFS semantics and ACL inheritance on Windows"]
fn i12_ntfs_single_file_and_complete_directory() {
    for custom in [false, true] {
        let lab = tempfile::tempdir().unwrap();
        let cache = lab.path().join("cache");
        let destination = lab.path().join("approved");
        private_dir(&cache).unwrap();
        fs::create_dir(&destination).unwrap();
        if custom {
            // Additional inherited read rights for the creator only.
            // Do not grant access to any other account or change lab policy.
            apply_dir(&destination, "(A;OICIIO;GR;;;CO)", false).unwrap();
        }
        let parent = Directory::new(&destination).unwrap();
        file(&parent, &cache, &destination);
        group(&parent, &cache, &destination);
        drop(parent);
        lab.close().unwrap();
    }
}
