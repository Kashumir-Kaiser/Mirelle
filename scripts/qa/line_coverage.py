"""Check portable policy, protocol and planner coverage from cargo llvm-cov JSON."""
import argparse
import json
from pathlib import Path, PurePosixPath

CRATES = ("core", "wire", "broker", "desktop", "worker")
FLOORS = {"core": 95, "wire": 95}
# Dedicated helpers used only in #[cfg(test)] builds. cargo-llvm-cov
# filters most tests by filename, but these two use descriptive names.
TEST_HELPERS = {("broker", "testing.rs"), ("worker", "image/raster/sampling.rs")}
REQUIRED = {
    "core": {"diagnostics.rs", "guards.rs", "lib.rs", "motion.rs", "names.rs", "pages.rs", "plan.rs", "state.rs"},
    "wire": {"lib.rs"},
    "desktop": {"atlas.rs", "draft.rs", "main.rs", "palette.rs", "panel.rs", "range_field.rs", "viewport.rs"},
    "broker": {"files.rs", "job.rs", "intake.rs", "lib.rs", "process.rs", "review.rs", "unix.rs"},
    "worker": {"main.rs", "pdf.rs", "image/mod.rs", "image/metadata.rs", "image/jpeg.rs", "image/lossless.rs",
               "image/raster.rs", "image/turbo.rs"},
}


def coverage(raw):
    if raw.get("type") != "llvm.coverage.json.export" or len(raw.get("data", [])) != 1:
        raise ValueError("Expected a single LLVM workspace export")
    groups = {name: {} for name in CRATES}
    for row in raw["data"][0]["files"]:
        parts = PurePosixPath(row["filename"].replace("\\", "/")).parts
        if "crates" not in parts:
            continue
        n = len(parts) - parts[::-1].index("crates")
        if n+2 >= len(parts) or parts[n] not in groups or parts[n+1] != "src":
            continue
        group, filename = groups[parts[n]], "/".join(parts[n+2:])
        if (parts[n], filename) in TEST_HELPERS or parts[-1] == "tests.rs" or parts[-1].endswith("_tests.rs"):
            continue
        lines = row["summary"]["lines"]
        count, covered = lines["count"], lines["covered"]
        if (filename in group or type(count) is not int or type(covered) is not int
                or not 0 <= covered <= count):
            raise ValueError("Duplicate or invalid source record")
        group[filename] = (covered, count)
    results = {}
    for crate, group in groups.items():
        absent = REQUIRED[crate] - group.keys()
        if absent or any(group[name][1] <= 0 for name in REQUIRED[crate]):
            raise ValueError(f"Incomplete workspace export for {crate}. Check {sorted(absent)}")
        lines = sum(value[1] for value in group.values())
        covered = sum(value[0] for value in group.values())
        results[crate] = dict(covered=covered, lines=lines, percent=100*covered/lines, files=len(group))
        if crate in FLOORS:
            results[crate]["meets_floor"] = 100*covered >= FLOORS[crate]*lines
    return results


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("json", type=Path)
    args = parser.parse_args()
    report = coverage(json.loads(args.json.read_text(encoding="utf-8")))
    print(json.dumps(report, indent=2, allow_nan=False))
    if not all(report[k]["meets_floor"] for k in FLOORS):
        raise SystemExit("Portable coverage missed the 95% target.")
