"""B06 external screen observations. Run only on a disposable test desktop.

Use --wine to create a private X display. On Windows the dedicated test runner
opts in explicitly. A sample spans a GDI screen read and frame classification.
We report the end timestamp as a conservative upper bound on visibility.
"""
import argparse
from bisect import bisect_left
from collections import defaultdict
import json
import os
from pathlib import Path
import sys

from summarize import ensure, stats, table
import timed_points

FRAMES = {"Look": [1, 2], "Turn": [3, 4, 5, 6, 7, 8], "Saved": [10, 11, 12, 13, 14, 15, 16, 0]}
SCALES = (96, 192)
ALL_SCALES = (96, 120, 144, 168, 192)
DRAWINGS = set(range(19)) - {17}
SLOT_US = 100_000
# Player reads integer milliseconds. Its time origin need not have the
# same sub-millisecond phase as the timestamp recorder.
CLOCK_QUANTUM_US = 1_000
POST_ROLL = "after-stop-v1"
SUBMISSION_RULE = "all-submitted-v1"


def sessions(plays):
    return ([(name, -1) for name in FRAMES] + [("Turn", -2)] +
            [(name, play) for play in range(plays + 1) for name in FRAMES])


def changes(ids, baseline):
    previous = baseline
    changed = []
    for t, drawing in ids:
        if drawing != -1 and drawing != previous:
            changed.append((t, drawing))
            previous = drawing
    return changed


def validate_play(clip, play, updates, samples, observed_times):
    """Align one transition by the preceding hold. Never interpolate a missed drawing."""
    start, _, stop, _ = updates[0]
    ensure(0 <= start < stop and all(r == start and s == stop and r <= t < s
                                     for r, t, s, _ in updates), "Inconsistent clip boundary")
    ensure(all(a[1] < b[1] for a, b in zip(updates, updates[1:])), "Out-of-order submission")
    expected = FRAMES[clip]
    base = 18 if play == -1 else 0
    if play == -1:
        ensure(stop - start >= len(expected) * 100_000, "Brief reduced-motion hold")
        expected = expected[-1:]
    elif play == -2:
        ensure(clip == "Turn" and len(updates) >= 2 and
               345_000 <= updates[1][1] - start < 400_000, "Out-of-bounds stall injection")
        expected = [3, 6, 7, 8]
    else:
        ensure(stop - start >= (len(expected) - 1) * 100_000 - 1_000, "Shortened play")
    submitted = [row[3] for row in updates]
    ensure(all(id_ in expected for id_ in submitted), "Unexpected drawing submitted")
    ensure(submitted[0] == expected[0] and submitted[-1] == expected[-1] and
           submitted == [n for n in expected if n in submitted], "Repeated, missing endpoint or unordered submission")
    if play >= 0:
        # A good aggregate rate could hide a transition made one frame
        # too early. A skipped drawing must already have expired.
        ensure(all(t - start + CLOCK_QUANTUM_US >= expected.index(n) * SLOT_US for _, t, _, n in updates),
               "Drawing submitted before its time slot")
    left, right = bisect_left(observed_times, start), bisect_left(observed_times, stop)
    ensure(left and right < len(samples) and right > left + 1, "Observer does not cover clip")
    ensure(samples[left - 1][2] == base and start - samples[left - 1][1] <= 25_000,
           "No preceding hold before request")
    observed = samples[left:right]
    frames = changes(((end, id_) for _, end, id_ in observed), base)
    seen = [id_ for _, id_ in frames]
    ensure(seen and seen == [n for n in submitted if n in seen], "Unexpected, replayed or unordered screen changes")
    if play < 0:
        ensure(seen == submitted == expected, "Reduced motion or stalled clock mismatch")
    deadlines = {id_: start + index * 100_000 for index, id_ in enumerate(expected)}
    if play == -2:
        deadlines = dict(zip(expected, (start, start + 350_000, start + 400_000, start + 500_000)))
    return {
        "expected": len(expected), "submitted": len(submitted), "seen": len(frames),
        "missed": [n for n in submitted if n not in seen],
        "unknown": sum(drawing == -1 for _, _, drawing in observed),
        "submission_us": [abs(t - deadlines[n]) for _, t, _, n in updates],
        "display_us": [abs(t - deadlines[n]) for t, n in frames],
        "first_us": frames[0][0] - start,
    }


