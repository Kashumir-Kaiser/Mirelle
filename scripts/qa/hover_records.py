"""Recheck complete OLE drag sessions without Wine or a desktop."""
from bisect import bisect_left
import json
from itertools import groupby

from summarize import ensure, table
from wine import check_exit

OPAQUE = {96: 13483, 120: 21059, 144: 30326, 168: 41281, 192: 54675}
STATES = {"initial": "default", "reduced": "010101", "restored": "010100"}


def sequence(values):
    return [drawing for drawing, _ in groupby(values)]


def check_intervals(records, actions, reduced):
    """Account for all reads, including those that straddle an action boundary."""
    ensure(records and actions, "Empty drag or observation log")
    starts = [int(r["start_us"]) for r in records]
    ends = [int(r["end_us"]) for r in records]
    frames = [int(r["frame"]) for r in records]
    ensure(all(int(r["black"]) == int(r["unmatched"]) == 0 for r in records),
           "Partial drawing on drag")
    ensure(all(a <= b for a, b in zip(starts, ends)) and
           all(a <= b for a, b in zip(ends, starts[1:])), "Invalid read order")
    poses = [2] if reduced else [1, 2]
    previous = 0
    smallest = len(records)
    for play, item in enumerate(actions):
        begin, returned, until = (int(item[key]) for key in ("begin_us", "cancel_us", "settled_us"))
        ensure(int(item["play"]) == play and previous < begin < returned < until
               and until - returned >= 140000, "Overlapping or abbreviated drags")
        # Require at least one complete baseline reading, each target drawing
        # while OLE is active, and the reading pose after leaving the target.
        first = bisect_left(starts, begin)
        stop = bisect_left(starts, until)
        baseline = bisect_left(ends, begin) - 1
        ensure(baseline >= 0 and starts[baseline] >= previous and frames[baseline] == 0,
               f"Missing baseline before drag {play}")
        samples = [(frames[i], starts[i], ends[i]) for i in range(first, stop)]
        active = [f for f, _, end in samples if end < returned and f != 0]
        ensure(sequence(active) == poses, f"Missing active drawing in drag {play}")
        after = [f for f, start, end in samples if start >= returned and end < until]
        ensure(after and after[-1] == 0, f"Reading pose did not return after drag {play}")
        smallest = min(smallest, *(active.count(f) for f in poses))
        previous = returned
    ensure(starts[-1] >= previous and sequence(frames) == [0] + (poses + [0]) * len(actions),
           "Extra drawing or stale timer outside drag interval")
    return dict(plays=len(actions), screen_reads=len(records), changes=(len(poses) + 1) * len(actions),
                fewest_active_reads=smallest)


def audit_batch(folder, expected, info, *, polling_only=False):
    mode = folder.name
    ensure((folder / "preferences.txt").read_text() == STATES[mode], "Motion preference changed")
    client = (folder / "client.txt").read_text().splitlines()
    ensure(len(client) == 2 * expected + 1 and client[0] == "Motion 1 1",
           "Incomplete drag sequence or OS animations disabled")
    ensure(json.loads((folder / "return.json").read_text()) == dict(client=0, observer=0),
           "Unsuccessful client or reader")
    actions = table(folder / "actions.csv")
    ensure(len(actions) == expected, "Wrong drag count")
    for i in range(expected):
        ensure(client[2 * i + 1] == f"Ready {i}", "Missing drag start")
        row = client[2 * i + 2].split()
        ensure(len(row) == 8 and row[:4] == ["Play", str(i), "40101", "0"] and
               int(row[4]) >= int(row[5]) > 0 and int(row[7]) - int(row[6]) >= 320,
               "OLE did not enter, stay and cancel")
    reads = table(folder / "reads.csv")
    cfg = (folder / "observer.txt").read_text().splitlines()
    shared = int(info["transport"] == "shared")
    ensure(cfg == [f"MIT-SHM={shared}", f"Exact RGB {OPAQUE[info['dpi']]}",
                   f"{len(reads)} reads, 0 unidentified"] and
           (folder / "errors.csv").read_text() == "begin_us,end_us,runs\n",
           "Changed display, incomplete pixel check or unrecognized drawing")
    report = check_intervals(reads, actions, mode == "reduced")
    if "capture" in info or (folder / "processing.csv").exists():
        import read_queue
        report.update(read_queue.audit(folder, info, reads))
        ensure(info["delayed_ms"] in (0, 160), "Unrecognized observer control")
        if info["delayed_ms"] and mode != "reduced":
            read_queue.stall(folder, reads, info["delayed_ms"])
    if not polling_only:
        from notice_records import updates
        report["server_updates"] = updates(folder, actions, info["dpi"], info["transport"], mode == "reduced")
        ensure(report["changes"] == report["server_updates"], "Different polling and server change counts")
    return report


def check_regions(folder, info, references):
    """Require the union of XDamage rectangles to cover every changed pixel."""
    from hashlib import sha256
    import numpy as np
    from notice_records import regions
    dpi = info["dpi"]
    side = dpi * 2
    data = (references / str(dpi) / "reference.bgra").read_bytes()
    ensure(len(data) == 19 * side * side * 4 and sha256(data).hexdigest() == info["reference"]
           and data[3:side*side*4:4].count(255) == OPAQUE[dpi], "Incorrect hover reference")
    atlas = np.frombuffer(data, dtype="<u4").reshape(19, side, side)
    for mode in STATES:
        trial = folder / mode
        regions(table(trial / "updates.csv"), table(trial / "rectangles.csv"), atlas)


def audit(folder, *, polling_only=False, references=None):
    info = json.loads((folder / "identity.json").read_text())
    ensure(polling_only is ("notice" not in info), "Missing or unexpected event observer")
    ensure(info["dpi"] in OPAQUE and info["transport"] in ("shared", "copied") and
           1 <= info["plays"] <= 101, "Invalid drag configuration")
    ensure((folder / "app-exits.txt").read_text().splitlines() ==
           [mode + " 0" for mode in STATES], "One or more failed application exits")
    check_exit((folder / "wine.log").read_bytes(), "OLE hover")
    if references is not None:
        ensure(not polling_only and info.get("capture") == "bounded-64", "Incomplete recording for region checks")
        check_regions(folder, info, references)
    return {mode: audit_batch(folder / mode, info["plays"] if mode == "initial" else 4, info,
                              polling_only=polling_only) for mode in STATES}
