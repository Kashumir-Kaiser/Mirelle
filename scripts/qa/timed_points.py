"""Audit every unrecognized reading during timed B06 playback.

Each opaque point has one bit per matching drawing. The closing hold (17)
shares bit 0. Bit 19 alone marks unmatched black. Zero means no match.
The recordings contain no screen colors. Order is left to right, top to
bottom over the opaque points in the synthetic artwork for this scale.
"""
from hashlib import sha256
import re

from summarize import ensure

FORMAT = "opaque-mask-v1"
HEADER = b"begin_us,end_us,runs\n"
BLACK = 1 << 19
ART = (BLACK - 1) ^ (1 << 17)
RUN = re.compile(rb"([1-9][0-9]{0,5}):(0|[1-9a-f][0-9a-f]{0,4});")


def decode(row, opaque):
    """Expand bounded, canonical runs. A known full drawing cannot be a failure."""
    ensure(0 < opaque <= 384**2 and 0 < len(row) <= 8 * opaque, "Invalid timed map length")
    values = []
    at, common = 0, ART
    while at < len(row):
        item = RUN.match(row, at)
        ensure(item, "Malformed timed map run")
        size, mask = int(item[1]), int(item[2], 16)
        ensure(mask == BLACK or not mask & ~ART, "Invalid drawing mask")
        ensure(not values or values[-1] != mask, "Unmerged runs in timed map")
        ensure(len(values) + size <= opaque, "Too many opaque points")
        values.extend([mask] * size)
        common &= mask
        at = item.end()
    ensure(len(values) == opaque, "Truncated timed map")
    ensure(not common, "Timed map matches a complete drawing")
    return values


def check_art(values, points, tolerance=3):
    """Check IDs against the known art without reconstructing any desktop colors."""
    import numpy as np
    indices = np.asarray(values, dtype=np.uint32)
    selected = (indices[None, :] & (1 << np.arange(19)[:, None])) != 0
    known = (indices & ART) != 0
    # Any matching channels must share a nonempty tolerance interval.
    low = np.maximum(np.where(selected[..., None], points - tolerance, 0).max(axis=0), 0)
    high = np.minimum(np.where(selected[..., None], points + tolerance, 255).min(axis=0), 255)
    ensure(np.all(low <= high), "Drawing matches incompatible with the reference artwork")
    # Every reference covering the entire interval must have its bit set.
    required = np.all((points - tolerance <= low) & (points + tolerance >= high), axis=2)
    required[17] = False
    ensure(not np.any(required & ~selected & known), "Missing mandatory drawing matches")
    ensure(not np.any(np.all(points <= tolerance, axis=2) & (indices == BLACK)),
           "A matching black point was marked unmatched")


def neighbors(values, previous, following):
    a, b = (1 << tag if tag >= 0 else 0 for tag in (previous, following))
    counts = [0] * 4
    for mask in values:
        counts[bool(mask & a) + 2 * bool(mask & b)] += 1
    return tuple(counts)


def audit(folder, reader, opaque, failures):
    """Use raw observer clocks. A missing, duplicate or unmatched map is fatal."""
    ensure(reader in ("gdi", "x11"), "Unknown reader")
    tolerance = 0 if (folder.parent / "rgb-tolerance.txt").is_file() else 3
    path = folder / f"{reader}-masks.csv"
    ensure(path.is_file() and path.stat().st_size <= len(HEADER) + 16 * 1024**2,
           "Missing or oversized timed map file")
    points = None
    reference = folder / "reference.bgra"
    if failures and reference.exists():
        import numpy as np
        side = 2 * int(folder.name)
        art = np.frombuffer(reference.read_bytes(), np.uint8).reshape(19, side**2, 4)
        points = art[:, art[0, :, 3] == 255, :3].astype(np.int16)
        ensure(points.shape == (19, opaque, 3), "Reference point count mismatch")
    digest = sha256(HEADER)
    checked = set()
    report = dict(maps=len(failures), black_points=0, other_unmatched_points=0)
    with path.open("rb") as source:
        ensure(source.readline(128) == HEADER, "Invalid timed map header")
        for begin, end, expected in failures:
            row = source.readline(8 * opaque + 64)
            prefix = f"{begin},{end},".encode("ascii")
            ensure(row.startswith(prefix) and row.endswith(b"\n"), "Missing or mistimed point map")
            digest.update(row)
            payload = row[len(prefix):-1]
            masks = decode(payload, opaque)
            # Consecutive failed reads may have identical point masks. The
            # clock and neighboring counts must still match each record.
            if points is not None and payload not in checked:
                check_art(masks, points, tolerance)
                checked.add(payload)
            black, other = masks.count(BLACK), masks.count(0)
            if reader == "gdi":
                previous, following, *counts = expected
                ensure(neighbors(masks, previous, following) == tuple(counts),
                       "GDI point map disagrees with neighboring drawing counts")
            else:
                ensure((black, black + other) == expected, "X11 mismatch counts disagree with map")
            report["black_points"] += black
            report["other_unmatched_points"] += other
        ensure(not source.read(1), "Unexpected additional timed point maps")
    return dict(report, sha256=digest.hexdigest())
