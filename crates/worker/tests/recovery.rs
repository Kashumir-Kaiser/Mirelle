mod common;
use common::*;
use mirelle_broker::Broker;
use mirelle_core::{
    Action, Approval, Code,
    diagnostics::{Log, Operation, Stage},
    state::Phase,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn bare(root: &Path) -> Broker {
    Broker::open(&root.join("cache"), &worker_path(), &[]).unwrap()
}

#[test]
fn i02_f04_replaced_or_edited_even_with_preserved_metadata() {
    for replace in [false, true] {
        let lab = Lab::new();
        let input = lab.pdf("src.pdf", &[1, 2]);
        let alias = lab.path("link.pdf");
        fs::hard_link(&input, &alias).unwrap();
        let rows = lab.inspect(&[input.clone(), alias.clone()]);
        assert_eq!(rows[0].entry().source, rows[1].entry().source);
        let b = &lab.broker;
        let dest = lab.path("two.pdf");
        let mut review = b
            .prepare(
                &b.job(2, false),
                &rows,
                &Action::Merge,
                Approval {
                    repeats: true,
                    lossy: false,
                },
                &dest,
                |_| {},
            )
            .unwrap();
        let md = fs::metadata(&alias).unwrap();
        if replace {
            fs::remove_file(&alias).unwrap();
            fs::copy(&input, &alias).unwrap();
        } else {
            write_pdf(&alias, &[2, 1], "");
        }
        fs::OpenOptions::new()
            .write(true)
            .open(&alias)
            .unwrap()
            .set_modified(md.modified().unwrap())
            .unwrap();
        let now = fs::metadata(&alias).unwrap();
        assert_eq!(md.len(), now.len());
        assert_eq!(md.modified().unwrap(), now.modified().unwrap());
        assert_eq!(review.publish(), Err(Code::Changed));
        assert!(!dest.exists());
    }
}

#[test]
fn f05_f06_folder_collision_then_exact_commit_boundary() {
    let lab = Lab::new();
    let src = lab.pdf("split.pdf", &[1, 2, 3, 4]);
    let b = &lab.broker;
    let rows = lab.inspect(std::slice::from_ref(&src));
    for cancel_first in [true, false] {
        let job = b.job(2, false);
        let out = lab.path("parts");
        let mut r = b
            .prepare(
                &job,
                &rows,
                &Action::Split(vec![2]),
                Approval::default(),
                &out,
                |_| {},
            )
            .unwrap();
        assert!(matches!(
            b.inspect(&b.job(3, false), &[], std::slice::from_ref(&src), |_| {}),
            Err(Code::Busy)
        ));
        if cancel_first {
            assert!(job.cancel());
            assert_eq!(
                r.publish_with(|| panic!("cancelled before publication")),
                Err(Code::Cancelled)
            );
            assert!(!out.exists());
            continue;
        }
        for name in ["parts", "parts (2)"] {
            let dst = lab.path(name);
            assert_eq!(r.destination(), dst);
            fs::create_dir(&dst).unwrap();
            fs::write(dst.join("keep"), "untouched").unwrap();
            assert_eq!(r.publish(), Err(Code::NameTaken));
            assert_eq!(fs::read(dst.join("keep")).unwrap(), b"untouched");
            assert_eq!(fs::read_dir(&dst).unwrap().count(), 1);
            let next = r.next_available().unwrap();
            r.approve(&next).unwrap();
        }
        assert_eq!(r.destination(), lab.path("parts (3)"));
        let written = r
            .publish_with(|| {
                assert_eq!(job.phase(), Phase::Committing);
                assert!(!job.cancel());
            })
            .unwrap();
        assert_eq!(job.phase(), Phase::Complete);
        assert!(!job.cancel());
        order(&written.join("part-001.pdf"), &[1, 2]);
        order(&written.join("part-002.pdf"), &[3, 4]);
    }
}

#[test]
fn i11_f09_wrong_inventory_blocks_the_whole_group() {
    let lab = Lab::new();
    let rows = lab.inspect(&[lab.pdf("original.pdf", &[1, 2])]);
    let b = &lab.broker;
    let destination = lab.path("approved");
    let make = || {
        b.prepare(
            &b.job(2, false),
            &rows,
            &Action::Split(vec![1]),
            Approval::default(),
            &destination,
            |_| {},
        )
        .unwrap()
    };
    let protected = lab.path("private");
    fs::write(&protected, "do not delete").unwrap();
    for fault in [
        "missing",
        "extra",
        "empty",
        "extra-dir",
        "hardlink",
        "substitute",
        "link",
    ] {
        let mut r = make();
        let path = staged(&lab.path("cache")).unwrap();
        let second = path.join("part-002.pdf");
        let result = match fault {
            "missing" => fs::remove_file(&second),
            "extra" => fs::write(path.join("extra"), "x"),
            "empty" => fs::write(&second, []),
            "extra-dir" => fs::create_dir(path.join("extra")),
            "hardlink" => fs::hard_link(&second, lab.path("other.pdf")),
            "substitute" => fs::copy(path.join("part-001.pdf"), &second).map(|_| ()),
            "link" => {
                #[cfg(unix)]
                {
                    std::os::unix::fs::symlink(&protected, path.join("other"))
                }
                #[cfg(windows)]
                {
                    std::os::windows::fs::symlink_file(&protected, path.join("other"))
                }
            }
            _ => unreachable!(),
        };
        match result {
            Ok(()) => assert!(
                matches!(r.publish(), Err(Code::Invalid | Code::Access)),
                "fault {fault}"
            ),
            Err(e) => assert!(
                cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 5 | 1314)),
                "{fault}: {e}"
            ),
        }
        assert!(!destination.exists());
        drop(r);
        assert_eq!(fs::read(&protected).unwrap(), b"do not delete");
    }
    make().publish().unwrap();
    order(&destination.join("part-002.pdf"), &[2]);
}