def rollup(results, eligible):
    count = sum(r["expected"] for r in results)
    known = sum(r["seen"] for r in results)
    misses = sum(r["unknown"] for r in results)
    distribution = stats(t for r in results for t in r["display_us"])
    verdict = known >= count * .99 and distribution.get("p95", float("inf")) <= 35_000
    return {
        "plays": len(results), "required": count,
        "submitted": sum(r["submitted"] for r in results), "observed": known,
        "fraction": known / count, "unrecognized_samples": misses,
        "submit_abs_us": stats(t for r in results for t in r["submission_us"]),
        "display_abs_us": distribution, "first_frame_us": stats(r["first_us"] for r in results),
        "within_display_limits": False if misses else verdict if eligible else None,
    }


def post_roll(submissions, captures, plays):
    """The final drawing must remain visible for a new read after stop.

    This reading is never credited towards a clip's visibility or latency.
    """
    stop, expected = submissions["Saved", plays][-1][2:]
    begin, end, drawing = captures[-1]
    ensure(stop <= begin < end and expected == drawing == FRAMES["Saved"][-1],
           "Missing or incorrect final read after stop")
    return dict(begin_after_stop_us=begin - stop, duration_us=end - begin, drawing=drawing)


def inspect_scale(submissions, captures, plays, *, track_submissions=False):
    ensure(len(captures) >= 10 and all(0 <= a <= b and n in DRAWINGS | {-1} for a, b, n in captures),
           "Invalid screen sample")
    ensure(all(a[1] <= b[0] and a[1] < b[1] for a, b in zip(captures, captures[1:])),
           "Overlapping screen readings")
    times = [end for _, end, _ in captures]
    gaps = stats(b - a for a, b in zip(times, times[1:]))
    hz = (len(times) - 1) * 1_000_000 / (times[-1] - times[0])
    eligible = plays == 100 and hz >= 60 and gaps.get("p95", float("inf")) <= 16_667
    ensure(list(submissions) == sessions(plays), "Missing, duplicated or out-of-order clip")
    prior = -1
    details = defaultdict(list)
    missed = []
    for (name, play), updates in submissions.items():
        ensure(updates[0][0] > prior, "Overlapping clips")
        prior = updates[0][2]
        result = validate_play(name, play, updates, captures, times)
        if track_submissions and result["missed"]:
            # A scan ending after stop cannot rescue a missed change. Keep
            # the first later observation so a failure can be diagnosed.
            a, b, drawing = captures[bisect_left(times, prior)]
            missed.append(dict(clip=name, play=play, drawings=result["missed"],
                               next_begin_us=a - prior, next_end_us=b - prior, next_drawing=drawing))
        if play > 0:
            details[name].append(result)
    report = {
        "screen_reads": len(captures), "sample_hz": hz, "interval_us": gaps,
        "unknown_including_warmup": sum(n == -1 for a, b, n in captures),
        "read_us": stats(b - a for a, b, _ in captures),
        "intervals_over_60hz_frame": sum(b - a > 16_667 for a, b in zip(times, times[1:])),
        "warmup_plays": 3, "reduced_holds": 3, "stall_us": submissions["Turn", -2][1][1] -
        submissions["Turn", -2][0][0], "ordered_changes": True,
        "clips": {k: rollup(values, eligible) for k, values in details.items()},
        "combined": rollup([r for rows in details.values() for r in rows], eligible),
    }
    if track_submissions:
        report["missed_submissions"] = missed
    return report


def diagnose(rows, captures, coverage=None):
    """An explanation for each unknown never earns a passing measurement."""
    missing = [(dpi, b, readings[i - 1][2] if i else -1,
                readings[i + 1][2] if i + 1 < len(readings) else -1)
               for dpi, readings in captures.items()
               for i, (_, b, n) in enumerate(readings) if n == -1]
    ensure(len(missing) == len(rows), "Missing or unexpected unclassified sample")
    counts = {dpi: defaultdict(int) for dpi in captures}
    sizes = {}
    for sample, row in zip(missing, rows):
        dpi, _, previous, following = sample
        ensure(sample == tuple(int(row[k]) for k in ("dpi", "end_us", "previous", "next")),
               "Inconsistent neighbors of unclassified sample")
        neither, left, right, both = (int(row[k]) for k in ("neither", "previous_only", "next_only", "both"))
        size = neither + left + right + both
        upper = coverage[dpi] if coverage is not None else 153
        ensure(min(neither, left, right, both) >= 0 and 0 < size <= upper and sizes.setdefault(dpi, size) == size,
               "Inconsistent probe counts")
        if coverage is not None:
            ensure(size == upper, "Missing pixels in the probe summary")
        if previous < 0 or following < 0:
            kind = "unbounded"
        elif neither:
            kind = "other_pixels"
        else:
            ensure(previous != following and left and right, "A single known drawing was reported as unknown")
            kind = "mixed_probes"
        counts[dpi][kind] += 1
    return counts


