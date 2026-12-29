"""B06 negative control on private displays. Never use it as a performance trial.

An independent client covers two opaque points or part of the page while
drawing 11 is on screen. Both readers must report the exact affected plays,
time intervals and point masks. The underlying screen test must fail.
"""
import argparse
from bisect import bisect_right
import csv
from hashlib import sha256
from pathlib import Path

import incident
import replay
import timed_points
import x11_motion
from summarize import ensure, load, table

FIELDS = "play,ten_us,eleven_us,before_us,mapped_us,closing_us,closed_us"


def expected(art, transport, tolerance=3, one_level=False):
    """Derive expected matches from the compiled art before reading the observations."""
    import numpy as np
    frames = np.frombuffer(art, np.uint8).reshape(19, 384, 384, 4).astype(np.int16)
    opaque = frames[0, :, :, 3] == 255
    photos = frames[:, opaque, :3]
    ensure(photos.shape[1] == 54_675, "Wrong reference coverage")
    bits = (1 << np.arange(19, dtype=np.uint32))
    bits[17] = 0
    patterns = {}
    for drawing in ((11, 12) if one_level or transport == "shared" else (11,)):
        faults = frames[drawing].copy()
        if one_level:
            ensure(tolerance == 0 and opaque[282, 196] and
                   np.all(frames[:, 282, 196] == frames[11, 282, 196]), "Invalid stationary probe")
            faults[282, 196, 0] ^= 1
        elif transport == "shared":
            for x, y in ((230, 189), (236, 190)):
                faults[y, x, :3] = 0
        else:
            # Differences through row 169 are above the observed
            # transfer boundary. Everything below it stays on drawing 11.
            faults[:170] = frames[12, :170]
        colors = faults[opaque, :3]
        matches = np.all(np.abs(photos - colors) <= tolerance, axis=2)
        changes = int((~matches[drawing]).sum())
        # The exact comparison catches 11 more one-to-three-level changes.
        top = 56 if tolerance == 0 else 45
        planned = 1 if one_level else 2 if transport == "shared" else top
        ensure(changes == planned, "Wrong control point locations")
        values = (bits[:, None] * matches).sum(axis=0)
        values[(values == 0) & np.all(colors <= tolerance, axis=1)] = timed_points.BLACK
        patterns[tuple(map(int, values))] = drawing
    return patterns


def triggers(root, plays, rows):
    """Check that the helper saw the transition on screen before intervening."""
    trace = replay.read_log(root / "triggers.csv", "play,drawing,time_us")
    stamps = {}
    next_play, last = 0, 0
    for entry in trace:
        n, drawing, at = (int(entry[key]) for key in ("play", "drawing", "time_us"))
        ensure(at > last and (n, drawing) not in stamps, "Repeated or unordered trigger")
        last = at
        if drawing == 10:
            ensure(n == next_play, "Unordered Saved start")
            next_play += 1
        else:
            ensure(drawing == 11 and n >= 0 and n == next_play - 1, "Unpaired trigger")
        stamps[n, drawing] = at
    ensure(next_play == plays + 1, "Missing Saved start")
    for row in rows:
        n, ten, eleven = (int(row[key]) for key in ("play", "ten_us", "eleven_us"))
        ensure((ten, eleven) == (stamps.get((n, 10)), stamps.get((n, 11))) and 0 < eleven - ten < 230_000,
               f"Missing or late trigger at play {n}")


def placements(root, plays, required):
    """Relate the third client's Linux clock to the actual Saved requests."""
    ensure((root / "control-exit.txt").read_text().strip() == "0", "Overlay process failed")
    plan = tuple(map(int, (root / "injections.txt").read_text().split()))
    ensure(plan == (plays + 1, *required), "Changed negative control schedule")
    folder = root / "192"

    def clock(name):
        return x11_motion.Calibration(replay.read_log(folder / name, "begin_us,unix_us,end_us"))

    app, display = clock("app-clock.csv"), clock("x11-clock.csv")
    clips = {}
    for entry in table(root / "submissions.csv"):
        if entry["dpi"] == "192" and entry["clip"] == "Saved":
            clips[int(entry["play"])] = (int(entry["request_us"]), int(entry["stop_us"]))
    rows = replay.read_log(root / "injections.csv", FIELDS)
    ensure(tuple(int(r["play"]) for r in rows) == required, "Wrong, duplicated or skipped covered play")
    if "overlay_triggers" in load(root / "transport.json") or (root / "triggers.csv").exists():
        triggers(root, plays, rows)
    intervals = {"x11": {}, "gdi": {}}
    for r in rows:
        n, ten, eleven, before, mapped, closing, closed = (int(r[k]) for k in FIELDS.split(","))
        ensure(ten < eleven < before <= mapped < closing <= closed and closing - mapped >= 100_000,
               "Inconsistent overlay interval")
        stamps = (before, mapped, closing, closed)
        aligned = tuple(app.translate(display.translate(t), reverse=True) for t in stamps)
        start, end = clips[n]
        ensure(start <= aligned[0] < aligned[-1] <= end, "Overlay outside requested Saved clip")
        intervals["x11"][n] = stamps
        intervals["gdi"][n] = aligned
    return intervals


