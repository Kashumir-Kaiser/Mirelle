"""Validate raw timing evidence and summarize distinct sessions using nearest-rank p95.

Use after measure.py, codecs.py, the planner example, UI stress test or cancel test.
Keeps warm-ups in the raw logs. Never extrapolates a Windows result from a host trial.
"""
import argparse
from collections import defaultdict
import csv
import json
from math import ceil, isfinite
from pathlib import Path
from statistics import median

MIB = 2 ** 20


def load(path):
    return json.loads(path.read_text(encoding="utf-8"))


def lines(path):
    with path.open(encoding="utf-8") as source:
        return [json.loads(line) for line in source]


def table(path):
    with path.open(encoding="utf-8-sig", newline="") as data:
        return list(csv.DictReader(data))


def ensure(ok, msg):
    if not ok:
        raise ValueError(msg)


def stats(values):
    sample = [float(v) for v in values]
    n = len(sample)
    ensure(n and all(isfinite(x) and x >= 0 for x in sample), "Empty or invalid observations")
    if n < 20:
        return {"n": n, "observations": sample, "max": max(sample)}
    return {"n": n, "median": median(sample), "p95": sorted(sample)[ceil(.95 * n) - 1], "max": max(sample)}


def summary(rows, keys):
    return {key: stats(r[key] for r in rows) for key in keys}


def residency(rows, samples, config):
    """Check wall-clock evidence and samples outside the active job windows."""
    slot = config.get("interval_s", 0)
    recovery = config.get("recovery_s", 0)
    if not (slot or recovery):
        return None
    times = [float(s["elapsed_s"]) for s in samples]
    ensure(len(times) > 1 and all(a <= b for a, b in zip(times, times[1:])),
           "Non-monotonic or missing resource trace")
    intervals = []
    planned_rows = rows
    post = []
    if config.get("suite") == "endurance":
        count = 4 * config["runs"]
        planned_rows, post = rows[:count], rows[count:]
        ensure(4 <= slot <= 600 and len(planned_rows) == count and recovery == 30 and len(post) == 100,
               "Missing B16 or post-soak B08 phase")
        ensure(all(r["request"]["phase"] == "scheduled" for r in planned_rows), "Untimed endurance job")
        ensure(all(r["request"]["phase"] == "post" and "scheduled_ms" not in r for r in post),
               "Unexpected post-soak slot")
        ensure(post[0]["start_ms"] >= count * slot * 1000, "Post-soak sequence began early")
        for a, b in zip(rows, rows[1:]):
            ensure(a["start_ms"] + a["elapsed_ms"] <= b["start_ms"] + .001, "Overlapping jobs")
    if slot:
        for k, row in enumerate(planned_rows):
            planned = k * slot
            begin = row["start_ms"] / 1000
            end = begin + row["elapsed_ms"] / 1000
            ensure(row["scheduled_ms"] == planned * 1000, "Incorrect slot")
            ensure(planned <= begin < end < planned + slot, "Missed a scheduled slot")
            intervals.append((end, planned + slot))
        minimum = len(planned_rows) * slot
    if recovery:
        last = rows[-1]
        end = (last["start_ms"] + last["elapsed_ms"]) / 1000
        intervals.append((end, end + recovery))
        minimum = end + recovery
    ensure(times[-1] >= minimum - .5, "Truncated endurance observation")
    resting = []
    for left, right in intervals:
        # Require a settled sample near the end of each interval. Keep a
        # guard around timed work for the test process startup offset.
        lower = max(left + .25, right - 2)
        stop = right - .1
        selection = [s for t, s in zip(times, samples) if lower <= t < stop and not s["sequence"]]
        ensure(bool(selection), "No quiet samples at end of interval")
        ensure(all(int(s["children"]) == 0 for s in selection), "Lingering worker between jobs")
        resting.append(selection[-1])
    result = {"duration_s": times[-1], "longest_sample_gap_s": max(b - a for a, b in zip(times, times[1:])),
              "intervals_checked": len(resting), "end_handles_or_fds": int(resting[-1]["handles_or_fds"]),
              "end_rss_mib": int(resting[-1]["root_rss"]) / MIB,
              "eight_hour_schedule": slot == 600 and len(planned_rows) == 48}
    if slot:
        result["max_start_lag_ms"] = max(r["start_ms"] - r["scheduled_ms"] for r in planned_rows)
        result["settled_handles_or_fds"] = stats(s["handles_or_fds"] for s in resting)
        result["settled_rss_mib"] = stats(int(s["root_rss"]) / MIB for s in resting)
    if all(s.get("private_commit") for s in resting):
        result["settled_private_commit_mib"] = stats(int(s["private_commit"]) / MIB for s in resting)
    if post:
        # A sparse list of final samples cannot demonstrate continuous
        # residency. The low-rate observer is scheduled every second.
        ensure(0 <= times[0] < 1 and result["longest_sample_gap_s"] <= 5,
               "Incomplete observer coverage across the soak")
        start, stop = resting[-2:]
        result["post_soak"] = dict(jobs=len(post), recovery_s=recovery,
            handles_or_fds_change=int(stop["handles_or_fds"]) - int(start["handles_or_fds"]),
            rss_change_mib=(int(stop["root_rss"]) - int(start["root_rss"])) / MIB)
        if start.get("private_commit") and stop.get("private_commit"):
            result["post_soak"]["commit_change_mib"] = (int(stop["private_commit"]) - int(start["private_commit"])) / MIB
    return result


def cadence(samples, config):
    """Describe actual intervals and time in the observer, including gaps."""
    times = [float(row["elapsed_s"]) for row in samples]
    ensure(times and all(isfinite(t) and t >= 0 for t in times) and
           all(a < b for a, b in zip(times, times[1:])), "Invalid sample clock")
    result = {"samples": len(times)}
    if config.get("storage_samples") or any("free_bytes" in row for row in samples):
        values = [str(row.get("free_bytes")) for row in samples]
        ensure(all(v.isascii() and v.isdigit() and int(v) < 2**64 for v in values),
               "Missing or invalid available disk space")
        result["minimum_free_bytes"] = min(map(int, values))
        result["end_free_bytes"] = int(values[-1])
    if len(times) >= 2:
        periods = [(b - a) * 1000 for a, b in zip(times, times[1:])]
        result["period_ms"] = stats(periods)
        if not config.get("interval_s"):
            result["gaps_over_100_ms"] = sum(v > 100 for v in periods)
    if "sample_period_ms" in config:
        ensure(config["sample_period_ms"] == 50 and
               config["sampler"] == ("private-session" if config["system"] == "Linux" else "process-tree"),
               "Unexpected sampling policy")
        result.update(collect_ms=stats(r["collect_ms"] for r in samples),
                      late_ms=stats(r["late_ms"] for r in samples))
        if "child_restart_limit" in config or any("child_exit_restarts" in r for r in samples):
            counts = [str(row.get("child_exit_restarts")) for row in samples]
            ensure(config.get("child_restart_limit") == 2 and
                   all(value in ("0", "1", "2") for value in counts) and
                   all("lost_snapshots" not in r for r in samples), "Invalid child exit records")
            result.update(child_exit_restarts=sum(map(int, counts)),
                          observations_restarted=sum(c != "0" for c in counts))
        else:
            # Earlier recordings could lose entire samples, including the
            # root counters, when a worker exited. Preserve the recorded loss.
            counts = [int(row["lost_snapshots"]) for row in samples]
            ensure(counts[0] >= 0 and counts == sorted(counts), "Invalid missed sample count")
            result["lost_snapshots"] = counts[-1]
    return result


