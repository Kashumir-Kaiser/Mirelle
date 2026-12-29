//! B08–B14 and B16 worker timings. The external QA driver supplies a closed synthetic
//! corpus and checks output files after the measurement interval.
use mirelle_broker::{Broker, Crop};
use mirelle_core::{Action, Approval, Code, diagnostics::Stage};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

fn ms(t: Duration) -> f64 {
    t.as_secs_f64() * 1000.
}
fn run(broker: &Broker, root: &Path, dest: &Path, request: &Value) -> Value {
    let inputs = request["inputs"].as_array().unwrap();
    let files: Vec<_> = inputs
        .iter()
        .map(|v| {
            let name = v.as_str().unwrap();
            assert_eq!(Path::new(name).file_name().unwrap(), name);
            root.join(name)
        })
        .collect();
    let op = match request["operation"].as_str().unwrap() {
        "merge" => Action::Merge,
        "split" | "cancel" => Action::Split(vec![7, 1]),
        "split100" => Action::Split((1..100).collect()),
        "extract" => Action::Extract("1,8-9".into()),
        "structure" => Action::Compress { lossy: false },
        "lossy" => Action::Compress { lossy: true },
        "image" => Action::Images {
            quality: request["quality"].as_u64().unwrap_or(85) as u8,
        },
        x => panic!("Unknown test workload {x}"),
    };
    let started = Instant::now();
    let intake = broker
        .inspect(&broker.job(1, false), &[], &files, |_| {})
        .unwrap();
    assert!(intake.skipped.is_empty(), "{:?}", intake.skipped);
    let rows = intake.accepted;
    let inspect = started.elapsed();
    let input_bytes = rows.iter().map(|r| r.bytes()).sum::<u64>();
    let target = if matches!(op, Action::Split(_)) || rows.len() > 1 && op.compares() {
        dest.join("copies")
    } else {
        dest.join(format!("output.{}", rows[0].doc().format().extension()))
    };
    let mut job = broker.job(2, op.compares());
    if request["previews"] == true
        && rows.len() == 1
        && let Ok(view) = Crop::fit(rows[0].doc(), 256)
    {
        job = job.with_first_fit(view);
    }
    let mut work = Duration::ZERO;
    let mut verify = Duration::ZERO;
    let mut last = None;
    let mut last_index = None;
    let mut last_time = Instant::now();
    let start = Instant::now();
    let cancel = request["operation"] == "cancel";
    let mut cancelled_at = None;
    let prepared = broker.prepare(
        &job,
        &rows,
        &op,
        Approval {
            repeats: true,
            lossy: true,
        },
        &target,
        |p| {
            if last == Some(Stage::Worker) {
                work += last_time.elapsed();
            }
            if last == Some(Stage::Validate) {
                verify += last_time.elapsed();
            }
            last = Some(p.stage);
            last_index = Some(p.index);
            last_time = Instant::now();
            if cancel && p.stage == Stage::Worker && p.index == 1 {
                assert!(cancelled_at.is_none());
                cancelled_at = Some(Instant::now());
                assert!(job.cancel());
            }
        },
    );
    if last == Some(Stage::Validate) {
        verify += last_time.elapsed();
    }
    let prepare = start.elapsed();
    // Failure can precede the requested cancellation, for example when
    // staging the first validated part would consume the storage reserve.
    // Preserve the actual broker reply before the scratch tree is removed.
    let code = prepared.as_ref().err().copied();
    if code != cancel.then_some(Code::Cancelled) || cancel != cancelled_at.is_some() {
        let failure = json!({
            "stage": last.map(|s| format!("{s:?}")),
            "index": last_index,
            "cancel_planned": cancel,
            "cancel_requested": cancelled_at.is_some(),
            "result": code.map_or("PREPARED", Code::label),
            "published_entries": fs::read_dir(dest).unwrap().count(),
        });
        eprintln!("Unexpected preparation result {failure}");
        fs::write(
            dest.parent().unwrap().join("failure.json"),
            failure.to_string(),
        )
        .unwrap();
        panic!("Preparation failed. See the recorded stage and broker reply.");
    }
    if cancel {
        let cancelled = cancelled_at
            .expect("cancel before the second part")
            .elapsed();
        assert_eq!(fs::read_dir(dest).unwrap().count(), 0);
        let dropping = Instant::now();
        drop(rows);
        return json!({"request":request, "inspect_ms":ms(inspect), "prepare_ms":ms(prepare),
            "worker_ms":ms(work), "validate_ms":ms(verify), "fit_ms":0., "crop_ms":0.,
            "pair_bytes":0, "save_ms":0., "cleanup_ms":ms(dropping.elapsed()),
            "job_ms":ms(prepare), "pages":0, "input_bytes":input_bytes, "saved":0,
            "candidates":[], "cancel_ms":ms(cancelled), "cancelled_before_part":2,
            "cancel_code": Code::Cancelled.label(), "cancel_index": last_index});
    }
    let mut review = prepared.unwrap();
    let mut initial = Duration::ZERO;
    let mut cropped = Duration::ZERO;
    let mut peak_preview = 0usize;
    let mut peak_live = 0usize;
    if matches!(op, Action::Images { .. }) && request["previews"] == true {
        for (i, row) in rows.iter().enumerate() {
            if review.comparisons()[i].skipped {
                continue;
            }
            let doc = row.doc();
            let (w, h) = doc.dimensions().unwrap();
            let (x, y) = (w.min(256), h.min(256));
            let crop = Crop {
                x: (w - x) / 2,
                y: (h - y) / 2,
                width: x,
                height: y,
                out_width: x,
                out_height: y,
            };
            for (mode, v) in [Crop::fit(doc, 256).unwrap(), crop].into_iter().enumerate() {
                let t = Instant::now();
                let preview = review.preview(i, v).unwrap();
                if mode == 0 {
                    initial += t.elapsed();
                } else {
                    cropped += t.elapsed();
                }
                assert_eq!(preview.pixels.len(), v.length(doc).unwrap());
                peak_preview = peak_preview.max(preview.pixels.len());
                #[cfg(feature = "lab-counters")]
                let additional = review.detail_bytes();
                #[cfg(not(feature = "lab-counters"))]
                let additional = 0;
                peak_live = peak_live.max(preview.pixels.len() + additional);
                assert!(peak_live <= 8 << 20);
            }
        }
    }
    assert!(!target.exists());
    let candidates = review
        .comparisons()
        .iter()
        .map(|c| json!({"before":c.before,"after":c.after,"skipped":c.skipped,"name":c.name}))
        .collect::<Vec<_>>();
    let count = review.count();
    let pages = review.plan().total_pages;
    let saving = Instant::now();
    if count == 0 {
        assert_eq!(review.publish(), Err(Code::NoSavings));
        assert!(!target.exists());
    } else {
        if op.compares() {
            review.approve(&target).unwrap();
            #[cfg(feature = "lab-counters")]
            assert_eq!(review.detail_bytes(), 0);
        }
        review.publish().unwrap();
        assert!(!job.cancel());
    }
    let save = saving.elapsed();
    let dropping = Instant::now();
    drop(review);
    drop(rows);
    let cleanup = dropping.elapsed();
    json!({"request":request,"inspect_ms":ms(inspect),"prepare_ms":ms(prepare),
        "worker_ms":ms(work),"validate_ms":ms(verify),"fit_ms":ms(initial),"crop_ms":ms(cropped),
        "pair_bytes":peak_preview,"pair_live_bytes":peak_live,"save_ms":ms(save),"cleanup_ms":ms(cleanup),
        "job_ms":ms(prepare+save),"pages":pages,"input_bytes":input_bytes,"saved":count,
        "candidates":candidates})
}