#[test]
fn d05_d06_d08_export_is_frozen_new_and_outside_private_roots() {
    let lab = Lab::new();
    let mut log = Log::default();
    log.set_detail(true);
    log.record(
        1,
        Stage::Worker,
        Operation::Merge,
        Some(Code::NoSpace),
        Some(1042),
    );
    let snapshot = log.freeze();
    log.record(2, Stage::Ready, Operation::None, Some(Code::Internal), None);
    let b = &lab.broker;
    let name = lab.path("reviewed.jsonl");
    for path in [
        lab.path("cache/log.jsonl"),
        lab.path("no/folder/log.jsonl"),
        lab.path("nul.jsonl"),
        lab.path("wrong.txt"),
    ] {
        assert!(b.export(&path, &snapshot).is_err());
        assert!(!path.exists());
    }
    b.export(&name, &snapshot).unwrap();
    log.clear();
    assert_eq!(b.export(&name, &log.freeze()), Err(Code::NameTaken));
    let saved = fs::read_to_string(name).unwrap();
    assert_eq!(saved, snapshot.as_str());
    assert!(!saved.contains("INTERNAL"));
    assert_ne!(saved, log.snapshot());
    assert!(saved.contains("NO_SPACE"));
}

#[test]
fn d02_d05_export_keeps_the_reviewed_bytes_when_detail_is_cleared() {
    // Same session and approved preview as the keyboard walkthrough.
    let lab = Lab::new();
    let mut log = Log::default();
    let fault = |log: &mut Log| {
        log.record(0, Stage::Shell, Operation::None, Some(Code::Prefs), None);
    };
    fault(&mut log);
    log.set_detail(true);
    fault(&mut log);
    let approved = log.freeze();
    let expected = concat!(
        "{\"v\":1,\"build\":\"",
        env!("CARGO_PKG_VERSION"),
        "\",\"detailed\":true,\"dropped\":0}\n",
        "{\"code\":\"PREFS\",\"count\":2}\n",
        "{\"v\":1,\"seq\":1,\"attempt\":0,\"event\":\"shell.fault\",\"op\":\"none\",",
        "\"result\":\"error\",\"code\":\"PREFS\",\"elapsed\":\"na\"}\n"
    );
    assert_eq!(approved.as_str(), expected);
    let path = lab.path("review.jsonl");
    let other = lab.path("second.jsonl");
    log.set_detail(false);
    assert!(!log.snapshot().contains("\"event\""));
    log.set_detail(true);
    assert!(!log.snapshot().contains("\"event\""));
    log.clear();
    lab.broker.export(&path, &approved).unwrap();
    let empty = log.freeze();
    assert_eq!(lab.broker.export(&path, &empty), Err(Code::NameTaken));
    lab.broker.export(&other, &empty).unwrap();
    assert_eq!(fs::read(path).unwrap(), expected.as_bytes());
    assert_eq!(fs::read(other).unwrap(), empty.as_str().as_bytes());
}