def account(row, config):
    """Require the promised per-request counters. Older traces only have samples."""
    if "accounting" not in config:
        return []
    native = config["system"] == "Windows"
    ensure(config["accounting"] == ("job-object" if native else "getrusage"),
           "Wrong accounting source for this system")
    ensure(("windows_jobs" in row) == native, "Missing or misplaced native job record")
    for key in ("parent_cpu_100ns", "worker_cpu_100ns"):
        ensure(type(row.get(key)) is int and 0 <= row[key] < 2**64, "Bad CPU observation")
    row["parent_cpu_s"] = row["parent_cpu_100ns"] / 10_000_000
    row["worker_cpu_s"] = row["worker_cpu_100ns"] / 10_000_000
    row["total_cpu_s"] = row["parent_cpu_s"] + row["worker_cpu_s"]
    fields = ["parent_cpu_s", "worker_cpu_s", "total_cpu_s"]
    if native:
        data = row["windows_jobs"]
        ensure(isinstance(data, dict) and set(data) ==
               {"invocations", "processes", "read_bytes", "written_bytes", "peak_commit"} and
               all(type(v) is int and 0 <= v < 2**64 for v in data.values()), "Invalid job counters")
        ensure(0 < data["invocations"] <= data["processes"] and
               0 < data["peak_commit"] <= 768 * MIB, "Invalid process or commit limit")
        for key in ("invocations", "processes", "read_bytes", "written_bytes"):
            row["job_" + key] = data[key]
            fields.append("job_" + key)
        row["job_peak_commit_mib"] = data["peak_commit"] / MIB
        fields.append("job_peak_commit_mib")
    return fields


def check_cancellation(row, config):
    ensure(row.get("cancelled_before_part") == 2 and not row["saved"] and not row["candidates"]
           and 0 <= row["cancel_ms"] <= row["prepare_ms"], "Incomplete cancellation evidence")
    if config.get("cancel_reply") or "cancel_code" in row or "cancel_index" in row:
        ensure(row.get("cancel_code") == "CANCELLED" and type(row.get("cancel_index")) is int
               and row["cancel_index"] == 1, "Expected an accepted cancellation before part two")


def check_preview(row, config):
    """Validate the peak display and retained detail together, including warm-up."""
    pair = row["pair_bytes"]
    ensure(type(pair) is int and 0 <= pair <= 8 * MIB, "Invalid preview size")
    if "preview_layout" not in config:
        ensure("pair_live_bytes" not in row, "Unidentified preview layout")
        return
    ensure(config["preview_layout"] == "fit-detail-v2", "Unexpected preview layout")
    if row["request"]["operation"] == "cancel":
        ensure(pair == 0, "Unexpected cancellation preview")
        return
    live = row.get("pair_live_bytes")
    ensure(type(live) is int and pair <= live <= 8 * MIB, "Invalid total preview memory")
    if not row["request"]["previews"] or not row["saved"]:
        ensure(live == 0, "Unexpected preview data")
    else:
        ensure(pair > 0, "Missing requested preview")
        if row["request"]["case"] == "jpg12":
            ensure(pair == 256 * 256 * 8 and live == pair + 704 * 704 * 8,
                   "Missing center detail for 12 MP comparison")


def jobs(folder, config):
    from measure import requests
    from types import SimpleNamespace
    result = []
    for number in range(1, config["sessions"] + 1):
        session = folder / f"session-{number}"
        rows = lines(session / "results.jsonl")
        verification = load(session / "checks.json")
        samples = table(session / "samples.csv")
        ensure(bool(samples), f"Missing sampler data in {session}")
        active = defaultdict(list)
        for sample in samples:
            if sample["sequence"]:
                seq = int(sample["sequence"])
                ensure(0 <= seq < len(rows), "Unexpected sample index")
                active[seq].append(sample)
        if config["suite"] == "corpus":
            # Recover only the synthetic path names. No dependency on the original corpus folder.
            class Inventory:
                def glob(self, pattern):
                    return [Path(name) for name in load(folder / "corpus.json") if Path(name).match(pattern)]
            corpus = Inventory()
        else:
            corpus = folder
        expected = requests(SimpleNamespace(**config, corpus=corpus), number)
        ensure([r["request"] for r in rows] == expected, f"Incorrect or incomplete trial sequence in {session}")
        ensure([r["sequence"] for r in rows] == list(range(len(rows))), "Non-contiguous job log")
        ensure(verification["jobs"] == len(rows), "Oracle count mismatch")
        ensure(verification["saved"] == sum(r["saved"] for r in rows), "Unverified saved files")
        groups = defaultdict(list)
        counters = []
        for row in rows:
            counters = account(row, config)
            check_preview(row, config)
            if row["request"]["operation"] == "cancel":
                check_cancellation(row, config)
            if row["request"]["iteration"]:
                row["comparison_ms"] = row["prepare_ms"] + row["fit_ms"]
                row["saved_bytes"] = sum(c["after"] for c in row["candidates"] if not c["skipped"])
                if row["pages"]:
                    row["pages_per_s"] = 1000 * row["pages"] / row["job_ms"]
                groups[row["request"]["case"]].append(row)
        cases = {}
        for case, entries in sorted(groups.items()):
            repeats = 50 if config["suite"] == "endurance" and case.startswith("post-") else config["runs"]
            ensure(len(entries) == repeats, "Missing repetition")
            keys = ["inspect_ms", "job_ms", "worker_ms", "validate_ms", "prepare_ms", "save_ms",
                    "cleanup_ms", "elapsed_ms", "input_bytes", "saved_bytes", *counters]
            if entries[0]["request"]["previews"]:
                keys += ["fit_ms", "crop_ms", "comparison_ms", "pair_bytes"]
                if "preview_layout" in config:
                    keys.append("pair_live_bytes")
            if entries[0]["request"]["operation"] == "cancel":
                keys.append("cancel_ms")
            if "pages_per_s" in entries[0]:
                keys += ["pages_per_s"]
            data = summary(entries, keys)
            data["saved"] = sum(r["saved"] for r in entries)
            data["skipped"] = sum(c["skipped"] for r in entries for c in r["candidates"])
            observed = [s for row in entries for s in active[row["sequence"]]]
            data["samples"] = len(observed)
            data["jobs_sampled"] = sum(bool(active[row["sequence"]]) for row in entries)
            if observed:
                data["peak_sampled_tree_rss_mib"] = max(int(s["root_rss"]) + int(s["children_rss"])
                                                       for s in observed) / MIB
                if all(s.get("private_commit") for s in observed):
                    data["peak_sampled_tree_commit_mib"] = max(int(s["private_commit"]) +
                                                              int(s["children_private_commit"]) for s in observed) / MIB
            cases[case] = data
        quality = defaultdict(list)
        for score in verification["scores"]:
            quality[score["case"]].append(score["ssim"])
            if score.get("crop_300_ssim") is not None:
                quality[score["case"] + "_crop300"].append(score["crop_300_ssim"])
        result.append(dict(session=number, cadence=cadence(samples, config), verified_jobs_including_warmup=len(rows),
                           saved_including_warmup=verification["saved"], measured_jobs=sum(map(len, groups.values())),
                           min_ssim={k: min(v) for k, v in quality.items()}, cases=cases))
        if config.get("linux_context"):
            from linux_context import inspect
            ensure(config["system"] == "Linux", "Unexpected scheduling counters")
            values = inspect(session / "context.json")
            ensure(values["elapsed_s"] >= float(samples[-1]["elapsed_s"]), "Scheduling record is too short")
            result[-1]["linux_context"] = values
        held = residency(rows, samples, config)
        if held:
            result[-1]["residency"] = held
    return {"build": config, "sessions": result}


