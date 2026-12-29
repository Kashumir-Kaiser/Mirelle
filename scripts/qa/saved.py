"""B06 regression check on two isolated displays using the production renderer.

A rapid pass checks every read during 3,500 updates per display. A timed
pass also requires the exact 37 affected Saved transitions on both readers.
Use --audit to recompute a previous run without starting a display.
"""
import argparse
from hashlib import sha256
from pathlib import Path

import incident
import presentation
import replay
from summarize import ensure, load
import timed_control
from wine import check_exit
import x11_motion

PATHS = ("shared", "copied")


def verdict(runs, *, timed):
    """A missing pair is a failure even when overall coverage is sufficient."""
    expected = {f"rapid-{name}" for name in PATHS}
    if timed:
        expected.update(f"timed-{name}" for name in PATHS)
    ensure(set(runs) == expected, "Incomplete or mismatched Saved regression series")
    ensure(len({r["runner"] for r in runs.values()}) == 1, "Different test executables")
    ensure(len({r["pair"] for r in runs.values()}) == 1, "Different drawings under test")
    for test in ("rapid", "timed") if timed else ("rapid",):
        shared, copied = (runs[f"{test}-{name}"] for name in PATHS)
        ensure(shared["reader"] == copied["reader"], "Display observer changed")
        ensure(shared["scales"] == copied["scales"], "Different display scales")
    failed = {}
    for name, result in runs.items():
        issues = []
        if not result["passed"] and not result.get("aggregate_passed"):
            issues.append("observer, timing or coverage failure")
        if result["unidentified"] != 0:
            issues.append(f"{result['unidentified']} unidentified samples")
        if name.startswith("timed-"):
            for miss in result.get("missed_submissions", []):
                issues.append(f"{miss['reader']} {miss['dpi']} DPI {miss['clip']} play {miss['play']} "
                              f"missed submitted drawings {miss['drawings']}")
            states = result["plays"]
            ensure(set(states) == set(map(str, incident.AFFECTED)), "Missing or additional affected plays")
            for play, state in states.items():
                if state != "observed":
                    issues.append(f"Saved play {play} {state}")
        if issues:
            failed[name] = issues
        else:
            ensure(result["passed"], "Unexplained display failure")
    return dict(passed=not failed, failed=failed, runs=runs)


def inspect(root, name, *, run, all_scales, context=False):
    timed = name.startswith("timed-")
    path = name.split("-", 1)[1]
    folder = root / name
    if context:
        import linux_context
        counters = root / f"{name}-context.json"
    if run:
        from contextlib import nullcontext
        with linux_context.recording(counters) if context else nullcontext():
            replay.wine(folder, path, False, plays=100 if timed else None, all_scales=timed and all_scales)
    if context:
        # Context never excuses a skipped, late or unrecognized drawing.
        stats = linux_context.inspect(counters)
        times = stats["selected_percent"]
        print(name, f"CPU steal {times['steal']:.2f}%, {stats['cgroup']['nr_throttled']} throttled periods")
    check_exit((folder / "runner.log").read_bytes(), name)
    report = x11_motion.audit(folder, 100) if timed else replay.audit(folder, False)
    if run:
        ensure(report["configuration"].get("rgb_tolerance") == 0, "Exact RGB evidence required")
        if timed:
            ensure(report["configuration"].get("submission_rule") == presentation.SUBMISSION_RULE,
                   "Every submitted drawing must be observed")
        key = "timed_point_format" if timed else "point_format"
        ensure(key in report["configuration"], f"Missing point classifications for {name}")
    file = folder / ("dual-presentation.json" if timed else "replay.json")
    if run:
        replay.evidence(file, report)
    else:
        stored = load(file)
        matches = x11_motion.matches_record(report, stored) if timed else report == stored
        ensure(matches, f"Raw observations disagree with {file.name}")
    return observation(folder, name, report, all_scales=all_scales)


