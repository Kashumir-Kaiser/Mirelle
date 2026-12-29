"""Validate the opaque-point classifications for failed Saved pair readings.

The source is an existing classification, never a retry or a screenshot.
Each row represents the same timestamp interval as its failed reader row.
Only the synthetic artwork supplies pixel locations and reference colors.
"""
import csv
from hashlib import sha256
import re

from summarize import ensure

FORMAT = "ABCKX-1"
RUN = re.compile(r"([ABCKX])([1-9][0-9]{0,5})")


def decode(runs, size):
    """Expand only canonical spans within the number of opaque points."""
    ensure(isinstance(runs, str) and 0 < len(runs) <= size * 2, "Invalid point map length")
    result = bytearray()
    offset = 0
    while offset < len(runs):
        match = RUN.match(runs, offset)
        ensure(match, "Invalid point map code")
        code, length = ord(match[1]), int(match[2])
        ensure(not result or code != result[-1], "Unmerged point map span")
        ensure(len(result) + length <= size, "Point map exceeds the artwork")
        result.extend(bytes([code]) * length)
        offset = match.end()
    ensure(len(result) == size, "Truncated point map")
    return bytes(result)


def failures(path, rows, references, tolerance=3):
    """A and B match only 11 or 12. C matches both. K and X match neither."""
    import numpy as np

    ensure(references.ndim == 3 and references.shape[0] == 2 and references.shape[2] == 3,
           "Expected two opaque reference arrays")
    a, b = references.astype(np.int16)
    distance = np.abs(a - b).max(axis=1)
    cannot_be_black = (a.max(axis=1) <= tolerance) | (b.max(axis=1) <= tolerance)
    expected = (r for r in rows if int(r["drawing"]) == -1)
    with path.open("r", encoding="ascii", newline="") as stream:
        reader = csv.DictReader(stream, strict=True)
        ensure(reader.fieldnames == ["begin_us", "end_us", "runs"], "Wrong point map header")
        for row in expected:
            entry = next(reader, None)
            ensure(entry is not None and None not in entry and
                   all(entry[k] == str(row[k]) for k in ("begin_us", "end_us")),
                   "Missing, reordered or mistimed point map")
            points = decode(entry["runs"], len(distance))
            values = np.frombuffer(points, np.uint8)
            common = values == ord("C")
            only = (values == ord("A")) | (values == ord("B"))
            ensure(not np.any(only & (distance == 0)) and not np.any(common & (distance > 2 * tolerance)) and
                   not np.any((values == ord("K")) & cannot_be_black), "Map contradicts reference colors")
            black = points.count(b"K")
            neither = black + points.count(b"X")
            ensure(black == int(row["black"]) and neither == int(row["neither"]),
                   "Map and reader disagree on unmatched points")
            ensure(neither or (b"A" in points and b"B" in points), "Map describes a complete drawing")
            yield row, points
        ensure(next(reader, None) is None, "Point map has extra readings")


def audit(path, rows, references, tolerance=3):
    count = sum(1 for _ in failures(path, rows, references, tolerance))
    with path.open("rb") as stream:
        digest = sha256()
        for block in iter(lambda: stream.read(1 << 20), b""):
            digest.update(block)
    return {"maps": count, "sha256": digest.hexdigest()}


def split_rows(points, y):
    """Describe separated regions using only points unique to one drawing."""
    import numpy as np

    if b"K" in points or b"X" in points:
        return None
    codes = np.frombuffer(points, dtype=np.uint8)
    regions = []
    for tag, frame in ((ord("A"), 11), (ord("B"), 12)):
        rows = y[codes == tag]
        ensure(len(rows), "Expected two parts of a mixed drawing")
        regions.append([int(rows.min()), int(rows.max()), frame, len(rows)])
    regions.sort()
    return regions if regions[0][1] < regions[1][0] else None


