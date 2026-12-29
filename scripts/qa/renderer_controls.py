"""Switch off each Saved renderer fix separately, then restore both.

Eight private, multicore Wine runs use one executable, one pair of drawings
and the same exact RGB readers. No process failure counts as a control
without the complete observations, defect maps and expected exit statuses.
"""
import argparse
from pathlib import Path

import incident
import linux_context
import pair_points
import replay
from summarize import ensure, load

PATHS = ("shared", "copied")
READERS = ("gdi", "x11")


def trials(root):
    for lane in PATHS:
        for repeat in range(4):
            yield root / (lane + "-" + (str(repeat) if repeat else "control")), lane, repeat


def record(folder, lane, repeat):
    control = repeat == 0
    print("Recording", folder.name, flush=True)
    with linux_context.recording(folder.with_suffix(".json")):
        try:
            replay.wine(folder, lane, control and lane == "copied",
                        no_reply=control and lane == "shared")
        except ValueError:
            # Only check_driver's completed GDI rejection has already saved
            # a replay. Recheck it from scratch, including the panic reason.
            path = folder / "replay.json"
            if not control or not path.is_file():
                raise
            check = replay.audit(folder, native=False)
            if check["passed"] or check["process_status"][0] != 101 or check != load(path):
                raise
        else:
            check = replay.audit(folder, native=False)
            replay.evidence(folder / "replay.json", check)
    ensure(check["passed"] is (not control),
           "Fault was not reproduced" if control else "Broken image or missed drawing with both fixes enabled")


def verify_context(root):
    cpus = None
    for folder, lane, repeat in trials(root):
        config = load(folder / "transport.json")
        value = config.get("rgb_tolerance")
        ensure(type(value) is int and value == 0, "Exact RGB controls required")
        ensure(config.get("transport") == lane and
               config.get("full_redraw") is (lane == "copied" and repeat == 0) and
               config.get("x11_reply") is (lane != "shared" or repeat != 0),
               "Incorrect display or renderer switches")
        context = linux_context.inspect(folder.with_suffix(".json"))
        this_run = sorted(context["per_cpu_percent"], key=int)
        ensure(len(this_run) >= 2, "Use at least two logical CPUs for the transport controls")
        if cpus is None:
            cpus = this_run
        ensure(cpus == this_run, "The selected CPUs changed between controls")
    return cpus


def observations(root):
    """One row for each reader in each trial. Keep the two clocks separate."""
    for folder, lane, repeat in trials(root):
        report = load(folder / "replay.json")
        config = report["configuration"]
        for source in READERS:
            values = [s[source] for s in report["scenarios"].values()]
            counts = {k: sum(v[k] for v in values)
                      for k in ("reads", "unknown", "black", "mixed", "other_unmatched")}
            ensure(counts["unknown"] == counts["black"] + counts["mixed"] + counts["other_unmatched"],
                   "Rejected readings do not match the classification totals")
            yield dict(path=lane, trial=repeat if repeat else "Control", reader=source,
                       wait_for_server=int(config["x11_reply"]), full_redraw=int(config["full_redraw"]),
                       updates=sum(replay.SCENARIOS.values()), **counts,
                       most_black_pixels=max(v["max_black_pixels"] for v in values),
                       screen_verdict="Pass" if report["passed"] else "Fail")


def audit(root):
    cpus = verify_context(root)
    # compare() independently decodes every rejected pixel map, checks the
    # status of each process and requires six clean, distinct recordings.
    tested = pair_points.compare([folder for folder, _, _ in trials(root)])
    controls = {path: tested["groups"][path][0] for path in PATHS}
    disabled = {path: sum(rows[who]["unknown"] for who in READERS)
                for path, rows in controls.items()}
    ensure(sum(disabled.values()) == len(tested["observations"]), "Unaccounted damaged read")
    rows = list(observations(root))
    ensure(sum(r["reads"] for r in rows if r["screen_verdict"] == "Pass") == tested["corrected"] and
           sum(r["unknown"] for r in rows) == len(tested["observations"]), "Wrong summary count")
    return dict(cpus=cpus, runner=tested["runner"], reader=tested["reader"], pair=tested["pair"],
                opaque=tested["opaque"], rgb_tolerance=0, controls=disabled, groups=tested["groups"],
                common_black_masks=tested["same_black"], corrected_reads=tested["corrected"],
                corrected_updates=6 * sum(replay.SCENARIOS.values()), reads=rows)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--wine", action="store_true", help="Run on fresh disposable Wine displays")
    mode.add_argument("--audit", action="store_true", help="Recalculate from raw files only")
    args = parser.parse_args()
    root = args.folder.resolve()
    report = root / "controls.json"
    if args.wine:
        import os
        from benchmark import exclusive_trial
        ensure(hasattr(os, "sched_getaffinity") and len(os.sched_getaffinity(0)) >= 2,
               "Multicore Linux required for live renderer controls")
        with exclusive_trial():
            root.mkdir(parents=True)
            for item in trials(root):
                record(*item)
    result = audit(root)
    table = root / "Mirelle-renderer-controls.csv"
    if args.wine:
        replay.evidence(report, result)
        with table.open("xb") as file:
            file.write(incident.export(result))
    else:
        ensure(result == load(report) and incident.export(result) == table.read_bytes(),
               "Changed renderer controls")
    for path, description in zip(PATHS, ("server wait off", "complete redraw"), strict=True):
        print(path, description, result["controls"][path], "rejected reads")
    print("Both fixes on,", result["corrected_updates"], "updates,",
          result["corrected_reads"], "exact reads, zero unknown")


if __name__ == "__main__":
    main()
