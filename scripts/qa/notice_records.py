"""Validate XDamage notifications and their independent exact RGB observations.

A polling client cannot recover the history of a display while blocked in
one read. The X server can still queue an update for each dirty rectangle.
The first notification describes the existing shaped window. Require one
separate update and a matching image per subsequent change.
"""
from summarize import ensure, table


def event_times(row):
    received, end = int(row["received_us"]), int(row["end_us"])
    server = int(row["server_ms"])
    ensure(0 <= received <= end and 0 <= server < 2**32, "Bad server timestamps")
    # Time in Xvfb is monotonic milliseconds modulo 2^32. Resolve rollover
    # using the receipt time of this event, never a later drawing's time.
    delta = (received // 1000 - server + 2**31) % 2**32 - 2**31
    ensure(-1 <= delta <= 3000, "Server clock mismatch or delayed notification")
    return (received // 1000 - delta) * 1000, received, end


def updates(folder, actions, dpi, transport, reduced, quick=None):
    rows = table(folder / "updates.csv")
    ensure((folder / "notice.txt").read_text().splitlines() ==
           [f"MIT-SHM={int(transport == 'shared')}", f"{len(rows)} damage groups"] and
           (folder / "notice-exit.txt").read_text() == "0" and
           (folder / "event-errors.csv").read_text() == "begin_us,end_us,runs\n" and
           rows and len(actions) > 0, "Incomplete window update trace")
    ensure(all(int(r["black"]) == int(r["unmatched"]) == 0 for r in rows),
           "Unrecognized event image")
    first = rows[0]
    ensure(int(first["frame"]) == 0 and int(first["parts"]) > 1 and
           event_times(first)[2] < int(actions[0]["begin_us"]), "Missing baseline")
    previous = event_times(first)
    index = 1
    for i, action in enumerate(actions):
        begin, cancel, settled = (int(action[k]) for k in ("begin_us", "cancel_us", "settled_us"))
        expected = [2, 0] if reduced else ([1, 0] if i == quick else [1, 2, 0])
        ensure(int(action["play"]) == i and begin < cancel < settled, "Malformed OLE record")
        for pose in expected:
            ensure(index < len(rows), f"No update for drag {i}")
            row = rows[index]
            sent, receipt, end = event_times(row)
            x, y, w, h = (int(row[k]) for k in ("left", "top", "width", "height"))
            ensure(int(row["parts"]) == 1 and 0 < w <= dpi * 2 and 0 < h <= dpi * 2 and
                   0 <= x <= dpi * 2 - w and 0 <= y <= dpi * 2 - h, "Wrong update rectangle")
            ensure(int(row["frame"]) == pose and previous[0] <= sent and previous[2] <= receipt and
                   begin < sent + 1000 and end < (cancel if pose else settled),
                   f"Unexpected or late change in drag {i}, expected {pose} got {row['frame']}")
            previous = sent, receipt, end
            index += 1
    ensure(index == len(rows), "Unexpected redraw after cancellation")
    return len(rows) - 1


def regions(events, parts, image):
    """Check the union of all XDamage parts against every changed pixel."""
    import numpy as np
    side = image.shape[1]
    pos = 0
    required = {}
    for index, row in enumerate(events):
        total = int(row["parts"])
        ensure(1 <= total <= side * side and pos + total <= len(parts), "Missing redraw rectangle")
        coverage = np.zeros((side, side), dtype=bool)
        for number, part in enumerate(parts[pos:pos+total], 1):
            ensure([int(part[k]) for k in ("update", "part", "more", "server_ms")] ==
                   [index, number, int(number < total), int(row["server_ms"])], "Redraw grouped incorrectly")
            x, y, w, h = (int(part[key]) for key in ("left", "top", "width", "height"))
            ensure(0 <= x < x+w <= side and 0 <= y < y+h <= side, "Rectangle outside window")
            coverage[y:y+h, x:x+w] = True
        pos += total
        ensure(all(parts[pos-1][k] == row[k] for k in ("left", "top", "width", "height")),
               "Different ending rectangle")
        before = int(events[index - 1]["frame"]) if index else None
        after = int(row["frame"])
        ensure(0 <= after <= 18, "Unidentified server drawing")
        key = before, after
        if key not in required:
            required[key] = (image[after] >> 24 == 255 if before is None else image[before] != image[after])
        missing = int(np.count_nonzero(required[key] & ~coverage))
        ensure(not missing, f"Redraw {index} ({before} to {after}) did not cover {missing} pixels")
    ensure(len(parts) == pos, "Unexpected rectangle after the last update")