def pacing(submissions):
    """Check intervals within a clip, including warm-ups and stall trials.

    Cross-clip interruptions and immediate reduced-motion changes are free
    to replace a drawing at any time. Each clip has its own request.
    """
    gaps = [b[1] - a[1] for group in submissions.values() for a, b in zip(group, group[1:])]
    ensure(gaps and min(gaps) > 0, "Missing or non-monotonic submission times")
    return dict(intervals=len(gaps), minimum_us=min(gaps), below_35000_us=sum(d < 35_000 for d in gaps))


def recorded_scales(root):
    manifest = root / "scales.txt"
    if not manifest.exists():
        # Earlier recordings ran exactly the two endpoint scales.
        return SCALES
    scales = tuple(map(int, manifest.read_text(encoding="ascii").splitlines()))
    ensure(scales in (SCALES, ALL_SCALES), "Unexpected or incomplete scale list")
    ensure(all((root / name).is_file() for name in ("pacing.txt", "probes.csv", "unknown.csv")),
           "Missing scale coverage or frame pacing evidence")
    return scales


def rendering(rows):
    """Separate timer delivery, rasterization, the Win32 call and the Wine reply.

    All four timestamps use the application's monotonic clock. Keep the original
    metric anchored to the screen read. These diagnostics cannot excuse a miss.
    """
    fields = {"render_us", "ready_us", "complete_us", "pixels"}
    if not any(fields.intersection(r) for r in rows):
        return {}  # Historical captures have only the successful update time.
    groups = defaultdict(lambda: defaultdict(list))
    previous = 0
    last_clip = None
    for row in rows:
        ensure(all(row.get(k) not in (None, "") for k in fields), "Incomplete rendering measurements")
        dpi, clip, play = int(row["dpi"]), row["clip"], int(row["play"])
        request, begin, ready, submit, complete, stop, pixels = (
            int(row[k]) for k in ("request_us", "render_us", "ready_us", "submit_us",
                                  "complete_us", "stop_us", "pixels"))
        ensure(previous <= begin and request <= begin <= ready <= submit <= complete <= stop,
               "Overlapping or unordered rendering phases")
        ensure(0 < pixels <= (dpi * 2) ** 2, "Invalid updated pixel count")
        # A slow second update can make the two submission times look well
        # spaced even if the reader started mutating its bitmap too early.
        key = dpi, clip, play
        if key == last_clip:
            ensure(begin - previous >= 35_000, "Rendering resumed before the transfer hold ended")
        last_clip = key
        previous = complete
        if play >= 0:
            due = request + SLOT_US * FRAMES[clip].index(int(row["drawing"]))
            ensure(begin + CLOCK_QUANTUM_US >= due, "Drawing started before its time slot")
        if play > 0:
            steps = groups[dpi][clip]
            steps.append((begin - due, ready - begin, submit - ready, complete - submit, pixels))
    result = {}
    for dpi, clips in groups.items():
        result[dpi] = {}
        for clip, steps in clips.items():
            delay, render, update, reply, pixels = zip(*steps)
            late = [0, 0, 0]
            for start, draw, call, _, _ in steps:
                if start + draw + call > 35_000:
                    late[0 if start > 35_000 else 1 if start + draw > 35_000 else 2] += 1
            result[dpi][clip] = dict(
                begin_abs_us=stats(map(abs, delay)), render_us=stats(render), update_us=stats(update),
                reply_us=stats(reply), pixels=stats(pixels), full_updates=pixels.count((dpi * 2) ** 2),
                late_before_drawing=late[0], late_while_drawing=late[1], late_in_update=late[2])
    return result


def final_slots(rows):
    """Validate complete last drawings even if the timer disarmed at submission."""
    last = {}
    for row in rows:
        key = int(row["dpi"]), row["clip"], int(row["play"])
        last[key] = row
    holds = defaultdict(list)
    for (dpi, clip, play), row in last.items():
        stop = int(row["stop_us"])
        ensure(stop - int(row["request_us"]) >= len(FRAMES[clip]) * SLOT_US,
               f"Shortened {dpi} DPI {clip} play {play}")
        ensure(row.get("complete_us"), "Missing final transfer time")
        hold = stop - int(row["complete_us"])
        ensure(hold >= SLOT_US, f"Short final hold at {dpi} DPI {clip} play {play}")
        holds[dpi].append(hold)
    return {dpi: dict(plays=len(v), minimum_us=min(v)) for dpi, v in holds.items()}


