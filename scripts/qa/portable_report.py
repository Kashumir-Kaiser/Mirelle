"""Recheck an extracted portable QA record without launching the application."""
import argparse
import hashlib
import json
from pathlib import Path
from zipfile import ZipFile

import budgets
import desktop
import portable
import support
from summarize import ensure, load


def audit(root, kit):
    digest = hashlib.sha256(kit.read_bytes()).hexdigest()
    with ZipFile(kit) as archive:
        exe = hashlib.sha256(archive.read(kit.stem + "/Mirelle.exe")).hexdigest()
    log = load(root / "support/support.json")
    ensure((log["zip_sha256"], log["exe_sha256"]) == (digest, exe), "Different diagnostics build")
    diagnostics = support.inspect_run(root / "support")
    ensure(diagnostics["export"] == "exact", "The preview did not match the export")
    fresh = portable.audit(root / "fresh", kit)
    ensure(fresh == load(root / "fresh/report.json") and fresh["files"] == 19
           and fresh["prefixes"] == 3 and fresh.get("first_launch"), "Missing first launches")
    desk = root / "desktop"
    ensure((desk / "package.sha256").read_text().split()[0] == digest, "Different desktop package")
    ensure((desk / "runner-status.txt").read_bytes() == b"started\nreturned 0\n", "Incomplete desktop run")
    rebuilt = desktop.audit(desk, False, True, False)
    ensure(json.loads(json.dumps(rebuilt, allow_nan=False)) == load(desk / "desktop.json"),
           "Desktop observation changed")
    image = load(root / "images/build.json")
    photo = load(root / "images/corpus.json")["large.jpg"]["sha256"]
    ensure(image["suite"] == "images" and image["runs"] == 30 and image["sessions"] == 3
           and image["warmup"], "Wrong comparison schedule")
    results = {}
    for folder, kind in (("desktop", "controls"), ("images", "workloads"),
                         ("isolated", "pans"), ("loaded", "pans")):
        if kind == "pans":
            pan = load(root / folder / "summary.json")
            ensure((pan["worker_sha256"], pan["sha256"], pan["tile_edge"]) ==
                   (image["worker_sha256"], photo, 384), "Different worker, corpus or tile size")
        data = budgets.collect(kind, root / folder)
        archived, = load(root / (folder + "-budgets.json"))
        ensure(archived["kind"] == kind and all(archived[k] == v for k, v in data.items()),
               "Recomputed budgets differ for " + folder)
        results[folder] = data
    return dict(zip_sha256=digest, diagnostics=diagnostics, fresh=fresh["first_launch"],
                benchmarks=results)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("zip", type=Path)
    args = parser.parse_args()
    report = audit(args.folder, args.zip)
    print(report["zip_sha256"], report["diagnostics"])
    failed = False
    for path, clocks in report["fresh"].items():
        print(path, clocks)
        failed |= clocks["picker_ms"] > 2000
    for name, data in report["benchmarks"].items():
        print(name, len(data["metrics"]), "checks,", data["missed"], "missed,", data["missing"], "missing")
        failed |= data["failed"]
    print("Measurements recalculated. Windows qualification is separate.")
    if failed:
        raise SystemExit("At least one recorded trial missed its target.")
