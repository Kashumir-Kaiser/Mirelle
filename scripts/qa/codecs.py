"""B10–B12. Paired command-line codec comparisons on the generated corpus.

Use a separate output tree from measure.py. These observations include process
startup and exclude installation, app safety checks, verification and UI latency.
"""
import argparse
import csv
import json
import os
import platform
from pathlib import Path
import random
import subprocess as sp
import tempfile
import time

from PIL import Image

from measure import digest
from verify_workloads import image_pair, verify_pdf


def png_command(path, out, preset):
    return ["oxipng", "-q", "--threads", "1", "-i", "keep", "--nb", "--nc", "--np", "--ng",
            "--force", "-o", str(preset), "--out", str(out), str(path)]


def pdf_command(path, out, mode):
    options = {"standard": [], "level9": ["--compression-level=9"],
               "lossy75": ["--optimize-images", "--jpeg-quality=75"]}
    return ["qpdf", str(path), "--object-streams=generate", "--recompress-flate", *options[mode], str(out)]


def measure_pdf(path, out, mode, seen):
    t = time.perf_counter_ns()
    sp.run(pdf_command(path, out, mode), check=True, capture_output=True, timeout=120)
    ms = (time.perf_counter_ns() - t) / 1e6
    sp.run(["qpdf", "--check", str(out)], check=True, capture_output=True, timeout=120)
    case = mode + "-" + path.stem
    job = {"case": case, "operation": "lossy" if mode == "lossy75" else "structure"}
    scores = []
    verify_pdf(job, [path], [out], scores, seen)
    return ms, scores


def measure_png(path, out, mode, seen):
    t = time.perf_counter_ns()
    sp.run(png_command(path, out, mode), check=True, capture_output=True, timeout=120)
    ms = (time.perf_counter_ns() - t) / 1e6
    # Identity covers all repeated candidates. Decode each distinct byte string.
    key = (path.name, digest(out))
    if key not in seen:
        image_pair(path, out, False)
        seen.add(key)
    return ms, []


def timings(paths, dest, sessions, runs):
    seen = set()
    with (dest / "timings.csv").open("x", encoding="utf8", newline="") as log, \
            (dest / "quality.jsonl").open("x", encoding="utf8") as quality, \
            tempfile.TemporaryDirectory(dir=dest) as tmp:
        writer = csv.writer(log)
        writer.writerow(["session", "iteration", "input", "mode", "ms", "megapixels", "bytes_in", "bytes_out",
                         "smaller", "output_sha256"])
        for n in range(1, sessions + 1):
            rng = random.Random(40 + n)
            for i in range(runs + 1):
                print(f"Session {n} iteration {i}/{runs}", flush=True)
                cases = list(paths)
                rng.shuffle(cases)
                for path in cases:
                    modes = ["standard", "level9", "lossy75"] if path.suffix == ".pdf" else [0, 1, 2]
                    rng.shuffle(modes)
                    pixels = ""
                    fn = measure_pdf
                    if path.suffix == ".png":
                        with Image.open(path) as picture:
                            pixels = picture.width * picture.height / 1e6
                        fn = measure_png
                    for mode in modes:
                        out = Path(tmp) / ("candidate" + path.suffix)
                        ms, scores = fn(path, out, mode, seen)
                        for entry in scores:
                            quality.write(json.dumps(entry) + "\n")
                        a, b = path.stat().st_size, out.stat().st_size
                        writer.writerow([n, i, path.name, mode, round(ms, 5), pixels, a, b, int(b < a), digest(out)])
                        out.unlink()
                        log.flush()


def main(opts):
    if not __debug__:
        raise RuntimeError("Enable Python assertions.")
    assert opts.runs >= 1 and opts.sessions >= 1
    src = opts.corpus.resolve()
    inventory = json.loads((src / "corpus.json").read_text("utf8"))
    dest = opts.out.resolve()
    dest.mkdir(parents=True)
    mode = opts.suite
    sources = []
    if mode in ("pdf", "smoke"):
        sources += [src / (n + ".pdf") for n in ["packet", "ledger", "line", "mixed", "scan", "compact"]]
    if mode in ("png", "smoke"):
        sources += sorted(src.glob("sample-2mp-*.png"))
    if mode in ("large", "smoke"):
        sources += sorted(src.glob("sample-12mp-*.png")) + [src / "sample-32mp-4.png"]
    assert sources
    for path in sources:
        assert digest(path) == inventory[path.name]["sha256"]
    build = {"system": platform.system(), "arch": platform.machine(), "version": platform.release(),
             "affinity": sorted(os.sched_getaffinity(0)) if hasattr(os, "sched_getaffinity") else None,
             "script_sha256": digest(Path(__file__)), "suite": mode, "sessions": opts.sessions, "runs": opts.runs, "seed": 41,
             "sources": [p.name for p in sources], "corpus_sha256": digest(src / "corpus.json"),
             "qpdf": sp.check_output(["qpdf", "--version"], text=True).splitlines()[0],
             "oxipng": sp.check_output(["oxipng", "--version"], text=True).strip()}
    (dest / "build.json").write_text(json.dumps(build, indent=2) + "\n", encoding="utf8")
    with tempfile.TemporaryDirectory(dir=dest) as tmp:
        copies = []
        for path in sources:
            if path.suffix != ".png":
                continue
            out = Path(tmp) / ("optimized-" + path.name)
            sp.run(png_command(path, out, 0), capture_output=True, check=True, timeout=120)
            image_pair(path, out, False)
            copies.append(out)
        timings(sources + copies, dest, opts.sessions, opts.runs)
    for path in sources:
        assert digest(path) == inventory[path.name]["sha256"]
    print("All codec comparisons verified.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("corpus", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--sessions", type=int, default=1)
    parser.add_argument("--runs", type=int, default=1)
    parser.add_argument("--suite", choices=["pdf", "png", "large", "smoke"], default="smoke")
    main(parser.parse_args())

