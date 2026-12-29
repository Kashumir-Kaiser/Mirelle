"""Compare the original Saved failures with a zero-tolerance five-scale retest.

Only works on synthetic screen-test records. Recompute the entire test and
all four deliberate-fault runs before exporting a row for each affected play.
"""
import argparse
from collections import defaultdict
from hashlib import sha256
import json
from pathlib import Path

import incident
import presentation
import saved
from summarize import ensure, load, table


def details(reads, result):
    """Keep the two readers and their independent clock readings separate."""
    ensure(tuple(r["play"] for r in reads) == incident.AFFECTED, "Missing or reordered original plays")
    ensure(result["passed"] and not result["failed"], "Failed screen trial")
    rows = []
    for r in reads:
        row = dict(csv_row=r["csv_row"], play=r["play"], original_unknown_us=r["completion_in_play_us"])
        key = str(r["play"])
        for path, prefix in (("shared", ""), ("copied", "copy_")):
            timed = result["runs"]["timed-" + path]
            ensure(timed["plays"][key] == "observed", "Unobserved drawing pair")
            for reader in ("gdi", "x11"):
                label = path + "_" + reader
                stem = prefix + reader
                base = r[prefix + "retest_request_us"]
                before = r[stem + "_last11_us"] - base
                after = r[stem + "_first12_us"] - base
                ensure(0 <= before < after, "Missing or reversed 11 to 12 change")
                row[label + "_last11_us"] = before
                row[label + "_first12_us"] = after
                for group in ("controls", "one_level"):
                    evidence = result[group][path]
                    ensure((evidence.get("overlay_kind") == "one-level") == (group == "one_level"),
                           "Unexpected type of injected fault")
                    probe = evidence["observers"][reader]["by_play"][key]
                    n = probe["inside"]
                    ensure(type(n) is int and 1 <= n <= probe["found"], "Missing complete detection")
                    reason = "one_level" if group == "one_level" else ("black" if path == "shared" else "mixed")
                    row[label + "_rejected_" + reason] = n
        rows.append(row)
    return rows


def schedule(rows, report):
    """Check visibility of each group separately and account for skipped slots."""
    changes = defaultdict(list)
    for row in rows:
        play = int(row["play"])
        if play >= 0:
            changes[(int(row["dpi"]), row["clip"], play)].append(row)
    missed = []
    scales = []
    observed = planned = 0
    for dpi in presentation.ALL_SCALES:
        for clip, frames in presentation.FRAMES.items():
            count = 0
            for play in range(101):
                updates = changes.pop((dpi, clip, play), [])
                sequence = [int(item["drawing"]) for item in updates]
                ensure(sequence and sequence[0] == frames[0] and sequence[-1] == frames[-1] and
                       sequence == [v for v in frames if v in sequence], "Invalid submission sequence")
                for before, after in zip(updates, updates[1:]):
                    a, b = (frames.index(int(r["drawing"])) for r in (before, after))
                    if b > a + 1:
                        resumed = int(after["render_us"]) - int(after["request_us"])
                        ensure(resumed + presentation.CLOCK_QUANTUM_US >= b * presentation.SLOT_US,
                               "The clock abandoned a drawing before it expired")
                        missed.append(dict(dpi=dpi, clip=clip, play=play, drawings=frames[a+1:b],
                                           resumed_us=resumed, resumed_with=frames[b]))
                if play > 0:
                    count += len(sequence)
            stats = dict(dpi=dpi, clip=clip, planned=100 * len(frames), observed=count)
            for who in ("gdi", "x11"):
                data = report[who][str(dpi)]["clips"][clip]
                ensure(data["required"] == 100 * len(frames) and count == data["observed"] == data["submitted"],
                       "A submitted change was missed by a reader")
                error = data["display_abs_us"]
                ensure(error["n"] == count and data["within_display_limits"] is True and
                       0 <= error["p95"] <= 35_000, "Timing result missing or outside the limit")
                stats[who + "_p95_us"] = int(error["p95"])
            scales.append(stats)
            observed += count
            planned += 100 * len(frames)
    ensure(not changes and planned == 8000 and
           observed + sum(len(m["drawings"]) for m in missed if m["play"] > 0) == planned,
           "Incomplete accounting for expired drawings")
    return dict(observed=observed, planned=planned, expired=missed, scales=scales)


def check(original, root):
    result = saved.check(root, run=False, timed=True, all_scales=True, controls=100, one_level=True)
    for name in [*result["runs"], "control-shared", "control-copied", "one-level-shared", "one-level-copied"]:
        config = load(root / name / "transport.json")
        if not name.startswith("rapid-"):
            ensure(config.get("post_roll") == presentation.POST_ROLL, "Missing read after stop")
            ensure(config.get("submission_rule") == presentation.SUBMISSION_RULE,
                   "Every submitted drawing must be observed")
        ensure(type(config.get("rgb_tolerance")) is int and config["rgb_tolerance"] == 0,
               "Every observer must use exact RGB comparisons")
    shared, copied = root / "timed-shared", root / "timed-copied"
    paired = incident.both_displays(original, shared, copied)
    rows = details(paired["reads"], result)
    timing = {path: schedule(table(folder / "submissions.csv"), load(folder / "dual-presentation.json"))
              for path, folder in (("shared", shared), ("copied", copied))}
    reads = sum(run["reads"] for run in result["runs"].values())
    ensure(reads > 0 and all(r["unidentified"] == 0 for r in result["runs"].values()),
           "Broken image in a clean run")
    totals = {name: sum(value for row in rows for key, value in row.items() if key.endswith("_rejected_" + name))
              for name in ("black", "mixed", "one_level")}
    digest = sha256((shared / "192/reference.bgra").read_bytes()).hexdigest()
    return dict(reads=rows, clean_reads=reads, rejected=totals, timing=timing,
                original_sha256=paired["initial_sha256"],
                runner_sha256=result["runs"]["timed-shared"]["runner"], reference_sha256=digest)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("original", type=Path)
    p.add_argument("suite", type=Path)
    p.add_argument("output", type=Path)
    args = p.parse_args()
    summary = check(args.original, args.suite)
    args.output.mkdir(parents=True)
    (args.output / "Mirelle-exact-color.csv").write_bytes(incident.export(summary))
    (args.output / "exact-color.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="ascii")
    print(len(summary["reads"]), "verified transitions,", summary["clean_reads"], "clean readings")
    print("Complete exposures rejected", summary["rejected"])