def paired(baseline, changed):
    """95% bootstrap interval for median paired percentage change, seed 41."""
    import numpy as np
    ensure(len(baseline) == len(changed) > 0, "Unpaired samples")
    a, b = np.asarray(baseline, dtype=float), np.asarray(changed, dtype=float)
    ensure(np.all(a > 0) and np.all(b >= 0) and np.all(np.isfinite(a + b)), "Invalid or zero baseline")
    delta = 100 * (b - a) / a
    note = {"n": len(a), "median_percent": float(np.median(delta))}
    if len(a) >= 20:
        rng = np.random.default_rng(41)
        draws = np.concatenate([np.median(rng.choice(delta, (100, len(a)), replace=True), axis=1)
                                for _ in range(100)])
        note["ci95_percent"] = np.percentile(draws, [2.5, 97.5]).tolist()
    else:
        note["observations_percent"] = delta.tolist()
    return note


def codecs(folder, config):
    cases = defaultdict(dict)
    for row in table(folder / "timings.csv"):
        key = (row["input"], int(row["session"]), row["mode"])
        index = int(row["iteration"])
        ensure(index not in cases[key], "Duplicate timing")
        ensure(int(row["smaller"]) == int(int(row["bytes_out"]) < int(row["bytes_in"])), "Incorrect size verdict")
        row["ms_per_mpx"] = float(row["ms"]) / float(row["megapixels"]) if row["megapixels"] else None
        cases[key][index] = row
    sources = config["sources"] + ["optimized-" + p for p in config["sources"] if p.endswith(".png")]
    ensure(len(cases) == len(sources) * 3 * config["sessions"], "Missing or unexpected cases")
    measured = []
    for source in sources:
        pdf = source.endswith(".pdf")
        modes = ["standard", "level9", "lossy75"] if pdf else ["0", "1", "2"]
        for s in range(1, config["sessions"] + 1):
            baseline = {}
            for mode in modes:
                group = cases[source, s, mode]
                ensure(sorted(group) == list(range(config["runs"] + 1)), f"Missing trial for {source}/{mode}")
                rows = [group[i] for i in sorted(group) if i > 0]
                metrics = summary(rows, ["ms", "bytes_in", "bytes_out"] + ([] if pdf else ["ms_per_mpx"]))
                if mode == modes[0]:
                    baseline = rows
                else:
                    for key in ("ms", "bytes_out"):
                        metrics[key + "_vs_first"] = paired([x[key] for x in baseline], [x[key] for x in rows])
                measured.append(dict(session=s, input=source, mode=mode, metrics=metrics,
                                     skipped=sum(1 - int(r["smaller"]) for r in rows)))
    return {"build": config, "cases": measured}


def resources(folder):
    rows = table(folder / "resources.csv")
    ensure([int(r["cycles"]) for r in rows] == list(range(0, 1001, 50)), "Incomplete UI cycles")
    fields = ["gdi", "user", "handles", "commit_bytes", "private_ws"]
    result = {}
    for name in fields:
        y = [int(r[name]) for r in rows]
        if min(y) <= 0:
            result[name] = {"available": False}
            continue
        x = [int(r["cycles"]) for r in rows]
        slope = sum((i - 500) * v for i, v in zip(x, y)) / sum((i - 500) ** 2 for i in x)
        result[name] = {"available": True, "delta": y[-1] - y[0], "peak": max(y),
                        "median_delta": median(y[-5:]) - median(y[:5]), "slope_per_cycle": slope}
    return result


def ui(folder):
    groups = defaultdict(list)
    for r in table(folder / "events.csv"):
        groups[r["case"]].append(r)
    ensure(set(groups) == {"move", "valid", "invalid"}, "Missing UI workload")
    for case, group in groups.items():
        ensure([int(r["iteration"]) for r in group] == list(range(1, 101)), f"Missing input for {case}")
    result = {"input_ms": {k: stats(float(r["microseconds"]) / 1000 for r in v) for k, v in groups.items()},
              "resources": resources(folder)}
    if (folder / "edit.csv").is_file():
        result["edit_ms"] = edit_phases(groups, table(folder / "edit.csv"))
    return result


EDIT_STAGES = ("pre_layout", "layout", "widgets", "paint", "remaining")
AFTER_PAINT = ("poll", "message", "event", "overhead")


def has_pump_detail(rows):
    return any(prefix + key + "_us" in row for row in rows
               for prefix in ("", "undo_") for key in AFTER_PAINT)