def require_gdi(root, *, native, timed):
    """A lone reader must demonstrate the same comparison as the dual trial."""
    ensure(not any((root / name).exists() for name in
                   ("transport.json", "x11.log", "codes.txt", "x11-reply.txt")) and not any(root.glob("*/x11*")),
           "Cannot treat a two-reader test as a standalone GDI run")
    mode = root / "rgb-tolerance.txt"
    ensure(mode.is_file() and mode.read_bytes() == b"0\n", "Standalone GDI requires exact RGB")
    source = root / "gdi-source.txt"
    expected = b"win32\n" if native else b"wine-x11\n"
    ensure(source.is_file() and source.read_bytes() == expected, "Incorrect GDI display source")
    runner = root / "runner.sha256"
    if native:
        ensure(not any((root / f).exists() for f in ("runner.sha256", "runner-status.txt", "runner.log")),
               "A Wine recording cannot qualify as a Windows test")
    else:
        from wine import check_trial
        check_trial(root)
        digest = runner.read_text(encoding="ascii").strip() if runner.is_file() else ""
        ensure(len(digest) == 64 and all(c in "0123456789abcdef" for c in digest)
               and (root / "runner-status.txt").is_file() and (root / "runner.log").is_file(),
               "Missing Wine runner evidence")
    if timed:
        for name in ("scales.txt", "timed-format.txt", "probes.csv", "unknown.csv", "final-slot.txt",
                     "post-roll.txt", "pacing.txt"):
            ensure((root / name).is_file(), f"Missing standalone GDI record {name}")


def audit(root, plays, *, track_submissions=False):
    from wine import check_trial
    check_trial(root)
    ensure(1 <= plays <= 100, "Bad play count")
    scales = recorded_scales(root)
    captures = defaultdict(list)
    submissions = defaultdict(lambda: defaultdict(list))
    seen = None
    rows = table(root / "submissions.csv")
    for r in rows:
        dpi = int(r["dpi"])
        key = (r["clip"], int(r["play"]))
        ensure((dpi, key) == seen or key not in submissions[dpi], "Split submission group")
        submissions[dpi][key].append(tuple(int(r[k]) for k in ("request_us", "submit_us", "stop_us", "drawing")))
        seen = (dpi, key)
    for r in table(root / "samples.csv"):
        captures[int(r["dpi"])].append(tuple(int(r[k]) for k in ("begin_us", "end_us", "drawing")))
    ensure(tuple(captures) == tuple(submissions) == scales and
           all(captures[a][-1][1] < captures[b][0][0] for a, b in zip(scales, scales[1:])),
           "Missing or overlapping DPI runs")
    report = {str(dpi): inspect_scale(submissions[dpi], captures[dpi], plays,
                                      track_submissions=track_submissions) for dpi in scales}
    boundary = root / "post-roll.txt"
    if boundary.exists():
        ensure(boundary.read_text(encoding="ascii").strip() == POST_ROLL, "Wrong final read protocol")
        for dpi in scales:
            report[str(dpi)]["post_roll"] = post_roll(submissions[dpi], captures[dpi], plays)
    for dpi, clips in rendering(rows).items():
        report[str(dpi)]["rendering"] = clips
    # Recordings made before the final-slot check retain their original
    # results. Never move the recorded stop time to credit a late read.
    slot = root / "final-slot.txt"
    if slot.exists():
        ensure(slot.read_text(encoding="ascii").strip() == str(SLOT_US), "Wrong final drawing duration")
        for dpi, holds in final_slots(rows).items():
            report[str(dpi)]["final_holds"] = holds
    # The original recordings predate the submission guard. Keep their
    # historical summaries reproducible while requiring it on new runs.
    guard = root / "pacing.txt"
    if guard.exists():
        ensure(guard.read_text(encoding="ascii").strip() == "35000", "Wrong frame pacing contract")
        for dpi in scales:
            report[str(dpi)]["pacing"] = pacing(submissions[dpi])
    coverage = None
    if (root / "probes.csv").exists():
        probes = [(int(r["dpi"]), int(r["probes"])) for r in table(root / "probes.csv")]
        ensure(tuple(dpi for dpi, _ in probes) == scales, "Missing or repeated pixel counts")
        coverage = dict(probes)
        for dpi, amount in probes:
            ensure(153 < amount <= (dpi * 2) ** 2, "Invalid pixel coverage")
            report[str(dpi)]["opaque_probes"] = amount
    version = root / "timed-format.txt"
    if version.exists():
        ensure(coverage and version.read_text(encoding="ascii").strip() == timed_points.FORMAT,
               "Wrong timed map version or missing opaque probes")
    else:
        ensure(not any(root.glob("*/*-masks.csv")), "Missing timed map version")
    if coverage or (root / "unknown.csv").exists():
        unknowns = table(root / "unknown.csv")
        diagnostics = diagnose(unknowns, captures, coverage)
        for dpi, counts in diagnostics.items():
            report[str(dpi)]["unclassified_context"] = dict(counts)
            if version.exists():
                fields = ("previous", "next", "neither", "previous_only", "next_only", "both")
                details = [tuple(int(row[k]) for k in fields) for row in unknowns if int(row["dpi"]) == dpi]
                times = [(a, b) for a, b, n in captures[dpi] if n < 0]
                failed = [(a, b, row) for (a, b), row in zip(times, details, strict=True)]
                report[str(dpi)]["point_maps"] = timed_points.audit(
                    root / str(dpi), "gdi", coverage[dpi], failed)
    return report


