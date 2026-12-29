"""B13. Compare the two opaque/alpha-aware preview samplers on identical RGB inputs.

Both samplers and the byte comparisons run inside the same optimized unit test.
Every run checks exact output against the original alpha-aware algorithm.
"""
import argparse
import json
import os
from pathlib import Path
import platform
import subprocess

from measure import digest, ROOT
from summarize import ensure, paired, stats, table

CASES = {"fit": 512 * 384, "rotated": 384 * 512, "crop": 256 * 256,
         "wide": 1024 * 800, "zoom": 1024 * 1024, "tall": 1024 * 1024}
PREFIX = "image::raster::sampling::"


def summarize(rows, seed):
    ensure(len(rows) == len(CASES) * 31, "Require one warm-up and 30 pairs per case")
    stream = iter(rows)
    output = {}
    for case, size in CASES.items():
        reference = []
        candidate = []
        first = 0
        for n in range(31):
            seed = (seed * 6364136223846793005 + 1) & ((1 << 64) - 1)
            r = next(stream)
            ensure((r["case"], int(r["iteration"]), int(r["optimized_first"])) == (case, n, seed >> 63),
                   "Wrong build order, case or repetition")
            ensure(int(r["bytes"]) == size * 4 and int(r["candidate_ns"]) > 0 and int(r["reference_ns"]) > 0,
                   "Missing pixels or invalid render time")
            if n:
                first += int(r["optimized_first"])
                reference.append(int(r["reference_ns"]))
                candidate.append(int(r["candidate_ns"]))
        output[case] = dict(reference_ns=stats(reference), candidate_ns=stats(candidate),
                            optimized_first=first, pixels=size, paired=paired(reference, candidate))
    return output


def measure(root):
    root.mkdir(parents=True)
    env = dict(os.environ)
    for key in ("MIRELLE_ART_DIR", "MIRELLE_SAMPLING_SEED", "MIRELLE_SAMPLING_PAIRS"):
        env.pop(key, None)
    cargo = ["cargo", "test", "--release", "--locked", "-p", "mirelle-worker", "--bin", "mirelle-worker",
             "--no-run", "--message-format=json-render-diagnostics"]
    data = subprocess.check_output(cargo, cwd=ROOT, env=env, text=True)
    artifacts = [json.loads(line) for line in data.splitlines()]
    exe, = [Path(row["executable"]) for row in artifacts if row.get("executable")
            and row["target"]["name"] == "mirelle-worker" and row["profile"]["test"]]
    before = digest(exe)
    with (root / "checks.log").open("x", encoding="utf-8") as log:
        subprocess.run([exe, PREFIX, "--test-threads=1"], env=env, cwd=ROOT, check=True, stdout=log,
                       stderr=subprocess.STDOUT)
    checks = (root / "checks.log").read_text(encoding="utf-8")
    for test in ("exact_opaque_sampling", "exact_box_rounding_and_keyed_alpha", "invalid_region_fails_before_appending"):
        ensure(f"{PREFIX}b13_{test} ... ok" in checks, "Missing pixel check")
    result = dict(lane=platform.system(), compiler=subprocess.check_output(["rustc", "-V"], text=True).strip(),
                  test_sha256=before, sessions=[])
    for trial in range(1, 4):
        output = root / f"opaque-{trial}.csv"
        env.update(MIRELLE_SAMPLING_PAIRS=str(output), MIRELLE_SAMPLING_SEED=str(40 + trial))
        with (root / f"test-{trial}.log").open("x", encoding="utf-8") as log:
            subprocess.run([exe, "--exact", PREFIX + "b13_paired_sampler", "--ignored", "--test-threads=1"],
                           cwd=ROOT, env=env, check=True, stdout=log, stderr=subprocess.STDOUT)
    ensure(before == digest(exe), "Measurement program changed")
    for trial in range(1, 4):
        output = root / f"opaque-{trial}.csv"
        result["sessions"].append(summarize(table(output), 40 + trial))
    with (root / "summary.json").open("x", encoding="utf-8") as log:
        json.dump(result, log, indent=2, allow_nan=False)
        log.write("\n")
    print("Verified 540 paired timing measurements, 18 warm-ups and all pixel checks.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    args = parser.parse_args()
    measure(args.folder.resolve())