def edit_clock(row, dispatch, prefix="", *, pump=False):
    """The post-paint durations subdivide the remainder, never add to it."""
    def count(key):
        value = str(row.get(prefix + key))
        ensure(value.isascii() and value.isdigit(), f"Missing or invalid {prefix}{key}")
        return int(value)

    times = {k: count(k + "_us") for k in EDIT_STAGES}
    ensure(sum(times.values()) == dispatch, "Edit phases disagree with dispatch time")
    if pump:
        queue = {k: count(k + "_us") for k in AFTER_PAINT}
        ensure(sum(queue.values()) == times["remaining"], "Queue phases disagree with post-paint time")
        times.update(queue)
    return {**{k: t / 1000 for k, t in times.items()}, "thread_cpu": count("thread_100ns") / 10000}


def has_edit_clock(rows):
    return any("thread_100ns" in row or any(k + "_us" in row for k in EDIT_STAGES) for row in rows)


def edit_phases(events, rows):
    # Early recordings include replacement times only. The control_us
    # header marks trials in which the row move must also be present.
    moves = any("control_us" in row for row in rows)
    control = "control_us" if moves else "set_text_us"
    cases = ("valid", "invalid", "move") if moves else ("valid", "invalid")
    wanted = {(key, r["iteration"]): int(r["microseconds"])
              for key, group in events.items() if key in cases for r in group}
    measured = defaultdict(list)
    pump = has_pump_detail(rows)
    detailed = pump or has_edit_clock(rows)
    if moves:
        ensure(detailed and events.get("move"), "Missing move timings")
    for row in rows:
        case = row["case"]
        duration = wanted.pop((case, row["iteration"]), None)
        ensure(duration is not None, "Unexpected or duplicate edit")
        ensure(control in row and not ("control_us" in row and "set_text_us" in row),
               "Inconsistent control timings")
        a, b = int(row[control]), int(row["dispatch_us"])
        # Older records rounded each Duration independently. The instrumented
        # version subtracts the control reading from the same total.
        allowed = (0,) if detailed else (0, 1)
        ensure(min(a, b) >= 0 and duration - a - b in allowed, "Edit stages do not sum to input latency")
        details = edit_clock(row, b, pump=pump) if detailed else {}
        name = "control" if case == "move" else "set_text"
        measured[case].append({name: a / 1000, "dispatch": b / 1000, **details})
    ensure(not wanted, "Missing edit stages")
    if detailed:
        ensure(any(r["thread_cpu"] for values in measured.values() for r in values), "Inactive edit clock")
    return {key: summary(values, values[0]) for key, values in measured.items()}


def shell_modules(names):
    """Validate the shell's Windows module inventory, including the reader itself."""
    ensure(isinstance(names, list) and names and all(
        isinstance(name, str) and not any(c in name for c in "/\\:\r\n\0") and
        name.lower().endswith((".dll", ".exe")) for name in names), "Missing or invalid shell modules")
    modules = {name.lower() for name in names}
    ensure("mirelle.exe" in modules, "Reader is missing from the shell inventory")
    ensure("mirelle-worker.exe" not in modules and
           not any(name.startswith(("qpdf", "libqpdf")) for name in modules),
           "Document engine loaded by the reader")


def shell(folder):
    record, gaps = shell_observations(folder)
    ensure(not gaps, f"Incomplete one-second shell observations {gaps[:12]}")
    return record


def shell_observations(folder):
    """Preserve the real measurements when rechecking a run with missing samples."""
    path = folder / "shell-modules.json"
    ensure(path.is_file(), "Missing shell module inventory")
    modules = load(path)
    ensure(modules.get("source") == "Wine/Linux process maps", "Unknown shell module source")
    shell_modules(modules.get("observed_pe_modules"))
    if "checkpoints" in modules:
        points = modules["checkpoints"]
        ensure(isinstance(points, dict) and set(points) == {"before", "warmed", "end"},
               "Missing shell module checkpoint")
        for names in points.values():
            shell_modules(names)
        ensure(sorted(set().union(*points.values())) == sorted(modules["observed_pe_modules"]),
               "Shell module inventory disagrees with observations")
    actions = table(folder / "shell-events.csv")
    samples = table(folder / "shell-samples.csv")
    ensure([int(r["step"]) for r in actions] == list(range(48)), "Expected 48 shell interactions")
    interval = int(actions[0]["interval_s"])
    ensure(4 <= interval <= 600, "Wrong shell interval")
    opened, elapsed, delays = [], [], []
    for i, r in enumerate(actions):
        start, end, done = (float(r[k]) for k in ("started_s", "picker_s", "dismissed_s"))
        ensure(int(r["interval_s"]) == interval and i*interval <= start < end < done < (i+1)*interval,
               "Invalid shell interaction or wrong time slot")
        opened.append(1000*(end-start))
        elapsed.append(1000*(done-start))
        delays.append(1000*(start-i*interval))
    times = [float(s["seconds"]) for s in samples]
    ensure(len(times) >= 49 and 0 <= times[0] < 1 and times[-1] >= 48*interval - .001,
           "Shell sampling does not cover the entire run")
    ensure(all(a < b for a, b in zip(times, times[1:])), "Nonmonotonic shell samples")
    slots = {int(t) for t in times}
    ensure(len(slots) == len(times) and max(slots) <= 48 * interval,
           "Duplicated or out-of-range shell second")
    if "scheduled_s" in samples[0]:
        ensure(all(row["scheduled_s"] == str(int(t)) for row, t in zip(samples, times, strict=True)),
               "Wrong shell observation deadline")
        ensure(round(times[-1] - times[0], 5) >= 48 * interval, "Shortened shell observation span")
    gaps = sorted(set(range(48 * interval + 1)) - slots)
    ensure(all(int(s["children"]) == 0 for s in samples), "Unexpected shell descendant")
    ensure(all(float(b[k]) >= float(a[k]) for a, b in zip(samples, samples[1:])
               for k in ("reads", "writes", "cpu_s")), "Cumulative counter decreased")
    for i in range(1, 49):
        ensure(any(i*interval - .001 <= t < i*interval + 1 for t in times), "Unobserved shell slot")
    subsets = []
    for s in samples:
        observed = float(s["seconds"])
        slot = min(47, max(0, ceil((observed - .1)/interval)-1))
        if observed - float(actions[slot]["dismissed_s"]) >= 2 and observed <= (slot+1)*interval + .1:
            subsets.append(s)
    ensure(len(subsets) >= 24, "Not enough settled samples")
    result = {"lane": "Wine/Linux", "interval_s": interval, "eight_hour_schedule": interval == 600,
              "samples": len(samples), "seconds": times[-1], "settled_samples": len(subsets),
              "picker_ms": stats(opened), "cycle_ms": stats(elapsed), "start_lag_ms": stats(delays),
              "max_gap_s": max(b-a for a, b in zip(times, times[1:])),
              "cpu_s": float(samples[-1]["cpu_s"]) - float(samples[0]["cpu_s"]),
              "max_children": max(int(s["children"]) for s in samples)}
    for key in ("handles_or_fds", "threads", "rss"):
        values = [int(row[key]) for row in subsets]
        ensure(min(values) > 0, "Missing resource value")
        result[key] = {"first_ten_median": median(values[:10]), "last_ten_median": median(values[-10:]),
                       "minimum": min(values), "maximum": max(values)}
    return result, gaps