def observation(folder, name, report, *, all_scales):
    """Summarize a verified recording, including those stored under their original lab names."""
    timed = name.startswith("timed-")
    path = name.split("-", 1)[1]
    config = report["configuration"]
    ensure("overlay_sha256" not in config and not (folder / "injections.txt").exists(),
           "Injected damage cannot be used as a clean Saved run")
    ensure(config["transport"] == path and config["x11_reply"] is True and config["full_redraw"] is False,
           "Wrong display or renderer settings")
    result = dict(runner=report["runner_sha256"], reader=config["reader_sha256"], passed=report["passed"])
    if timed:
        scales = list(presentation.ALL_SCALES if all_scales else presentation.SCALES)
        ensure(report["full_run"] and config["scales"] == scales and config["minimum_gap_us"] == 35_000,
               "Incomplete timed playback")
        frames = (folder / "192" / "reference.bgra").read_bytes()
        stride = 384 * 384 * 4
        checks = ([report["saved_pairs"][str(n)] for n in incident.AFFECTED]
                  if "saved_pairs" in report else incident.recorded_pairs(folder, report, incident.AFFECTED))
        if any(state != "observed" for state in checks):
            result["aggregate_passed"] = report.get("aggregate_passed", report["passed"])
            result["passed"] = False
        rows = [report[k][str(dpi)] for dpi in scales for k in ("gdi", "x11")]
        if "submission_rule" in config:
            result["missed_submissions"] = [
                dict(reader=k, dpi=dpi, **miss) for dpi in scales for k in ("gdi", "x11")
                for miss in report[k][str(dpi)]["missed_submissions"]
            ]
        result.update(pair=sha256(frames[11*stride:13*stride]).hexdigest(), scales=scales,
                      reads=sum(r["screen_reads"] for r in rows),
                      unidentified=sum(r["unknown_including_warmup"] for r in rows),
                      plays=dict(zip(map(str, incident.AFFECTED), checks, strict=True)))
    else:
        rows = [group[who] for group in report["scenarios"].values() for who in ("gdi", "x11")]
        result.update(pair=report["pair_sha256"], scales=[192],
                      reads=sum(r["reads"] for r in rows), unidentified=sum(r["unknown"] for r in rows))
    return result


def compare_controls(runs, controls, plays):
    """A damaged image has to fail on the same readers that passed clean playback."""
    required = [n for n in incident.AFFECTED if n <= plays]
    ensure(set(controls) == set(PATHS) and len({c["overlay"] for c in controls.values()}) == 1,
           "Missing or inconsistent control programs")
    for path in PATHS:
        clean = runs["timed-" + path]
        planted = controls[path]
        ensure(planted["transport"] == path and planted["plays"] == plays and
               planted["screen_passed"] is False and planted["covered"] == required and
               clean["passed"] and clean["runner"] == planted["runner"] and
               clean["reader"] == planted["reader"], f"Unmatched {path} control or screen verdict")


def match_settings(clean, control, overlay, plays, one_level=False):
    """Only the injection and the requested subset of trials may differ."""
    expected = dict(clean, plays=plays, scales=list(presentation.SCALES),
                    overlay_sha256=overlay, overlay_triggers=1)
    # A control deliberately fails the clean verdict. Its own rule is to reject
    # every complete view of the planted damage, including the warm-up.
    expected.pop("saved_rule", None)
    if one_level:
        ensure(clean.get("rgb_tolerance") == 0, "Single-level fault test requires exact comparison")
        expected["overlay_kind"] = "one-level"
    ensure(control == expected, "Inconsistent settings between clean playback and the fault test")