def account(rows, intervals, patterns, opaque):
    """Require an entire observation during each exposure. Allow reads that cross its edges."""
    entries = {str(n): dict(found=0, inside=0) for n in intervals}
    matched = set()
    for begin, end, mask in rows:
        hits = [n for n, (first, _, _, last) in intervals.items() if begin <= last and end >= first]
        ensure(len(hits) == 1, f"Unexpected failed observation at {begin}–{end} microseconds")
        n, = hits
        if mask not in matched:
            ensure(tuple(timed_points.decode(mask, opaque)) in patterns,
                   f"Unexpected point pattern at {begin}–{end} microseconds on play {n}")
            matched.add(mask)
        key = entries[str(n)]
        key["found"] += 1
        _, mapped, closing, _ = intervals[n]
        key["inside"] += int(mapped <= begin and end <= closing)
    for n, item in entries.items():
        ensure(item["found"], f"Missed controlled failure on Saved play {n}")
        ensure(item["inside"], f"No complete read inside the exposure on Saved play {n}")
    return entries


def require_detection(rows, intervals, counts):
    """Every full read during a planted fault must fail, including repeated reads."""
    spans = sorted((mapped, closing, str(n)) for n, (_, mapped, closing, _) in intervals.items())
    starts = [start for start, _, _ in spans]
    observations = {key: 0 for key in counts}
    for row in rows:
        if row.get("dpi", "192") != "192":
            continue
        index = bisect_right(starts, int(row["begin_us"])) - 1
        if index >= 0 and int(row["end_us"]) <= spans[index][1]:
            key = spans[index][2]
            ensure(row["drawing"] == "-1", f"Accepted a planted fault on Saved play {key}")
            observations[key] += 1
    ensure(observations == {key: value["inside"] for key, value in counts.items()},
           "Not all complete readings match the injected fault")


def check(root, report, plays):
    config = report["configuration"]
    transport = config["transport"]
    ensure(transport in ("shared", "copied") and report.get("negative_control") and
           not report["passed"] and report["process_status"] == [0, 1],
           "The app must exit normally and the independent screen reader must fail")
    digest = config.get("overlay_sha256", "")
    ensure(len(digest) == 64 and all(c in "0123456789abcdef" for c in digest), "Missing overlay identity")
    selected = tuple(n for n in incident.AFFECTED if n <= plays)
    intervals = placements(root, plays, selected)
    art = (root / "192/reference.bgra").read_bytes()
    one_level = "overlay_kind" in config
    markers = [line for line in (root / "control.log").read_text().splitlines() if line.startswith("one-level=")]
    ensure((config.get("overlay_kind") == "one-level" and markers == ["one-level=196,282,blue"])
           if one_level else not markers, "Wrong one-level overlay recording")
    patterns = expected(art, transport, config.get("rgb_tolerance", 3), one_level)
    result = dict(screen_passed=False, plays=plays, covered=list(selected),
                  transport=transport, artwork_sha256=sha256(art).hexdigest(),
                  runner=report["runner_sha256"], reader=config["reader_sha256"],
                  overlay=digest, observers={})
    if one_level:
        result["overlay_kind"] = "one-level"
    for reader in ("gdi", "x11"):
        ensure(report[reader]["96"]["unknown_including_warmup"] == 0,
               "Unexpected failure on the unobstructed scale")
        data = report[reader]["192"]
        path = root / "192" / f"{reader}-masks.csv"
        with path.open("rb") as raw:
            ensure(raw.readline() == timed_points.HEADER, "Expected timed probe records")
            rows = ((int(a), int(b), mask) for a, b, mask in
                    (line.rstrip(b"\n").split(b",") for line in raw))
            counts = account(rows, intervals[reader], patterns, data["opaque_probes"])
        samples = root / ("samples.csv" if reader == "gdi" else "192/x11.csv")
        with samples.open(encoding="utf-8-sig", newline="") as stream:
            require_detection(csv.DictReader(stream, strict=True), intervals[reader], counts)
        total = sum(c["found"] for c in counts.values())
        ensure(total == data["point_maps"]["maps"] == data["unknown_including_warmup"],
               "Unaccounted failed observations")
        result["observers"][reader] = dict(reads=total, by_play=counts)
    return result


def run(root, start, transport, plays, one_level=False):
    if start:
        ensure(transport in ("shared", "copied"), "Select a display path")
        replay.wine(root, transport, False, plays=plays,
                    overlays=tuple(n for n in incident.AFFECTED if n <= plays), one_level=one_level)
    recorded = x11_motion.audit(root, plays)
    if start:
        replay.evidence(root / "dual-presentation.json", recorded)
    else:
        ensure(recorded == load(root / "dual-presentation.json"), "Changed reader evidence")
    result = check(root, recorded, plays)
    ensure(one_level == ("overlay_kind" in result), "Expected a different type of planted fault")
    if start:
        replay.evidence(root / "control-report.json", result)
    else:
        ensure(result == load(root / "control-report.json"), "Changed control summary")
    for reader, data in result["observers"].items():
        print(reader, "correctly rejected", data["reads"], "reads on", len(data["by_play"]), "covered plays")
    print("Negative control only. Screen verdict failed as required.")
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--wine", action="store_true", help="Record a new isolated control")
    mode.add_argument("--audit", action="store_true", help="Recalculate an existing control")
    parser.add_argument("--transport", choices=["shared", "copied"], help="Required with --wine")
    parser.add_argument("--plays", type=int, default=100, help="Shorter trials cover a subset of the 37 plays")
    parser.add_argument("--one-level", action="store_true", help="Change one color channel by one at a single point")
    args = parser.parse_args()
    run(args.folder.resolve(), args.wine, args.transport, args.plays, args.one_level)
