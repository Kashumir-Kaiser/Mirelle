"""Trace every original B06 unknown to its unmodified row and the same play in a retest.

The initial run saved times and IDs, never screen images. A later observation
cannot supply missing pixel values or change that run's verdict.
"""
import argparse
from bisect import bisect_left
import csv
from hashlib import sha256
import io
from pathlib import Path

import presentation
import x11_motion
import replay
from summarize import ensure, load, table

# Saved plays at 192 DPI from display4/samples.csv, including warm-up 0.
# A fresh build can check the exact regression without the large archive.
ORIGINAL_SHA256 = "7e6a76dbe05ed1f40bd799da27e83631c87b6b024e43ed09257430ae5a72e746"
AFFECTED = (0, 3, 4, 5, 7, 9, 14, 15, 16, 18, 19, 20, 23, 26, 27, 30, 34, 36, 37,
            38, 39, 43, 46, 49, 54, 57, 59, 64, 65, 69, 79, 87, 88, 89, 93, 94, 100)


def windows(root):
    records = {}
    for row in table(root / "submissions.csv"):
        if row["dpi"] != "192" or row["clip"] != "Saved" or int(row["play"]) < 0:
            continue
        play, drawing, start, submitted, end = (int(row[k]) for k in
                                               ("play", "drawing", "request_us", "submit_us", "stop_us"))
        if drawing == 12:
            ensure(play not in records and start <= submitted < end, "Repeated or mistimed cover change")
            records[play] = start, submitted, end
    return records


def saved_pair(captures, start, stop):
    """Count every read in the matched play, with no interpolation across the drawing change."""
    times, rows = captures
    left, right = bisect_left(times, start), bisect_left(times, stop)
    region = rows[left:right]
    ensure(all(tag != -1 for _, _, tag in region), "Retest has an unidentified read here")
    previous = [i for i, (_, _, tag) in enumerate(region) if tag == 11]
    following = [i for i, (_, _, tag) in enumerate(region) if tag == 12]
    ensure(previous and following and previous[-1] + 1 == following[0], "Retest missed this drawing pair")
    last11, first12 = region[previous[-1]][1], region[following[0]][1]
    ensure(start <= last11 < first12 < stop, "Invalid retest interval")
    return last11, first12


def pair_state(submitted, readings):
    """Report skipped and unobserved changes separately. Never count either as a full match."""
    ensure(set(readings) == {"gdi", "x11"}, "Both observers are required")
    return _classify(submitted, readings)


def _classify(submitted, readings):
    if any(-1 in ids for ids in readings.values()):
        return "unknown"
    absent = [n for n in (11, 12) if n not in submitted]
    if absent:
        return "skipped-" + "-".join(map(str, absent))
    ensure([tag for tag in submitted if tag in (11, 12)] == [11, 12], "Reordered or repeated submission")

    def adjacent(ids):
        # As in saved_pair, the last 11 must immediately precede the first 12.
        # An earlier correct pair cannot rescue a later replay of drawing 11.
        return 11 in ids and 12 in ids and len(ids) - ids[::-1].index(11) == ids.index(12)

    missed = [key for key in ("gdi", "x11") if key in readings and not adjacent(readings[key])]
    return "missed-" + "-".join(missed) if missed else "observed"


def additional_pairs(path, reads):
    """Check the original play numbers in an additional sweep, even when a timing gate failed."""
    root = path.parent
    trial = x11_motion.audit(root, 100)
    ensure(trial["full_run"] and not trial.get("negative_control") and
           x11_motion.matches_record(trial, load(path)), "Sweep and raw recording disagree")
    order = [row["play"] for row in reads]
    ensure(len(order) == len(AFFECTED) and set(order) == set(AFFECTED), "Wrong affected plays")
    return [trial["saved_pairs"][str(n)] for n in order]


