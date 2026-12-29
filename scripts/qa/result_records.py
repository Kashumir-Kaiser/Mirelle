"""Audit the Saved result window without launching the app or reading a desktop."""
from hashlib import sha256
from itertools import groupby
import json
import re

from hover_records import OPAQUE
from incident import AFFECTED
from notice_records import event_times, regions
from summarize import ensure, stats, table
from wine import check_exit

FRAMES = [10, 11, 12, 13, 14, 15, 16, 0]
CASE = "win::app::tests::animation::result_window::b06_saved_result_window"


def runner_exit(log, source, lane):
    """Require this test to have run once, including its teardown."""
    check_exit(log, source)
    # Xlib may write this diagnostic to stderr between libtest's
    # case name and its "ok". Only this lane disables the extension.
    warning = rb'Xlib:  extension "MIT-SHM" missing on display ":[0-9]+"\.\r?\n'
    if lane == "copied":
        log = re.sub(warning, b"", log)
    else:
        ensure(b'"MIT-SHM" missing' not in log, "Shared display disabled")
    lines = log.splitlines()
    outputs = [line for line in lines if line.startswith(b"test result:")]
    tests = [line for line in lines if line.startswith(b"test ") and not line.startswith(b"test result:")]
    ensure(lines.count(b"running 1 test") == 1 and tests == [b"test " + CASE.encode() + b" ... ok"]
           and len(outputs) == 1 and re.fullmatch(
               rb"test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; \d+ filtered out; finished in \d+\.\d+s",
               outputs[0]) and lines.index(b"running 1 test") < lines.index(tests[0]) < lines.index(outputs[0]),
           "Missing or unsuccessful result-window test")


def same_sequence(actual, expected, source):
    for i, (a, b) in enumerate(zip(actual, expected)):
        if a != b:
            raise ValueError(f"{source} change {i}, expected {b}, saw {a}")
    ensure(len(actual) == len(expected), f"{source} has {len(actual)} changes, expected {len(expected)}")


def completions(rows, dpi, plays):
    ensure(len(rows) == 8 * plays, "Missing or extra result window updates")
    previous = -1
    for play in range(plays):
        section = rows[play * 8:play * 8 + 8]
        same_sequence([int(row["frame"]) for row in section], FRAMES, f"Result window play {play}")
        revision = int(section[0]["revision"])
        ensure(revision > previous, "Reused draft")
        previous = revision
        last, checks = -1, 0
        for r in section:
            ensure([int(r[key]) for key in ("dpi", "play", "job", "revision")] ==
                   [dpi, play, play + 2, revision], "Mismatched job or result window")
            elapsed, count = int(r["elapsed_us"]), int(r["focus_checks"])
            ensure(last < elapsed < 5_000_000 and checks < count, "Lost progress checking Done")
            last, checks = elapsed, count


def observed(polls, events, plays):
    expected = [0] + [9, *FRAMES] * plays
    ensure(polls and events, "Incomplete recording")
    for name, records in (("screen", polls), ("redraw", events)):
        for i, row in enumerate(records):
            ensure(int(row["black"]) == int(row["unmatched"]) == 0 and int(row["frame"]) >= 0,
                   f"Damaged {name} at CSV line {i + 2}")
    runs = [(n, list(group)) for n, group in groupby(polls, lambda r: int(r["frame"]))]
    same_sequence([item for item, group in runs], expected, "Polling")
    same_sequence([int(row["frame"]) for row in events], expected, "Server")
    ensure(int(events[0]["parts"]) > 1, "Missing initial window damage")
    first_visible = []
    affected = []
    previous = None
    last_read = -1
    for i, (notice, (pose, reads)) in enumerate(zip(events, runs, strict=True)):
        sent, received, end = event_times(notice)
        if i:
            ensure(previous[0] <= sent and previous[2] <= received, "Out-of-order server time")
        previous = sent, received, end
        following = event_times(events[i + 1])[0] if i + 1 < len(events) else None
        for read in reads:
            start, stop = int(read["start_us"]), int(read["end_us"])
            ensure(last_read <= start <= stop and (not i or sent <= stop + 1000) and
                   (following is None or start < following + 1000), "Read outside its server interval")
            last_read = stop
        if pose == 12:
            play = (i - 1) // 9
            prior = runs[i - 1][1]
            last11, first12 = int(prior[-1]["end_us"]), int(reads[0]["end_us"])
            ensure(last11 < first12, "No ordered transition")
            if play in AFFECTED:
                affected.append(dict(play=play, reads_11=len(prior), reads_12=len(reads),
                                     last_11_us=last11, first_12_us=first12,
                                     server_11_us=event_times(events[i-1])[0], server_12_us=sent))
            if play:
                first_visible.append((sent - event_times(events[i-1])[0]) / 1000)
    ensure([p["play"] for p in affected] == [n for n in AFFECTED if n < plays], "Missing original plays")
    return dict(plays=plays, reads=len(polls), changes=len(events) - 1,
                fewest_reads=min(len(rows) for _, rows in runs[1:]), affected=affected,
                drawing_11_ms=stats(first_visible) if first_visible else None)


def audit(folder, reference):
    import numpy as np
    info = json.loads((folder / "identity.json").read_bytes())
    dpi, count, lane = (info[key] for key in ("dpi", "plays", "transport"))
    ensure(dpi in OPAQUE and lane in ("shared", "copied") and 1 <= count <= 101 and
           (folder / "count.txt").read_text().strip() == str(count), "Invalid result window settings")
    for key in ("reader", "watch", "notice", "reference"):
        ensure(len(info[key]) == 64 and set(info[key]) <= set("0123456789abcdef"), "Invalid digest")
    ensure((folder / "exits.json").read_text().strip() == "[0, 0, 0]", "Screen test did not exit cleanly")
    runner_exit((folder / "wine.log").read_bytes(), folder, lane)
    ensure(info.get("capture") == "bounded-64", "Missing screen queue evidence")
    for marker in ("waiting", "ready", "notifying", "begin", "complete", "done", "release"):
        ensure((folder / marker).is_file(), f"Missing result-window handshake {marker}")
    side = 2 * dpi
    ensure((folder / "area.txt").read_text().split() == list(map(str, (dpi // 8, 800 - dpi // 8 - side, side))),
           "Wrong window position")
    data = reference.read_bytes()
    ensure(sha256(data).hexdigest() == info["reference"] and len(data) == 19 * side * side * 4 and
           data[3:side*side*4:4].count(255) == OPAQUE[dpi], "Wrong reference drawings")
    image = np.frombuffer(data, dtype="<u4").reshape(19, side, side)
    completions(table(folder / "result.csv"), dpi, count)
    polls, changes = table(folder / "reads.csv"), table(folder / "updates.csv")
    mode = f"MIT-SHM={int(lane == 'shared')}"
    ensure((folder / "observer.txt").read_text().splitlines() ==
           [mode, f"Exact RGB {OPAQUE[dpi]}", f"{len(polls)} reads, 0 unidentified"] and
           (folder / "notice.txt").read_text().splitlines() == [mode, f"{len(changes)} damage groups"],
           "Missing observer or incorrect server settings")
    for name in ("errors.csv", "event-errors.csv"):
        ensure((folder / name).read_text() == "begin_us,end_us,runs\n", f"Unexpected damage in {name}")
    report = observed(polls, changes, count)
    parts = table(folder / "rectangles.csv")
    regions(changes, parts, image)
    import read_queue
    return dict(report, rectangles=len(parts), **read_queue.audit(folder, info, polls))