def diagnostics(rows):
    """Check seed, paired order and the exact log boundary of every UI batch."""
    ensure(len(rows) == 3 * 101 * 2, "Incomplete paired diagnostics test")
    items = iter(rows)
    sessions = []
    fields = ("begin_us", "progress_us", "cancel_us", "restore_us")
    for session in range(1, 4):
        seed = 40 + session
        samples = {flag: defaultdict(list) for flag in (0, 1)}
        for pair in range(101):
            seed = (seed * 6364136223846793005 + 1) % 2**64
            for order in range(2):
                active = (seed >> 63) ^ order
                row = next(items)
                ensure(tuple(int(row[k]) for k in ("session", "pair", "order", "detail")) ==
                       (session, pair, order, active), "Unmatched diagnostics pair")
                ensure(int(row["events"]) == active * 42, "Missing or unexpected diagnostic events")
                values = {k: int(row[k]) for k in fields}
                ensure(min(values.values()) > 0, "Invalid UI duration")
                if pair:
                    values["total_us"] = sum(values.values())
                    for k, us in values.items():
                        samples[active][k.replace("_us", "_ms")].append(us / 1000)
        off, on = samples[0], samples[1]
        measured = {k: dict(off=stats(off[k]), on=stats(on[k]), change=paired(off[k], on[k])) for k in off}
        sessions.append(dict(session=session, measured_pairs=100, warmup_pairs=1, timings=measured))
    return dict(phase_events_per_batch=42, measured_pairs=300, sessions=sessions)


def drops(folder):
    rows = table(folder / "drops.csv")
    expected = [(s, i) for s in range(1, 4) for i in range(1, 101)]
    ensure([(int(v["session"]), int(v["iteration"])) for v in rows] == expected,
           "Need three complete consecutive sessions of 100 drops")
    mode = rows[0]["mode"]
    ensure(mode in ("native", "awaiting-storage"), "Unknown drop test")
    sessions = []
    for i in range(3):
        group = rows[i*100:i*100+100]
        cancel, counts = [], []
        for row in group:
            t = int(row["cancel_button_us"])
            ensure(t > 0 and row["mode"] == mode, "Invalid response or mixed modes")
            cancel.append(t / 1000)
            if mode == "native":
                elapsed = int(row["counts_us"])
                ensure(elapsed >= t, "Counts arrived before the initial paper")
                counts.append(elapsed / 1000)
            else:
                ensure(row["counts_us"] == "", "Storage was unavailable for page counts")
        sessions.append({"session": i+1, "cancel_button_ms": stats(cancel),
                         "counts_ms": stats(counts) if counts else None})
    return {"mode": mode, "source": "In-process COM file offer", "sessions": sessions}


def quit_times(rows):
    """Older traces only recorded activation. Never infer zero exit latency."""
    if not any("quit_us" in r for r in rows):
        return None
    ensure(all(str(r.get("quit_us")).isascii() and str(r.get("quit_us")).isdigit() for r in rows),
           "Missing or invalid exit measurement")
    delays = [int(r["quit_us"]) for r in rows]
    ensure(all(0 <= n < 10_000_000 for n in delays), "Quit deadline exceeded")
    return [n / 1000 for n in delays]


def launch_breakdown(rows, visible_key):
    """Separate client-side markers. The process can run before spawn returns."""
    labels = ("spawn_us", "activate_us", "dismiss_us")
    if not any(key in row for row in rows for key in labels):
        return None
    output = []
    for row in rows:
        bare = row.get("build") == "bare"
        for field in labels:
            v = str(row.get(field))
            optional = bare and field != "spawn_us"
            ensure(v == "" if optional else v.isascii() and v.isdigit(), "Invalid launch phase")
        spawned, visible = int(row["spawn_us"]), int(row[visible_key])
        ensure(0 < spawned <= visible, "Spawn marker out of order")
        item = dict(spawn_ms=spawned/1000, spawn_to_visible_ms=(visible-spawned)/1000)
        if not bare:
            act, pick, dismissal = map(int, (row["activate_us"], row["picker_us"], row["dismiss_us"]))
            ensure(visible <= act <= pick and dismissal > 0, "Dialog marker out of order")
            item.update(tray_probe_ms=(act-visible)/1000, action_to_picker_ms=(pick-act)/1000,
                        dismiss_ms=dismissal/1000)
        output.append(item)
    return output


def launches(folder):
    rows = table(folder / "launches.csv")
    ensure([int(r["iteration"]) for r in rows] == list(range(51)), "Missing or repeated launch")
    by_route = defaultdict(list)
    for i, row in enumerate(rows):
        route = "second-instance" if not i else ("reader" if i % 2 else "tray-event")
        ensure(row["route"] == route and row["tray_rect"] in ("0", "1"), "Wrong activation route")
        before, after = int(row["reader_us"]), int(row["picker_us"])
        ensure(0 < before <= after, "Picker appeared before the reader")
        if i:
            by_route["all"].append(after / 1000)
            by_route[route].append(after / 1000)
    shutdown = quit_times(rows)
    phases = launch_breakdown(rows, "reader_us")
    return {"warm_reader_ms": stats(int(r["reader_us"]) / 1000 for r in rows[1:]),
            "warm_phases": summary(phases[1:], phases[0]) if phases else None,
            "warm_quit_ms": stats(shutdown[1:]) if shutdown else None,
            "warm_to_picker_ms": {route: stats(times) for route, times in by_route.items()},
            "warm_tray_rectangles": sum(int(r["tray_rect"]) for r in rows[1:]),
            "warmup_second_instance_to_picker_ms": int(rows[0]["picker_us"]) / 1000}