def recorded_pairs(root, trial, order):
    """Check adjacency on both readers after the full recording has been audited."""
    plays = set(order)
    ensure(trial["full_run"] and len(order) == 37 and plays == set(AFFECTED),
           "Need all 37 affected plays")
    x11, _ = x11_motion.samples(root / "192", trial["x11"]["192"]["opaque_probes"], 100)
    ensure(x11, "Missing X11 samples")
    return _screen_pairs(root, order, x11)


def recorded_gdi_pairs(root):
    """Apply the same exact transition rule on a native single-reader recording."""
    return _screen_pairs(root, AFFECTED, None)


def _screen_pairs(root, order, x11):
    plays = set(order)
    clips = {}
    for row in table(root / "submissions.csv"):
        play = int(row["play"])
        if row["dpi"] == "192" and row["clip"] == "Saved" and play in plays:
            bounds = int(row["request_us"]), int(row["stop_us"])
            window, tags = clips.setdefault(play, (bounds, []))
            ensure(bounds == window, "Different windows for one play")
            tags.append(int(row["drawing"]))
    ensure(set(clips) == plays, "Additional sweep lost a play")
    gdi = [(int(r["begin_us"]), int(r["end_us"]), int(r["drawing"]))
           for r in table(root / "samples.csv") if r["dpi"] == "192"]
    samples = {"gdi": ([t for _, t, _ in gdi], gdi)}
    if x11 is not None:
        samples["x11"] = ([t for _, t, _ in x11], x11)
    result = []
    for play in order:
        (start, stop), tags = clips[play]
        ids = {k: [tag for _, _, tag in seq[bisect_left(times, start):bisect_left(times, stop)]]
               for k, (times, seq) in samples.items()}
        result.append(pair_state(tags, ids) if x11 is not None else _classify(tags, ids))
    return result


def enforce_pairs(states):
    """Keep the identifiers of failures visible even when aggregate coverage passes."""
    misses = [f"play {n} {state}" for n, state in zip(AFFECTED, states, strict=True) if state != "observed"]
    ensure(not misses, "B06 Saved failed at 200%. " + ", ".join(misses))
    print("All 37 affected Saved transitions observed at 200%, including warm-up.")


def original_rows(raw, spans):
    for i, sample in enumerate(raw):
        if sample["drawing"] != "-1":
            continue
        ensure(0 < i < len(raw)-1, "Unbounded sample")
        before, after = raw[i-1], raw[i+1]
        ensure((before["drawing"], after["drawing"]) == ("11", "12") and
               all(r["dpi"] == "192" for r in (before, sample, after)), "Unexpected transition")
        begin, end = int(sample["begin_us"]), int(sample["end_us"])
        matching = [(n, a, s, b) for n, (a, s, b) in spans.items() if a <= begin <= end < b]
        ensure(len(matching) == 1, "Sample outside its Saved play")
        play, start, submit, stop = matching[0]
        preceding, following = int(before["end_us"]), int(after["end_us"])
        ensure(start <= preceding <= begin < end <= int(after["begin_us"]) < following < stop,
               "Neighbors are not in the same window")
        yield dict(csv_row=i+2, play=play, request_us=start, previous_id=11, previous_end_us=preceding,
                   begin_us=begin, end_us=end, drawing=-1, next_id=12, next_end_us=following,
                   frame12_submit_us=submit, completion_in_play_us=end-start)


def compare_transfers(control, fixed):
    """Use the same executable, two drawings, observers and shared display in every trial."""
    samples = [control, *fixed]
    ensure(len(fixed) >= 3, "Need a control and at least three independent repeats")
    common = control["configuration"]
    ensure(common["transport"] == "shared" and common["full_redraw"] is False and
           common.get("x11_reply") is False, "Missing shared-memory control")
    result = []
    for i, trial in enumerate(samples):
        enabled = i > 0
        ensure(trial["configuration"] == dict(common, x11_reply=enabled) and
               trial["runner_sha256"] == control["runner_sha256"] and
               trial["pair_sha256"] == control["pair_sha256"], "Different builds, images or display settings")
        ensure(trial["passed"] is enabled, "Control did not reproduce the fault or a corrected trial failed")
        row = dict(reply=enabled)
        for reader in ("gdi", "x11"):
            groups = [trial["scenarios"][name][reader] for name in replay.SCENARIOS]
            stats = {k: sum(d[k] for d in groups) for k in ("reads", "unknown", "black")}
            ensure(all(d["expected_drawings_seen"] for d in groups) and
                   (stats["unknown"] == 0 if enabled else stats["black"] > 0),
                   "Both readers must detect black in the control and recognize every corrected read")
            row[reader] = stats
        result.append(row)
    return result


