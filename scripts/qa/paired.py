"""B13 paired 12 MP JPEG crop benchmark. Both paths decode source and candidate."""
import argparse
import csv
import json
import os
from pathlib import Path
import random
import shutil
import subprocess as sp

from measure import ROOT, digest
from summarize import ensure, paired, stats

POSITIONS = ((1372, 1872), (0, 0), (2744, 3744), (1301, 1999), (5, 3721), (2719, 19))


def order(session, runs):
    """Regenerate the complete seeded schedule, including the warm-up."""
    rng = random.Random(40 + session)
    queued = []
    for i in range(runs + 1):
        if not queued:
            queued = list(POSITIONS)
            rng.shuffle(queued)
        x, y = queued.pop() if i else POSITIONS[0]
        yield rng.choice(["full", "window"]), x, y


def window_bytes(x, y):
    """The fixture stores a clockwise-rotated 4000 × 3000 JPEG with EXIF orientation 6."""
    def span(start, limit):
        # One spare block around the crop, rounded outwards, then clipped.
        left = max(0, (start // 32 - 1) * 32)
        right = min(limit, ((start + 255) // 32 + 2) * 32)
        return right - left

    return span(y, 4000) * span(3000 - 256 - x, 3000) * 3


def session_result(folder, session, runs):
    schedule = list(order(session, runs))
    expected = "".join(f"{name} {x} {y}\n" for name, x, y in schedule)
    ensure((folder / "order.txt").read_text(encoding="ascii") == expected, "Wrong seeded crop schedule")
    with (folder / "paired.csv").open(encoding="ascii", newline="") as log:
        records = csv.DictReader(log)
        fields = "iteration,x,y,first,full_us,window_us,full_surface_bytes,window_surface_bytes,pair_bytes".split(",")
        threaded = records.fieldnames == fields + ["window_threads"]
        ensure(threaded or records.fieldnames == fields, "Invalid JPEG trial schema")
        rows = list(records)
    ensure(len(rows) == len(schedule), "Missing or repeated crop trial")
    for k, ((name, x, y), row) in enumerate(zip(schedule, rows, strict=True)):
        ensure(None not in row and None not in row.values(), "Missing or extra field in crop trial")
        if threaded:
            ensure(row["window_threads"] in ("1", "2"), "Invalid decoder thread count")
        ensure((row["first"], int(row["x"]), int(row["y"]), int(row["iteration"])) == (name, x, y, k),
               "Out-of-order JPEG comparison")
        ensure(min(int(row["full_us"]), int(row["window_us"])) > 0, "Invalid crop duration")
        ensure(int(row["pair_bytes"]) == 256 * 256 * 8 and int(row["full_surface_bytes"]) == 36_000_000
               and int(row["window_surface_bytes"]) == window_bytes(x, y), "Incorrect JPEG surface size")
    a, b = ([int(r[key])/1000 for r in rows[1:]] for key in ("full_us", "window_us"))
    result = {"session": session, "seed": 40 + session, "runs": runs,
              "full_ms": stats(a), "window_ms": stats(b), "window_change": paired(a, b),
              "max_full_surface_bytes": max(int(r["full_surface_bytes"]) for r in rows),
              "max_window_surface_bytes": max(int(r["window_surface_bytes"]) for r in rows)}
    if threaded:
        result["decoder_threads"] = {
            "warmup": int(rows[0]["window_threads"]),
            "single": sum(r["window_threads"] == "1" for r in rows[1:]),
            "two": sum(r["window_threads"] == "2" for r in rows[1:]),
        }
    # The standard 30-pair trial has just five samples at each location.
    # Report location percentiles only when each has at least 20 samples.
    if runs >= len(POSITIONS) * 20:
        result["by_position"] = by_position(rows[1:])
    return result


def by_position(measured):
    groups = {location: [] for location in POSITIONS}
    for row in measured:
        location = int(row["x"]), int(row["y"])
        ensure(location in groups and int(row["iteration"]) > 0, "Unexpected crop or warm-up")
        groups[location].append(int(row["window_us"]) / 1000)
    sizes = [len(group) for group in groups.values()]
    ensure(min(sizes) >= 20 and max(sizes) - min(sizes) <= 1, "Insufficient or unbalanced crop samples")
    return {f"{x},{y}": dict(stats(samples), over_250=sum(t > 250 for t in samples))
            for (x, y), samples in groups.items()}


def measure(corpus, out, sessions, runs):
    if not __debug__ or sessions < 1 or runs < 1:
        raise ValueError("Require assertions, at least one session and one run")
    info = json.loads((corpus / "corpus.json").read_text(encoding="utf-8"))["large.jpg"]
    image = corpus / "large.jpg"
    assert digest(image) == info["sha256"]
    out.mkdir(parents=True)
    observations = []
    for index in range(sessions):
        folder = out / f"session-{index + 1}"
        folder.mkdir()
        schedule = order(index + 1, runs)
        (folder / "order.txt").write_text("".join(f"{name} {x} {y}\n" for name, x, y in schedule), encoding="ascii")
        test_image = folder / "large.jpg"
        shutil.copyfile(image, test_image)
        try:
            sp.run(["cargo", "test", "--release", "--locked", "-p", "mirelle-worker", "--bin", "mirelle-worker",
                    "--", "--ignored", "b13_paired_decoder", "--test-threads=1"], check=True, cwd=ROOT,
                   env=dict(os.environ, MIRELLE_PAIRED_ROOT=str(folder.resolve())))
        finally:
            test_image.unlink()
        sample = session_result(folder, index + 1, runs)
        ensure("decoder_threads" in sample, "Missing decoder thread measurements")
        observations.append(sample)
    result = {"lane": "WIC" if os.name == "nt" else "libjpeg-turbo", "sha256": info["sha256"],
              "compiler": sp.check_output(["rustc", "-V"], text=True).strip(), "sessions": observations}
    (out / "summary.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("corpus", type=Path)
    ap.add_argument("out", type=Path)
    ap.add_argument("--sessions", type=int, default=3)
    ap.add_argument("--runs", type=int, default=30)
    args = ap.parse_args()
    from benchmark import exclusive_trial
    with exclusive_trial():
        measure(args.corpus, args.out, args.sessions, args.runs)