SETTLED_COUNTERS = ("frames", "paper", "tasks", "ticks", "geometry")


def settled(folder):
    rows = table(folder / "settled.csv")
    keys = {(dpi, mode, detail) for dpi in (96, 192) for mode in ("visible", "hidden", "locked")
            for detail in (0, 1)}
    result = {}
    for row in rows:
        key = int(row["dpi"]), row["mode"], int(row["detail"])
        ensure(key in keys, "Duplicate or unknown settled condition")
        keys.remove(key)
        warm, requested, dt = (int(row[n]) for n in ("warm_s", "requested_s", "elapsed_ms"))
        ensure(1 <= requested <= 600 and requested*1000 <= dt < requested*1000+3000,
               "Incomplete or interrupted observation")
        ensure(warm == ceil(requested / 10), "Wrong warmup")
        events = {k: int(row[k]) for k in SETTLED_COUNTERS}
        ensure(all(v >= 0 for v in events.values()), "Invalid activity count")
        cpu = int(row["cpu_100ns"])
        ensure(cpu >= 0, "Invalid CPU time")
        result["-".join(map(str, key))] = {
            "warmup_s": warm, "observed_ms": dt, "full_duration": requested == 600,
            "cpu_percent_including_observer": cpu / (100*dt), "quiet": not any(events.values()), **events}
    ensure(not keys, "Missing settled states")
    return result


def motion(folder):
    samples = table(folder / "clips.csv")
    sizes = {"Look": 2, "Turn": 6, "Saved": 8}
    groups = defaultdict(dict)
    for row in samples:
        group = groups[int(row["dpi"]), row["clip"]]
        pair = int(row["play"]), int(row["frame"])
        ensure(pair not in group and row["submitted"] in ("0", "1"), "Duplicate frame or bad flag")
        elapsed = int(row["elapsed_us"])
        if row["submitted"] == "0":
            ensure(pair[1] > 0 and elapsed == 0, "Missing initial pose or contradictory timestamp")
            group[pair] = None
        else:
            ensure(elapsed >= 0, "Negative frame time")
            group[pair] = elapsed
    ensure(len(groups) == 6, "Missing a clip or scale")
    result = {}
    for dpi in (96, 192):
        for tag, n in sizes.items():
            group = groups[dpi, tag]
            ensure(sorted(group) == [(p, f) for p in range(101) for f in range(n)], "Incomplete clip log")
            gaps = []
            for p in range(101):
                stamps = [group[p, f] for f in range(n) if group[p, f] is not None]
                ensure(all(a < b for a, b in zip(stamps, stamps[1:])), "Out-of-order frames")
                gaps.extend(b - a for a, b in zip(stamps, stamps[1:]))
            ensure(gaps, "No within-clip drawing intervals")
            errors = [abs(t / 1000 - f * 100) for (p, f), t in group.items() if p and t is not None]
            result[f"{dpi}-{tag}"] = dict(plays=100, submitted=len(errors), expected=n*100,
                                         minimum_gap_us=min(gaps), below_35000_us=sum(d < 35_000 for d in gaps),
                                         absolute_error_ms=stats(errors))
    return result


def build_order(session, rounds=51):
    """Reproduce the client schedule independently, including its warm-up block."""
    ensure(session in (1, 2, 3), "Invalid session")
    state = 40 + session
    for i in range(rounds):
        builds = ["bare", "still", "release-plain", "release", "release-small"]
        for j in range(4, 0, -1):
            state = (6364136223846793005 * state + 1) % (1 << 64)
            pos = (state >> 32) % (j+1)
            builds[j], builds[pos] = builds[pos], builds[j]
        for rank, build in enumerate(builds):
            yield i, rank, build


def profile_session(rows, session, native):
    ensure(len(rows) == 255, "Expected 51 complete five-build blocks")
    by_build = defaultdict(list)
    shutdown = quit_times(rows)
    phases = launch_breakdown(rows, "window_us")
    for row, (n, rank, build) in zip(rows, build_order(session), strict=True):
        ensure((int(row["iteration"]), int(row["rank"]), row["build"]) == (n, rank, build),
               "Wrong order, duplicate launch or unexpected profile")
        visible = int(row["window_us"])
        modules = int(row["modules"])
        ensure(visible > 0 and 0 < modules <= 512 and row["tray"] in ("0", "1") and
               row["wic"] in ("0", "1"), "Invalid visibility or module data")
        record = dict(window_ms=visible/1000, modules=modules, tray=int(row["tray"]), wic=int(row["wic"]))
        if shutdown:
            record["quit_ms"] = shutdown[5 * n + rank]
        if phases:
            record.update(phases[5 * n + rank])
        if build == "bare":
            ensure(row["picker_us"] == "" and row["route"] == "none" and row["tray"] == "0",
                   "Unexpected picker on an empty window")
        else:
            picker = int(row["picker_us"])
            expected = "reader" if n % 2 else "tray-event"
            ensure(picker > visible and row["route"] == expected and (not native or row["tray"] == "1"),
                   "Missing picker, tray or expected input route")
            record.update(picker_ms=picker/1000, after_visible_ms=(picker-visible)/1000)
        if n:
            by_build[build].append(record)
    result = {}
    for build, group in by_build.items():
        keys = ["window_ms", "modules"]
        if build != "bare":
            keys.extend(("picker_ms", "after_visible_ms"))
        item = summary(group, keys)
        if phases:
            item["warm_phases"] = summary(group, ("spawn_ms", "spawn_to_visible_ms") if build == "bare"
                                          else ("spawn_ms", "spawn_to_visible_ms", "tray_probe_ms",
                                                "action_to_picker_ms", "dismiss_ms"))
        if shutdown:
            item["quit_ms"] = stats(row["quit_ms"] for row in group)
        item.update(tray_rectangles=sum(t["tray"] for t in group), system_wic_count=sum(t["wic"] for t in group))
        baseline = {"still": "bare", "release-plain": "still", "release": "release-plain",
                    "release-small": "release-plain"}.get(build)
        if baseline:
            item["baseline"] = baseline
            for key in keys:
                if key in by_build[baseline][0]:
                    item[key+"_vs_baseline"] = paired([r[key] for r in by_build[baseline]], [r[key] for r in group])
        result[build] = item
    return result


def profiles(root):
    inventory = load(root / "profile-set.json")
    lane = inventory["lane"]
    ensure(lane in ("Wine", "Windows"), "Invalid comparison environment")
    sessions = [profile_session(table(root / f"profiles-{i}.csv"), i, lane == "Windows") for i in (1, 2, 3)]
    result = dict(lane=lane, builds=inventory["builds"], sessions=sessions)
    if inventory.get("linux_context"):
        from linux_context import inspect
        ensure(lane == "Wine", "Unexpected scheduling counters")
        result["linux_context"] = [inspect(root / f"context-{n}.json") for n in (1, 2, 3)]
    return result