def compare(folders):
    """Prepare an offline comparison from eight independently recorded trials.

    Each display has one deliberate failure followed by three corrected
    recordings. The order within the list is independent of capture time.
    """
    import numpy as np
    import incident
    import replay
    from summarize import load
    from wine import check_exit

    ensure(len(folders) == len({p.resolve() for p in folders}) == 8, "Need eight distinct point recordings")
    reports = []
    for folder in folders:
        check_exit((folder / "runner.log").read_bytes(), folder.name)
        report = replay.audit(folder, native=False)
        ensure(report == load(folder / "replay.json") and report.get("point_format") == FORMAT,
               "Incomplete or inconsistent point evidence")
        reports.append(report)
    for field in ("runner_sha256", "pair_sha256", "opaque"):
        ensure(len({s[field] for s in reports}) == 1, "Mixed test builds or artwork")
    ensure(len({s["configuration"]["reader_sha256"] for s in reports}) == 1, "Different readers")
    for reader in ("gdi", "x11"):
        digests = {sha256((p / "burst" / f"{reader}.csv").read_bytes()).digest() for p in folders}
        ensure(len(digests) == len(reports), "Repeated stress recordings")
    groups = {"shared": incident.compare_transfers(reports[0], reports[1:4]),
              "copied": incident.compare_redraws(reports[4], reports[5:8])}
    reference = np.frombuffer((folders[0] / "reference.bgra").read_bytes(), np.uint8).reshape(2, 384, 384, 4)
    mask = (reference[0, :, :, 3] == 255).ravel()
    rows = np.flatnonzero(mask) // 384
    spans = np.flatnonzero(np.diff(np.r_[False, mask, False])).tolist()
    y, x = np.nonzero(np.any(reference[0] != reference[1], axis=2))
    left, top = max(int(x.min()) - 10, 0), max(int(y.min()) - 10, 0)
    focus = [left, top, min(int(x.max()) + 11, 384) - left, min(int(y.max()) + 11, 384) - top]
    observations = []
    common = {}
    for path, offset in (("shared", 0), ("copied", 4)):
        root = folders[offset]
        black = {"gdi": set(), "x11": set()}
        for scenario in replay.SCENARIOS:
            for reader in ("gdi", "x11"):
                folder = root / scenario
                meta = replay.read_log(folder / (reader + ".csv"), "begin_us,end_us,drawing,black,neither")
                maps = replay.read_log(folder / (reader + "-points.csv"), "begin_us,end_us,runs")
                faults = [(i, row) for i, row in enumerate(meta, 1) if int(row["drawing"]) == -1]
                for (i, row), record in zip(faults, maps, strict=True):
                    ensure(record["begin_us"] == row["begin_us"] and record["end_us"] == row["end_us"],
                           "Wrong point interval in display data")
                    labels = decode(record["runs"], len(rows))
                    if b"K" in labels:
                        black[reader].add(sha256(labels).digest())
                    observations.append(dict(path=path, scenario=scenario, reader=reader, read=i,
                                             begin=int(row["begin_us"]), end=int(row["end_us"]), runs=record["runs"],
                                             split=split_rows(labels, rows)))
        common[path] = len(black["gdi"] & black["x11"])
    expected = sum(group[0][who]["unknown"] for group in groups.values() for who in ("gdi", "x11"))
    ensure(len(observations) == expected, "Not every failed read reached the viewer")
    corrected = sum(run[who]["reads"] for group in groups.values() for run in group[1:] for who in ("gdi", "x11"))
    return dict(runner=reports[0]["runner_sha256"], pair=reports[0]["pair_sha256"],
                reader=reports[0]["configuration"]["reader_sha256"], opaque=int(mask.sum()), spans=spans,
                corrected=corrected, focus=focus, groups=groups, same_black=common, observations=observations)


if __name__ == "__main__":
    import argparse
    from pathlib import Path
    from replay import evidence

    parser = argparse.ArgumentParser(description=__doc__)
    for display in ("shared", "copied"):
        parser.add_argument("--" + display, type=Path, nargs=4, required=True,
                            metavar=("CONTROL", "REPEAT_1", "REPEAT_2", "REPEAT_3"))
    parser.add_argument("--out", type=Path, required=True, help="New JSON evidence file")
    args = parser.parse_args()
    summary = compare(args.shared + args.copied)
    evidence(args.out, summary)
    print("Mapped", len(summary["observations"]), "failed control readings.")
    print("All", summary["corrected"], "readings in six corrected trials matched a complete drawing.")
