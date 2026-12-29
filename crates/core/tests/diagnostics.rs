use mirelle_core::{
    Action, Code,
    diagnostics::{Log, Operation, Preferences, Stage},
};
use serde_json::Value;

fn read(log: &Log) -> Vec<Value> {
    let text = log.snapshot();
    assert!(text.len() <= 96 * 1024 && text.ends_with('\n'));
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}
#[test]
fn d01_d02_no_history_before_consent_and_clear_on_opt_out() {
    let mut log = Log::default();
    assert!(!log.detailed());
    let empty = log.snapshot();
    for e in [None, Some(Code::Cancelled), Some(Code::NoSavings)] {
        log.record(42, Stage::Publish, Operation::Image, e, Some(10));
    }
    assert_eq!(log.snapshot(), empty);
    for _ in 0..2 {
        log.record(
            5,
            Stage::Intake,
            Operation::None,
            Some(Code::Access),
            Some(555),
        );
    }
    let codes = log.snapshot();
    assert!(!codes.contains("attempt") && !codes.contains("555"));
    assert_eq!(
        read(&log)[1],
        serde_json::json!({"code":"ACCESS","count":2})
    );
    log.set_detail(true);
    assert_eq!(read(&log).len(), 2);
    log.record(7, Stage::Publish, Operation::Merge, None, Some(100));
    let detailed = read(&log);
    assert_eq!(
        detailed[2],
        serde_json::json!({"v":1,"seq":1,"attempt":7,"event":"publish.end","op":"merge","result":"ok","code":"OK","elapsed":"100ms-1s"})
    );
    log.set_detail(false);
    assert_eq!(log.snapshot(), codes);
    log.set_detail(true);
    log.clear();
    assert_eq!(read(&log).len(), 1);
    assert!(log.detailed());
    assert_eq!(Log::default().snapshot(), empty);
}

#[test]
fn d03_d07_closed_schema_private_canaries_and_time_buckets() {
    let marker = "C:\\Users\\Confidential\\photo-水.jpg\r\n{\"gps\":\"51.1\"}";
    let input = std::io::Error::other(marker);
    let code = Code::from(input);
    assert_eq!(code, Code::Access);
    let mut log = Log::default();
    log.set_detail(true);
    let stages = [
        Stage::Ready,
        Stage::Intake,
        Stage::Inspect,
        Stage::Confirm,
        Stage::Worker,
        Stage::Validate,
        Stage::Compare,
        Stage::Cancel,
        Stage::Publish,
        Stage::Cleanup,
        Stage::Shell,
    ];
    let operations = [
        Action::Merge,
        Action::Split(vec![73]),
        Action::Extract(marker.into()),
        Action::Compress { lossy: true },
        Action::Images { quality: 36 },
    ];
    for (i, stage) in stages.into_iter().enumerate() {
        let op = Operation::from(&operations[i % operations.len()]);
        let e = [
            None,
            Some(Code::Cancelled),
            Some(Code::NoSavings),
            Some(Code::PdfWarning),
            Some(code),
        ][i % 5];
        let ms = [
            None,
            Some(99),
            Some(100),
            Some(999),
            Some(1000),
            Some(9999),
            Some(10_000),
            Some(u64::MAX),
        ][i % 8];
        log.record(i as u64, stage, op, e, ms);
    }
    let text = log.snapshot();
    for private in [
        "Confidential",
        "photo",
        "jpg",
        "gps",
        "51.1",
        "水",
        "73",
        "36",
        "9999",
        "184467",
    ] {
        assert!(!text.contains(private), "{private}");
    }
    let events = read(&log);
    let detail = events
        .iter()
        .filter(|v| v.get("seq").is_some())
        .collect::<Vec<_>>();
    assert_eq!(detail.len(), stages.len());
    for (i, event) in detail.iter().enumerate() {
        assert_eq!(event.as_object().unwrap().len(), 8);
        assert_eq!(event["seq"], i + 1);
        assert_eq!(
            event["elapsed"],
            [
                "na", "lt100ms", "100ms-1s", "100ms-1s", "1s-10s", "1s-10s", "10s-plus", "10s-plus"
            ][i % 8]
        );
        assert_eq!(
            event["result"],
            ["ok", "cancelled", "skip", "warn", "error"][i % 5]
        );
    }
}