def rendering_costs(sample, other, order, full_first):
    result = {}
    for side, group in sample.items():
        ensure(len({r[order] for r in group}) == 2, "Order was never varied")
        result[str(side)] = {
            **summary(group, ["full_ns", other]),
            "paired": paired([r["full_ns"] for r in group], [r[other] for r in group]),
            "full_first": sum(r[order] == full_first for r in group),
        }
    return result


def renderer(rows):
    sides = [192, 240, 288, 336, 384]
    ensure(len(rows) == len(sides) * 31 * 19, "Missing renderer trials")
    expected = ((s, i, n) for s in sides for i in range(31) for n in range(19))
    sample = defaultdict(list)
    for r, key in zip(rows, expected, strict=True):
        ensure((int(r["side"]), int(r["iteration"]), int(r["frame"])) == key,
               "Incorrect order or repeated drawing")
        ensure(r["first"] in {"0", "1"} and int(r["full_ns"]) > 0 and int(r["strips_ns"]) > 0,
               "Invalid paired timing")
        if key[1]:
            sample[key[0]].append(r)
    return rendering_costs(sample, "strips_ns", "first", "0")


def retained_renderer(rows):
    """The same gesture sequence, first pass excluded, with both draw orders."""
    sides = (192, 240, 288, 336, 384, 480)
    frames = (0, 1, 2, 0, *range(3, 17), 0)
    pairs = list(zip(frames, frames[1:]))
    ensure(len(rows) == len(sides) * 31 * len(pairs), "Missing region trials")
    expected = ((s, i, a, b) for s in sides for i in range(31) for a, b in pairs)
    sample = defaultdict(list)
    counts = {}
    for r, key in zip(rows, expected, strict=True):
        ensure(tuple(int(r[k]) for k in ("side", "iteration", "from", "to")) == key,
               "Unexpected drawing pair or order")
        side, iteration, start, end = key
        pixels = int(r["pixels"])
        ensure(0 < pixels <= side * side and pixels == counts.setdefault((side, start, end), pixels),
               "Inconsistent region size")
        ensure(r["full_first"] in {"true", "false"} and int(r["full_ns"]) > 0 and int(r["region_ns"]) > 0,
               "Invalid full or region timing")
        if iteration:
            sample[side].append(r)
    result = rendering_costs(sample, "region_ns", "full_first", "true")
    for side, group in sample.items():
        result[str(side)]["pixels"] = stats(r["pixels"] for r in group)
    return result


def planner(path):
    rows = table(path)
    cases = sorted({r["case"] for r in rows})
    ensure(len(cases) == 2 and len(rows) == 4000, "Missing planner trials")
    results = {}
    for case in cases:
        groups = {}
        for impl in ["planner", "per_page"]:
            group = [r for r in rows if r["case"] == case and r["implementation"] == impl]
            ensure([int(r["iteration"]) for r in group] == list(range(1, 1001)), "Incomplete planner run")
            groups[impl] = group
        data = {k: summary(v, ["elapsed_ns", "requested_bytes", "allocations", "spans", "pages"])
                for k, v in groups.items()}
        data["elapsed_ns_change"] = paired([r["elapsed_ns"] for r in groups["per_page"]],
                                           [r["elapsed_ns"] for r in groups["planner"]])
        results[case] = data
    return results


def cancellations(path):
    data = path.read_bytes()
    encoding = "utf-16" if data[:2] in (b"\xff\xfe", b"\xfe\xff") else "utf-8"
    text = data.decode(encoding)
    groups = defaultdict(list)
    for line in text.split("stage,offset,ack_us,complete_us", 1)[-1].splitlines():
        row = line.strip().split(",")
        if len(row) == 4 and all(v.isdigit() for v in row[1:]):
            groups[row[0]].append(row[1:])
    ensure(len(groups) == 4, "Missing cancellation phase")
    for rows in groups.values():
        ensure([int(r[0]) for r in rows] == list(range(10)), "Missing cancellation offset")
    durations = lambda rows: {"synchronous_ack_us": stats(r[1] for r in rows), "cleanup_us": stats(r[2] for r in rows)}
    return {"all": durations([row for rows in groups.values() for row in rows]),
            "phases": {k: durations(v) for k, v in groups.items()}}


def paste(rows):
    ensure(len(rows) == 101, "Need one warm-up and 100 measured paste trials")
    samples = []
    pump = has_pump_detail(rows)
    detailed = pump or has_edit_clock(rows) or any(
        any(k.startswith("undo_") and k != "undo_us" for k in row) for row in rows)
    for n, row in enumerate(rows):
        ensure((int(row["iteration"]), int(row["spans"])) == (n, 1000), "Unexpected paste order or length")
        paste_us, settled, undo = (int(row[k + "_us"]) for k in ("paste", "settled", "undo"))
        ensure(0 < paste_us <= settled and undo > 0, "Invalid paste timings")
        event = dict(control_ms=paste_us/1000, dispatch_ms=(settled-paste_us)/1000,
                     total_ms=settled/1000, undo_ms=undo/1000)
        if detailed:
            value = str(row.get("undo_control_us"))
            ensure(value.isascii() and value.isdigit() and 0 < int(value) <= undo, "Wrong undo control time")
            control = int(value)
            event.update(undo_control_ms=control/1000, undo_dispatch_ms=(undo-control)/1000)
            for prefix, duration in (("", settled-paste_us), ("undo_", undo-control)):
                phases = edit_clock(row, duration, prefix, pump=pump)
                event.update({prefix + k + "_ms": v for k, v in phases.items()})
        if n:
            samples.append(event)
    if detailed:
        for name in ("thread_cpu_ms", "undo_thread_cpu_ms"):
            ensure(any(r[name] for r in samples), "Inactive clipboard clock")
    return summary(samples, samples[0])