def compare_redraws(control, fixed):
    """Reproduce a mixed image with full redraws and change only the submitted area."""
    ensure(len(fixed) >= 3, "Need a copied-display control and at least three independent repeats")
    common = control["configuration"]
    ensure(common["transport"] == "copied" and common["full_redraw"] is True and
           common.get("x11_reply") is True, "Missing copied-display control with the reply enabled")
    result = []
    for i, trial in enumerate([control, *fixed]):
        full = i == 0
        ensure(trial["configuration"] == dict(common, full_redraw=full) and
               trial["runner_sha256"] == control["runner_sha256"] and
               trial["pair_sha256"] == control["pair_sha256"], "Different builds, drawings or readers")
        ensure(trial["passed"] is (not full), "Full redraws did not reproduce the fault or a corrected trial failed")
        row = dict(full_redraw=full)
        for reader in ("gdi", "x11"):
            groups = [trial["scenarios"][name][reader] for name in replay.SCENARIOS]
            stats = {k: sum(d[k] for d in groups) for k in ("reads", "unknown", "mixed")}
            ensure(all(d["expected_drawings_seen"] for d in groups), "Missing expected drawing")
            ensure(full or stats["unknown"] == 0, "Unidentified read with bounded redraw")
            row[reader] = stats
        if full:
            ensure(row["x11"]["mixed"] > 0, "No mixed drawing in the independent X11 recording")
        result.append(row)
    return result


def transfers(folders, timed=None, retest=None, *, redraw=False):
    runs = [replay.audit(root, native=False) for root in folders]
    ensure(runs, "Missing control")
    comparison = compare_redraws if redraw else compare_transfers
    rows = comparison(runs[0], runs[1:])
    for reader in ("gdi", "x11"):
        hashes = [sha256((root / "burst" / (reader + ".csv")).read_bytes()).hexdigest() for root in folders]
        ensure(len(set(hashes)) == len(folders), "Duplicated stress observations")
        for row, digest in zip(rows, hashes):
            row[reader]["burst_sha256"] = digest
    if timed is not None:
        ref = (retest / "192" / "reference.bgra").read_bytes()
        stride = 384 * 384 * 4
        ensure(timed["runner_sha256"] == runs[0]["runner_sha256"] and
               timed["configuration"].get("x11_reply") is True and
               sha256(ref[11*stride:13*stride]).hexdigest() == runs[0]["pair_sha256"],
               "Ordinary playback and stress test use different code or images")
    return dict(runs=rows, runner_sha256=runs[0]["runner_sha256"], pair_sha256=runs[0]["pair_sha256"],
                updates=sum(replay.SCENARIOS.values()))