#[test]
fn d04_d06_saturating_repeats_and_two_bounded_rings() {
    let mut l = Log::default();
    l.set_detail(true);
    for _ in 0..10_000 {
        l.record(
            3,
            Stage::Inspect,
            Operation::Merge,
            Some(Code::PdfWarning),
            Some(1),
        );
    }
    let events = read(&l);
    assert_eq!(events.len(), 3);
    assert_eq!(events[1]["count"], 10_000);
    l.clear();
    for i in 0..10_000 {
        let error = if i % 2 == 0 {
            Code::Access
        } else {
            Code::Worker
        };
        l.record(i, Stage::Worker, Operation::None, Some(error), None);
    }
    let records = read(&l);
    assert_eq!(records.len(), 1 + 32 + 256);
    assert_eq!(records[0]["dropped"], (10_000 - 32) + (10_000 - 256));
    assert_eq!(records[33]["seq"], 9745);
    l.set_detail(false);
    assert_eq!(read(&l)[0]["dropped"], 9968);
    l.clear();
    assert_eq!(read(&l)[0]["dropped"], 0);
    assert_eq!(l.snapshot(), Log::default().snapshot());
}

#[test]
fn d04_d05_frozen_preview_survives_eviction_opt_out_and_clear() {
    let mut log = Log::default();
    log.set_detail(true);
    for n in 0..256 {
        log.record(
            u64::MAX - n,
            Stage::Validate,
            Operation::PdfCompress,
            Some(Code::PdfWarning),
            Some(u64::MAX),
        );
    }
    let before = log.freeze();
    let expected = log.snapshot();
    let rows = read(&log);
    assert_eq!(rows.len(), 258);
    assert_eq!(rows[1]["count"], 256);
    assert_eq!(rows[2]["attempt"], u64::MAX);
    assert_eq!(rows[257]["elapsed"], "10s-plus");
    assert!(expected.lines().skip(2).map(|s| s.len() + 1).sum::<usize>() <= 65536);
    for i in 1..=256 {
        log.record(i, Stage::Worker, Operation::Image, None, None);
    }
    let after = read(&log);
    assert_eq!(after[0]["dropped"], 256);
    assert_eq!(after[2]["seq"], 257);
    assert_eq!(after[257]["attempt"], 256);
    log.set_detail(false);
    assert_eq!(read(&log).len(), 2);
    log.clear();
    assert_eq!(log.snapshot(), Log::default().snapshot());
    assert_eq!(before.as_str(), expected);
}

#[test]
fn d09_preferences_are_exactly_version_and_flags() {
    for t in [true, false] {
        for r in [true, false] {
            let p = Preferences {
                topmost: t,
                reduced_motion: r,
            };
            assert_eq!(p.encode(), [1, t.into(), r.into()]);
            assert_eq!(Preferences::decode(&p.encode()), Some(p));
        }
    }
    for bytes in [
        &[][..],
        &[0],
        &[1, 0],
        &[1, 0, 0, 0],
        &[2, 1, 0],
        &[1, 2, 0],
        &[1, 0, 255],
    ] {
        assert_eq!(Preferences::decode(bytes), None);
    }
    assert!(Preferences::default().topmost && !Preferences::default().reduced_motion);
}

#[test]
fn d03_io_messages_cannot_leak_a_source_or_worker_detail() {
    use std::io::{Error, ErrorKind::*};
    for (kind, expected) in [
        (AlreadyExists, Code::NameTaken),
        (StorageFull, Code::NoSpace),
        (QuotaExceeded, Code::NoSpace),
        (TimedOut, Code::Timeout),
        (WouldBlock, Code::Busy),
        (PermissionDenied, Code::Access),
        (Other, Code::Access),
    ] {
        let canary = r"C:\QA private\report draft.txt";
        let code = Code::from(Error::new(kind, canary));
        assert_eq!(code, expected);
        assert_eq!(format!("{code}"), expected.message());
        assert!(!code.message().contains(canary) && !code.label().contains(canary));
    }
}