#[test]
fn f08_killed_process_cannot_resume_or_erase_a_result() {
    if let (Some(root), Ok(at)) = (
        std::env::var_os("MIRELLE_DISPOSABLE_RECOVERY_TEST"),
        std::env::var("MIRELLE_DISPOSABLE_AT"),
    ) {
        let path = PathBuf::from(root);
        assert!(path.join("private-test-guard").exists());
        let b = bare(&path);
        let halt = |position: &str| {
            if position == at {
                std::process::exit(73);
            }
        };
        let rows = b
            .inspect(&b.job(1, false), &[], &[path.join("source.pdf")], |_| {})
            .unwrap()
            .accepted;
        assert_eq!(rows.len(), 1);
        halt("snapshot");
        let mut r = b
            .prepare(
                &b.job(2, false),
                &rows,
                &Action::Split(vec![1]),
                Approval::default(),
                &path.join("result"),
                |p| {
                    if p.index == 1 && p.stage == Stage::Worker {
                        halt("first");
                    }
                    if p.index == 1 && p.stage == Stage::Validate {
                        halt("validate");
                    }
                },
            )
            .unwrap();
        halt("staged");
        r.publish_with(|| halt("committing")).unwrap();
        halt("saved");
        panic!("missing checkpoint")
    }
    for at in [
        "snapshot",
        "first",
        "validate",
        "staged",
        "committing",
        "saved",
    ] {
        let root = tempfile::tempdir().unwrap();
        let base = root.path();
        fs::write(base.join("private-test-guard"), []).unwrap();
        write_pdf(&base.join("source.pdf"), &[1, 2], "");
        let cache = base.join("cache");
        let active = bare(base);
        let active_name = fs::read_dir(&cache)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let marker = fs::read(active_name.join("lease")).ok();
        let lookalike = cache.join("session-00000000000000000000000000000000");
        fs::create_dir(&lookalike).unwrap();
        fs::write(lookalike.join("lease"), b"incomplete marker").unwrap();
        fs::write(lookalike.join("personal"), b"unrelated").unwrap();
        let result = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "f08_killed_process_cannot_resume_or_erase_a_result",
                "--nocapture",
            ])
            .env("MIRELLE_DISPOSABLE_RECOVERY_TEST", base)
            .env("MIRELLE_DISPOSABLE_AT", at)
            .output()
            .unwrap();
        assert_eq!(
            result.status.code(),
            Some(73),
            "{at}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 3);
        let after = bare(base);
        assert!(after.cleanup_pending());
        assert!(active_name.exists());
        assert_eq!(fs::read(active_name.join("lease")).ok(), marker);
        assert_eq!(fs::read(lookalike.join("personal")).unwrap(), b"unrelated");
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 3);
        drop(after);
        drop(active);
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 1);
        let dest = base.join("result");
        if at == "saved" {
            order(&dest.join("part-001.pdf"), &[1]);
            order(&dest.join("part-002.pdf"), &[2]);
        } else {
            assert!(!dest.exists());
        }
        order(&base.join("source.pdf"), &[1, 2]);
    }
}