def trace(first, retest, stress=None, *, redraw=None):
    initial = presentation.audit(first, 100)
    ensure([initial[d]["unknown_including_warmup"] for d in ("96", "192")] == [0, 37],
           "Expected the original 37 B06 failures at 200%")
    ensure(initial["192"]["combined"]["unrecognized_samples"] == 36, "Measured/warm-up split changed")
    trial = x11_motion.audit(retest, 100)
    ensure(trial["passed"] and trial["full_run"], "Cannot describe an unqualified retest as clean")
    records = list(original_rows(table(first / "samples.csv"), windows(first)))
    plays = {r["play"] for r in records}
    ensure(len(records) == 37 and plays == set(AFFECTED), "Missing or repeated affected play")
    ensure(sha256((first / "samples.csv").read_bytes()).hexdigest() == ORIGINAL_SHA256,
           "Different original recording")
    gdi = [(int(r["begin_us"]), int(r["end_us"]), int(r["drawing"]))
           for r in table(retest / "samples.csv") if int(r["dpi"]) == 192]
    x11, _ = x11_motion.samples(retest / "192", trial["x11"]["192"]["opaque_probes"], 100)
    captures = {k: ([end for _, end, _ in rows], rows) for k, rows in [("gdi", gdi), ("x11", x11)]}
    clips = windows(retest)
    for r in records:
        ensure(r["play"] in clips, "Retest missing corresponding play")
        start, submit, stop = clips[r["play"]]
        r.update(retest_request_us=start, retest_frame12_submit_us=submit)
        for key, source in captures.items():
            prior, following = saved_pair(source, start, stop)
            r[key+"_last11_us"] = prior
            r[key+"_first12_us"] = following
    report = dict(reads=records, initial_sha256=sha256((first/"samples.csv").read_bytes()).hexdigest(),
                  retest_sha256=sha256((retest/"samples.csv").read_bytes()).hexdigest(),
                  x11_sha256=sha256((retest/"192/x11.csv").read_bytes()).hexdigest(),
                  transport=trial["configuration"]["transport"],
                  observed={k: trial[k]["192"]["combined"]["observed"] for k in captures})
    if stress:
        report["stress"] = transfers(stress, trial, retest)
    if redraw:
        ensure(report["transport"] == "copied", "Redraw comparisons require a copied display")
        report["redraw"] = transfers(redraw, trial, retest, redraw=True)
    return report


def join_retests(shared, copied):
    """Keep one original row and the six independent timestamps from each retest."""
    ensure(shared["transport"] == "shared" and copied["transport"] == "copied",
           "Expected shared and copied displays")
    ensure(shared["initial_sha256"] == copied["initial_sha256"] and
           shared["retest_sha256"] != copied["retest_sha256"] and shared["x11_sha256"] != copied["x11_sha256"],
           "Different original or duplicated retest")
    keys = ("retest_request_us", "retest_frame12_submit_us", "gdi_last11_us", "gdi_first12_us",
            "x11_last11_us", "x11_first12_us")
    rows = []
    for original, other in zip(shared["reads"], copied["reads"], strict=True):
        ensure({k: v for k, v in original.items() if k not in keys} ==
               {k: v for k, v in other.items() if k not in keys}, "Different original transition")
        rows.append({**original, **{"copy_" + key: other[key] for key in keys}})
    return {**shared, "reads": rows, "copied": {k: v for k, v in copied.items() if k != "reads"}}


def both_displays(first, shared, copied, stress=None, redraw=None):
    primary = trace(first, shared, stress)
    second = trace(first, copied, redraw=redraw)
    for name in ("runner.sha256", "96/reference.bgra", "192/reference.bgra"):
        ensure((shared / name).read_bytes() == (copied / name).read_bytes(),
               "Retests used different code or drawings")
    return join_retests(primary, second)


def export(data):
    output = io.StringIO(newline="")
    writer = csv.DictWriter(output, fieldnames=list(data["reads"][0]))
    writer.writeheader()
    writer.writerows(data["reads"])
    return output.getvalue().encode("utf-8-sig")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("original", "retest", "out"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--stress", type=Path, nargs="+", help="No-reply control followed by all fixed repeats")
    parser.add_argument("--copied-retest", type=Path, help="Also match an independent copied-display run")
    parser.add_argument("--redraw", type=Path, nargs="+", help="Copied full redraw followed by three or more bounded repeats")
    args = parser.parse_args()
    if args.redraw and not args.copied_retest:
        parser.error("--redraw requires --copied-retest")
    result = (both_displays(args.original, args.retest, args.copied_retest, args.stress, args.redraw)
              if args.copied_retest else trace(args.original, args.retest, args.stress))
    args.out.mkdir(parents=True)
    replay.evidence(args.out / "incident.json", result)
    (args.out / "incident.csv").write_bytes(export(result))
    print(len(result["reads"]), "original readings with neighboring IDs and two independent retest clocks")