fn workload_inputs(dir: Option<PathBuf>) -> std::io::Result<(PathBuf, Vec<Value>)> {
    let invalid = std::io::Error::other;
    let base = dir
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| invalid("set MIRELLE_MEASURE_ROOT before running this benchmark"))?;
    let list: Vec<Value> = serde_json::from_slice(&fs::read(base.join("requests.json"))?)?;
    if list.is_empty() {
        return Err(invalid("no workload requests to measure"));
    }
    if !base.join("corpus").is_dir() {
        return Err(invalid("missing workload corpus"));
    }
    Ok((base, list))
}

#[test]
fn a_workload_cannot_pass_without_input() {
    assert!(workload_inputs(None).is_err());
    assert!(workload_inputs(Some(PathBuf::new())).is_err());
    let dir = tempfile::tempdir().unwrap();
    let input = || workload_inputs(Some(dir.path().to_owned()));
    let manifest = dir.path().join("requests.json");
    assert!(input().is_err());
    fs::write(&manifest, b"[]").unwrap();
    assert!(input().is_err());
    fs::write(&manifest, br#"[{"case":"merge"}]"#).unwrap();
    assert!(input().is_err());
    fs::create_dir(dir.path().join("corpus")).unwrap();
    assert_eq!(input().unwrap().1, [json!({"case":"merge"})]);
    assert!(!dir.path().join("results.jsonl").exists());
}

#[test]
#[ignore = "Use scripts/qa/measure.py with a freshly generated performance corpus."]
fn product_workloads() {
    let (base, list) = workload_inputs(std::env::var_os("MIRELLE_MEASURE_ROOT").map(PathBuf::from))
        .expect("invalid workload configuration");
    let source = base.join("corpus");
    let cache = base.join("cache");
    let mut log = fs::File::create_new(base.join("results.jsonl")).unwrap();
    let cleanup = Instant::now();
    let broker =
        Broker::open(&cache, Path::new(env!("CARGO_BIN_EXE_mirelle-worker")), &[]).unwrap();
    println!("Broker initialization {:.2} ms", ms(cleanup.elapsed()));
    let seconds = |name| {
        std::env::var(name)
            .map(|s| s.parse::<u64>().unwrap())
            .unwrap_or(0)
    };
    let interval = Duration::from_secs(seconds("MIRELLE_QA_SLOT"));
    let recovery = Duration::from_secs(seconds("MIRELLE_QA_RECOVERY"));
    assert!(interval.as_secs() <= 600 && recovery.as_secs() <= 30);
    let origin = Instant::now();
    let slots = list.iter().take_while(|r| r["phase"] != "post").count();
    for (index, request) in list.iter().enumerate() {
        // A post-soak B08 run uses this same broker. The first post job
        // waits for the last 10-minute slot to end. The remainder follow
        // immediately and retain the usual 30 s recovery at the end.
        let due = interval * index.min(slots) as u32;
        if !interval.is_zero() {
            std::thread::sleep(due.saturating_sub(origin.elapsed()));
        }
        let output = base.join(index.to_string());
        fs::create_dir(&output).unwrap();
        println!("{}: {} {}", index, request["case"], request["iteration"]);
        fs::write(base.join("active"), index.to_string()).unwrap();
        #[cfg(feature = "lab-counters")]
        let meter = mirelle_broker::lab::Meter::start().unwrap();
        let begin = cleanup.elapsed();
        let mut value = run(&broker, &source, &output, request);
        value["elapsed_ms"] = json!(ms(cleanup.elapsed() - begin));
        #[cfg(feature = "lab-counters")]
        {
            let usage = meter.stop().unwrap();
            value["parent_cpu_100ns"] = json!(usage.parent_cpu_100ns);
            value["worker_cpu_100ns"] = json!(usage.worker_cpu_100ns);
            if let Some(jobs) = usage.on_windows {
                value["windows_jobs"] = json!({
                    "invocations": jobs.jobs,
                    "processes": jobs.processes,
                    "peak_commit": jobs.peak_commit,
                    "read_bytes": jobs.read_bytes,
                    "written_bytes": jobs.written_bytes,
                });
            }
            assert_eq!(value.get("windows_jobs").is_some(), cfg!(windows));
        }
        value["start_ms"] = json!(ms(begin));
        if !interval.is_zero() && index < slots {
            value["scheduled_ms"] = json!(ms(due));
            let end = due + interval;
            assert!(origin.elapsed() < end, "Workload exceeded its time slot");
        }
        value["sequence"] = json!(index);
        fs::write(base.join("active"), b"-").unwrap();
        writeln!(log, "{value}").unwrap();
        log.flush().unwrap();
        assert!(!broker.cleanup_pending());
        let session = fs::read_dir(&cache)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert_eq!(
            fs::read_dir(session).unwrap().count(),
            1,
            "only the lease should remain"
        );
    }
    if !interval.is_zero() {
        std::thread::sleep((interval * slots as u32).saturating_sub(origin.elapsed()));
    }
    std::thread::sleep(recovery);
    drop(broker);
    assert_eq!(fs::read_dir(&cache).unwrap().count(), 0);
}