def check_controls(root, results, folders, *, run, plays, one_level=False):
    """Match deliberate faults with the corresponding clean recordings."""
    ensure(set(folders) == set(PATHS), "Need both display paths for controls")
    planted = {}
    for path in PATHS:
        damaged = folders[path]
        clean = root / ("timed-" + path)
        print("Checking one color level on" if one_level else "Checking deliberate damage on", path, flush=True)
        planted[path] = timed_control.run(damaged, run, path, plays, one_level)
        match_settings(load(clean / "transport.json"), load(damaged / "transport.json"),
                       planted[path]["overlay"], plays, one_level)
        for dpi in ("96", "192"):
            ensure((clean / dpi / "reference.bgra").read_bytes() ==
                   (damaged / dpi / "reference.bgra").read_bytes(), "Different drawings in control")
    compare_controls(results, planted, plays)
    return planted


def check(root, *, run, timed, all_scales, controls=None, one_level=False, context=False):
    if not run and controls is None:
        recorded = load(root / "saved.json")
        if "controls" in recorded:
            controls = recorded["controls"]["shared"]["plays"]
            timed = True
        else:
            ensure(not any((root / ("control-" + path)).exists() for path in PATHS),
                   "Missing saved control results")
    if not run:
        if "one_level" in load(root / "saved.json"):
            one_level = True
        else:
            ensure(not any((root / ("one-level-" + path)).exists() for path in PATHS),
                   "Missing single-level results")
    ensure(controls is None or (timed and controls in (4, 100)), "Controls require timed playback")
    ensure(not one_level or controls is not None, "Use --one-level with --controls")
    if run:
        root.mkdir(parents=True)
    results = {}
    for test in ("rapid", "timed") if timed else ("rapid",):
        for path in PATHS:
            name = f"{test}-{path}"
            print("Checking", name, flush=True)
            summary = inspect(root, name, run=run, all_scales=all_scales, context=context)
            results[name] = summary
            print(name, summary["reads"], "reads,", summary["unidentified"], "unidentified", flush=True)
            if test == "timed":
                n = sum(value == "observed" for value in summary["plays"].values())
                print(name, n, "of 37 affected plays observed by both readers", flush=True)
    report = verdict(results, timed=timed)
    for label, errors in report["failed"].items():
        print(label, ", ".join(errors))
    if run and not report["passed"]:
        replay.evidence(root / "saved.json", report)
    ensure(report["passed"], "B06 Saved regression failed. Retain all raw files.")
    # Keep planted faults completely separate from the performance measurements.
    if controls is not None:
        folders = {p: root / ("control-" + p) for p in PATHS}
        report["controls"] = check_controls(root, results, folders, run=run, plays=controls)
        if one_level:
            folders = {p: root / ("one-level-" + p) for p in PATHS}
            report["one_level"] = check_controls(root, results, folders, run=run, plays=controls, one_level=True)
            for path in PATHS:
                ensure(report["controls"][path]["overlay"] != report["one_level"][path]["overlay"],
                       "Single-level and ordinary fault programs must differ")
    if run:
        replay.evidence(root / "saved.json", report)
    else:
        ensure(report == load(root / "saved.json"), "Saved regression result changed")
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--wine", action="store_true", help="Create a new recording with private displays")
    mode.add_argument("--audit", action="store_true", help="Recalculate every result from the recorded readings")
    parser.add_argument("--timed", action="store_true", help="Also run all 100 plays per clip at 100% and 200%")
    parser.add_argument("--all-scales", action="store_true", help="Also use 125%, 150% and 175% for timed playback")
    parser.add_argument("--controls", type=int, choices=(4, 100),
                        help="Include timed playback and test deliberate faults on 3 or all 37 affected plays")
    parser.add_argument("--one-level", action="store_true",
                        help="Also require both readers to reject a one-level change in one channel of one pixel")
    parser.add_argument("--linux-context", action="store_true",
                        help="Record or verify CPU and cgroup counters for each clean playback test")
    args = parser.parse_args()
    from benchmark import exclusive_trial
    with exclusive_trial(recording=args.wine):
        check(args.root.resolve(), run=args.wine, timed=args.timed or args.all_scales or args.controls is not None,
              all_scales=args.all_scales, controls=args.controls, one_level=args.one_level, context=args.linux_context)