def run_wine(root, plays, all_scales=False):
    from desktop import gui_test, wine_path
    ensure(sys.platform.startswith("linux"), "Use the Windows test runner on a disposable native desktop")
    root.mkdir(parents=True)
    env = os.environ.copy()
    for name in ("MIRELLE_ART_DIR", "MIRELLE_X11_OBSERVER", "MIRELLE_COVER_REPLAY",
                 "MIRELLE_REPLAY_FULL_REDRAW", "MIRELLE_REPLAY_NO_REPLY", "MIRELLE_PRESENTATION_ALL_SCALES"):
        env.pop(name, None)
    env.update(MIRELLE_DISPOSABLE_DESKTOP="1", MIRELLE_PRESENTATION=wine_path(root),
               MIRELLE_PRESENTATION_PLAYS=str(plays), MIRELLE_WINE_TIMEOUT="900s")
    if all_scales:
        env.update(MIRELLE_PRESENTATION_ALL_SCALES="1", MIRELLE_WINE_TIMEOUT="1980s")
    gui_test(root, env, "--ignored", "--exact", "win::pet::tests::presentation::b06_presented_frames")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--wine", action="store_true", help="Run on an isolated X server before auditing")
    parser.add_argument("--enforce", action="store_true", help="Require full observation and measured limits")
    parser.add_argument("--all-scales", action="store_true", help="Require 100, 125, 150, 175 and 200 percent")
    parser.add_argument("--plays", type=int, default=100, help="1 to 100, shortened runs are smoke checks only")
    args = parser.parse_args()
    ensure(1 <= args.plays <= 100, "Invalid play count")
    if args.wine:
        run_wine(args.folder.resolve(), args.plays, args.all_scales)
    require_gdi(args.folder, native=not (args.folder / "runner.sha256").exists(), timed=True)
    outcome = audit(args.folder, args.plays, track_submissions=True)
    if args.all_scales:
        ensure(recorded_scales(args.folder) == ALL_SCALES, "Missing intermediate scale trials")
    with (args.folder / "presentation.json").open("x", encoding="utf-8") as f:
        json.dump(outcome, f, indent=2, allow_nan=False)
        f.write("\n")
    for scale, section in outcome.items():
        measured = section["combined"]
        print(f"{scale} DPI, {section['sample_hz']:.1f} Hz. "
              f"{measured['observed']}/{measured['required']} visible. "
              f"Timing limits met {measured['within_display_limits']}")
    ensure(all(section["unknown_including_warmup"] == 0 for section in outcome.values()),
           "B06 failed. Unrecognized screen content. Review samples.csv and unknown.csv.")
    ensure(all(not s["missed_submissions"] for s in outcome.values()),
           "GDI missed a submitted drawing, including warm-up. Review presentation.json.")
    ensure(all("point_maps" in section for section in outcome.values()), "Missing timed point maps")
    ensure(all("final_holds" in section for section in outcome.values()), "Missing final drawing durations")
    ensure(all(s.get("pacing", {}).get("below_35000_us") == 0 for s in outcome.values()),
           "Missing pacing record or submissions less than 35 ms apart")
    if args.enforce or args.plays == 100:
        import incident
        incident.enforce_pairs(incident.recorded_gdi_pairs(args.folder))
        ensure(all(t["within_display_limits"] is True for zone in outcome.values()
                   for t in [zone["combined"], *zone["clips"].values()]),
               "B06 display budget was missed or could not be verified")

