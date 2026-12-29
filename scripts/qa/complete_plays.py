"""Audit complete, in-play observations without borrowing a read across clip boundaries.

This is an additional property of a recording. The ordinary B06 performance
gate and the deliberately stalled timer test are evaluated separately.
"""
import argparse
from bisect import bisect_left
from collections import defaultdict
from itertools import groupby
from pathlib import Path

import incident
from presentation import FRAMES, ALL_SCALES, SUBMISSION_RULE
from summarize import table, ensure, load
import x11_motion


def spans(samples, start, stop, expected, ident):
    # Captures are ordered by begin time. Allow the neutral hold before the
    # first visible change. A read crossing either boundary can earn no credit.
    left = bisect_left(samples, (start,))
    right = bisect_left(samples, (stop,))
    groups = [(drawing, list(group)) for drawing, group in groupby(
        (r for r in samples[left:right] if r[1] < stop), key=lambda r: r[2])]
    if groups and groups[0][0] == 0:
        groups.pop(0)
    found = [drawing for drawing, group in groups]
    ensure(found == expected, f"{ident} expected {expected}, found {found}")
    return [(len(g), g[0][1] - start, g[-1][1] - start) for _, g in groups]


def full_trial(root):
    rows = []
    programs = set()
    for lane in ("shared", "copied"):
        folder = root / ("timed-" + lane)
        report = x11_motion.audit(folder, 100)
        cfg = report["configuration"]
        ensure(report == load(folder / "dual-presentation.json") and report["passed"]
               and cfg["transport"] == lane and not report.get("negative_control")
               and cfg.get("submission_rule") == SUBMISSION_RULE
               and type(cfg.get("rgb_tolerance")) is int and cfg["rgb_tolerance"] == 0,
               f"Invalid or failing {lane} recording")
        ensure((folder / "rgb-tolerance.txt").read_text().strip() == "0" and
               set(map(int, report["gdi"])) == set(ALL_SCALES) and
               set(report["x11"]) == set(report["gdi"]), "Missing scale or inexact measurement")
        programs.add((report["runner_sha256"], cfg["reader_sha256"],
                      tuple(report["x11"][str(d)]["reference_sha256"] for d in ALL_SCALES)))
        gdi = defaultdict(list)
        for r in table(folder / "samples.csv"):
            gdi[int(r["dpi"])].append(tuple(int(r[k]) for k in ("begin_us", "end_us", "drawing")))
        clips = defaultdict(list)
        for r in table(folder / "submissions.csv"):
            n = int(r["play"])
            if n >= 0:
                clips[int(r["dpi"]), n, r["clip"]].append(
                    tuple(int(r[k]) for k in ("request_us", "stop_us", "drawing", "submit_us")))
        ensure(set(clips) == {(dpi, n, clip) for dpi in ALL_SCALES for n in range(101)
                              for clip in FRAMES}, "Incomplete or unexpected clips")
        for dpi in ALL_SCALES:
            opaque = report["gdi"][str(dpi)]["opaque_probes"]
            x11, _ = x11_motion.samples(folder / str(dpi), opaque, 100)
            for name, samples in (("gdi", gdi[dpi]), ("x11", x11)):
                ensure(len(samples) == report[name][str(dpi)]["screen_reads"] and
                       all(a <= b and v >= 0 for a, b, v in samples) and
                       all(r[1] <= s[0] and r[1] < s[1] for r, s in zip(samples, samples[1:])),
                       f"{lane}, {dpi}, {name} incomplete, broken or out-of-order samples")
            for n in range(101):
                for clip, expected in FRAMES.items():
                    idx = (dpi, n, clip)
                    records = clips[idx]
                    start, stop = records[0][:2]
                    ensure([r[2] for r in records] == expected and
                           all(r[:2] == (start, stop) and start <= r[3] < stop for r in records),
                           f"{lane} {idx} dropped drawing or incorrect boundary")
                    w = spans(gdi[dpi], start, stop, expected, f"{lane} GDI {idx}")
                    x = spans(x11, start, stop, expected, f"{lane} X11 {idx}")
                    for i, ((_, _, tag, sent), wr, xr) in enumerate(zip(records, w, x, strict=True)):
                        rows.append(dict(display=lane, scale_percent=dpi*100//96, play=n, clip=clip,
                                         step=i+1, drawing=tag, submit_us=sent-start,
                                         gdi_count=wr[0], gdi_first_end_us=wr[1], gdi_last_end_us=wr[2],
                                         x11_count=xr[0], x11_first_end_us=xr[1], x11_last_end_us=xr[2]))
    ensure(len(programs) == 1, "Different test programs, observers or drawings")
    ensure(len(rows) == 16160, "Expected 16,000 measured changes and 160 in warm-ups")
    return {"reads": rows}


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("root", type=Path, help="Directory from saved.py --all-scales")
    cli.add_argument("--out", type=Path, help="Write a new CSV with one row per drawing change")
    args = cli.parse_args()
    trial = full_trial(args.root)
    if args.out:
        with args.out.open("xb") as f:
            f.write(incident.export(trial))
    print(len(trial["reads"]), "changes with complete in-play observations on both readers")