def keyboard(rows):
    panels = {}
    length = [1, 10, 100, 500, 1000]
    ensure(len(rows) == len(length) * 200, "Expected 100 measured pairs per edit size")
    cpu = any("thread_100ns" in row for row in rows)
    keys = ["control_ms", "dispatch_ms", "total_ms"]
    if cpu:
        keys.append("thread_cpu_ms")
    pump = has_pump_detail(rows)
    phases = EDIT_STAGES + AFTER_PAINT if pump else EDIT_STAGES
    detailed = any(k + "_us" in row for row in rows for k in phases)
    if detailed:
        ensure(cpu, "Missing thread time for detailed key measurements")
        keys.extend(k + "_ms" for k in phases)
    stalls = []
    for i, row in enumerate(rows):
        size = length[i // 200]
        operation = ["comma", "backspace"][i % 2]
        characters = len(",".join(map(str, range(1, size + 1)))) + (i % 2 == 0)
        ensure((int(row["spans"]), row["key"], int(row["iteration"]), int(row["characters"]))
               == (size, operation, i % 200 // 2 + 1, characters), "Unexpected key or range length")
        control, dispatch, total = (int(row[k + "_us"]) for k in ["control", "dispatch", "total"])
        ensure(min(control, dispatch) >= 0 and control + dispatch == total, "Wrong key phase totals")
        cases = panels.setdefault(str(size), {}).setdefault(operation, [])
        event = dict(control_ms=control/1000, dispatch_ms=dispatch/1000, total_ms=total/1000)
        if detailed:
            event.update({k + "_ms": v for k, v in edit_clock(row, dispatch, pump=pump).items()})
        elif cpu:
            ticks = str(row.get("thread_100ns"))
            ensure(ticks.isascii() and ticks.isdigit(), "Missing or invalid keyboard thread time")
            event["thread_cpu_ms"] = int(ticks)/10000
        if total > 100_000:
            stalls.append(dict(spans=size, key=operation, iteration=int(row["iteration"]), **event))
        cases.append(event)
    result = {size: {op: summary(samples, keys) for op, samples in panel.items()}
              for size, panel in panels.items()}
    for case in stalls:
        result[str(case["spans"])][case["key"]].setdefault("stalls", []).append(case)
    if cpu:
        ensure(any(s["thread_cpu_ms"]["max"] > 0 for panel in result.values() for s in panel.values()),
               "UI thread clock did not advance")
    return result


def installed(path):
    end = json.loads((path / "end.json").read_text(encoding="utf-8-sig"))
    rows = table(path / "resident.csv")
    ensure(end.get("complete") is True and end["slots"] == len(rows) == 48,
           "Incomplete installed shell schedule")
    step = end["interval_s"]
    ensure(isinstance(step, int) and 30 <= step <= 600, "Invalid resident interval")
    interval = 1000 * step
    ensure(48 * interval <= end["elapsed_ms"] < 48 * interval + 2000, "Missing final hold")
    cpu = -1
    for index, row in enumerate(rows):
        operation, count = [("merge", 1), ("images", 2), ("split", 3), ("cancel", 0)][index % 4]
        ensure((int(row["slot"]), row["operation"], int(row["files"]), int(row["interval_s"]))
               == (index, operation, count, step), "Unexpected job, inventory or slot")
        start, finish, observed = (int(row[k]) for k in ("start_ms", "finish_ms", "sampled_ms"))
        due = interval * index
        ensure(due <= start <= due + 2000 and start < finish < due + interval - 3000,
               "Late or invalid job")
        ensure(due + interval - 2000 <= observed < due + interval, "Missing settled observation")
        ensure(int(row["cpu_ticks"]) >= cpu and min(int(row[k]) for k in
               ("handles", "threads", "working_set", "private_bytes")) > 0, "Invalid process readings")
        cpu = int(row["cpu_ticks"])
        ensure(row["qpdf_loaded"] == "0" and row["system_wic_loaded"] in {"0", "1"},
               "Unexpected engine or invalid module inventory")
    return dict(eight_hour_schedule=step == 600, elapsed_ms=end["elapsed_ms"], slots=len(rows),
                expected_outputs=72, cancelled_comparisons=12,
                system_wic_observed=any(r["system_wic_loaded"] == "1" for r in rows),
                settled=summary(rows, ["handles", "threads", "working_set", "private_bytes"]),
                delta={k: int(rows[-1][k]) - int(rows[0][k]) for k in
                       ("handles", "threads", "working_set", "private_bytes")})


def idle(path):
    from counters import idle_record, idle_gate
    declared = load(path / "idle.json")
    record = idle_record(table(path / "idle.csv"), **{
        key: declared[key] for key in ("lane", "os_build", "mode", "scale", "warm_s")})
    ensure(record == declared, "Idle summary does not match the raw evidence")
    ensure(record["max_children"] == 0, "Unexpected worker during settled observation")
    return {**record, "b02_session_meets_budget": idle_gate(record)}


def report(path):
    if path.is_file():
        if path.suffix == ".csv":
            with path.open(encoding="utf-8-sig", newline="") as stream:
                names = next(csv.reader(stream), [])
                if names == ["side", "iteration", "frame", "first", "full_ns", "strips_ns"]:
                    return renderer(table(path))
                if names == ["side", "iteration", "from", "to", "pixels", "full_first", "full_ns", "region_ns"]:
                    return retained_renderer(table(path))
        return planner(path) if path.suffix == ".csv" else cancellations(path)
    if (path / "shell-events.csv").is_file():
        return shell(path)
    if (path / "profile-set.json").is_file():
        return profiles(path)
    if (path / "resident.csv").is_file():
        return installed(path)
    if (path / "keys.csv").is_file():
        return keyboard(table(path / "keys.csv"))
    if (path / "paste.csv").is_file():
        return paste(table(path / "paste.csv"))
    if (path / "idle.csv").is_file():
        return idle(path)
    if (path / "counter-trace" / "idle.csv").is_file():
        return idle(path / "counter-trace")
    if (path / "logging.csv").is_file():
        return diagnostics(table(path / "logging.csv"))
    if (path / "drops.csv").is_file():
        return drops(path)
    if (path / "launches.csv").is_file():
        return launches(path)
    if (path / "settled.csv").is_file():
        return settled(path)
    if (path / "clips.csv").is_file():
        return motion(path)
    if (path / "events.csv").is_file():
        return ui(path)
    config = load(path / "build.json")
    if (path / "timings.csv").is_file():
        return codecs(path, config)
    return jobs(path, config)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("inputs", nargs="+", type=Path)
    p.add_argument("--out", type=Path, help="New JSON summary. Defaults to stdout.")
    args = p.parse_args()
    ensure(len(set(item.name for item in args.inputs)) == len(args.inputs), "Use distinct input names per report")
    output = json.dumps({item.name: report(item) for item in args.inputs}, indent=2, allow_nan=False) + "\n"
    if args.out:
        with args.out.open("x", encoding="utf-8") as out:
            out.write(output)
    else:
        print(output, end="")

