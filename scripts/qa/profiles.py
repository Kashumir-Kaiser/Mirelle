"""B01/B16. Compare an empty window, a still reader and three release builds.

Use trusted local build products on a disposable desktop. Each session uses
a new external test client, one full warm-up block and 50 randomized blocks.
Only the three normal build profiles are candidates for release.
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
from zipfile import ZipFile

from desktop import ROOT, wine_path
from linux_context import recording
from summarize import ensure, profiles

sys.path.insert(0, str(ROOT / "scripts/pack"))
from assemble import PACKAGE, digest
from footprint import measure, sections

NATIVE = os.name == "nt"
TARGET = "x86_64-pc-windows-" + ("msvc" if NATIVE else "gnu")


def cargo(command, what, out):
    params = ["cargo", command, "--target", TARGET, "--release", "--locked",
              "-p", "mirelle-desktop", "--features", "lab-baselines", "--message-format=json", *what]
    env = dict(os.environ)
    env.pop("MIRELLE_ART_DIR", None)
    info = subprocess.run(params, cwd=ROOT, env=env, stdout=subprocess.PIPE, text=True)
    artifacts = {}
    for row in info.stdout.splitlines():
        entry = json.loads(row)
        if entry.get("executable"):
            artifacts[entry["target"]["name"]] = Path(entry["executable"])
        if entry.get("reason") == "compiler-message" and entry["message"].get("rendered"):
            print(entry["message"]["rendered"], file=out)
    info.check_returncode()
    return artifacts


def prepare(root, packages, context=False):
    root.mkdir(parents=True)
    builds = {}
    identity = None
    for build, path in packages.items():
        report = measure(path, build, objdump=None if NATIVE else "x86_64-w64-mingw32-objdump")
        inputs = (report["compiler"], report["version"], report["package_version"],
                  report["target"], report["cargo_lock_sha256"])
        ensure(report["target"] == TARGET and report["cargo_lock_sha256"] == digest(ROOT / "Cargo.lock"),
               f"Wrong target or dependency graph for {build}")
        ensure(identity is None or inputs == identity, "Incomparable builds")
        identity = inputs
        with ZipFile(path / (PACKAGE + ".zip")) as zipfile:
            zipfile.extractall(root / "unpack")
        (root / "unpack" / PACKAGE).rename(root / build)
        builds[build] = report
    images = [data["images"]["Mirelle.exe"]["sha256"] for data in builds.values()]
    ensure(len(set(images)) == 3, "Expected distinct images for the three build profiles")
    with (root / "compilation.log").open("x", encoding="utf-8") as log:
        samples = cargo("build", ["--examples"], log)
        harness = cargo("test", ["--lib", "--no-run"], log)["mirelle_desktop"]
    for build in ("bare", "still"):
        dest = root / build / "Mirelle.exe"
        dest.parent.mkdir()
        shutil.copyfile(samples[build], dest)
        builds[build] = dict(images={"Mirelle.exe": sections(dest)})
    client = root / "test-client.exe"
    shutil.copyfile(harness, client)
    inventory = dict(builds=builds, lane="Windows" if NATIVE else "Wine",
                     runner_sha256=digest(client), target=TARGET)
    if context:
        inventory["linux_context"] = True
    with (root / "profile-set.json").open("x", encoding="utf-8") as f:
        json.dump(inventory, f, indent=2)


def validate(root):
    inventory = json.loads((root / "profile-set.json").read_text(encoding="utf-8"))
    ensure(inventory["target"] == TARGET and digest(root / "test-client.exe") == inventory["runner_sha256"],
           "Mismatched client or environment")
    for profile in ("bare", "still", "release", "release-plain", "release-small"):
        for name, info in inventory["builds"][profile]["images"].items():
            ensure(info["sha256"] == digest(root / profile / name), f"{profile} image changed")
    return inventory


def trial(root, number):
    capture = validate(root).get("linux_context", False)
    env = dict(os.environ, MIRELLE_PROFILE_SET=str(root) if NATIVE else wine_path(root),
               MIRELLE_PROFILE_TRIAL=str(number), MIRELLE_LAB_BASELINE="1")
    command = [str(root / "test-client.exe"), "--ignored", "--exact",
               "win::activation::profiles::b01_b16_launch_comparison", "--nocapture", "--test-threads=1"]
    if NATIVE:
        env["MIRELLE_UI_NATIVE"] = "1"
    else:
        env.pop("MIRELLE_UI_NATIVE", None)
        env["MIRELLE_WINE_TIMEOUT"] = "1500s"
        command = ["bash", "scripts/cloud/wine.sh", *command]
    print(f"Starting launch comparison {number} of 3", flush=True)
    log = root / f"session-{number}.log"
    with log.open("xb") as stream, recording(root / f"context-{number}.json" if capture else None):
        subprocess.run(command, cwd=ROOT, env=env, check=True, stdout=stream, stderr=subprocess.STDOUT)
    from wine import check_exit
    check_exit(log.read_bytes(), log)
    ensure((root / f"profiles-{number}.csv").is_file(), "No launch evidence")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path, help="New directory for the five builds and observations")
    parser.add_argument("--release", type=Path, default=ROOT / "dist")
    parser.add_argument("--plain", type=Path, required=True)
    parser.add_argument("--small", type=Path, required=True)
    parser.add_argument("--prepare-only", action="store_true", help="Verify all inputs and compile the controls")
    parser.add_argument("--linux-context", action="store_true", help="Record Linux CPU and cgroup counters per trial")
    opts = parser.parse_args()
    home = opts.out.resolve()
    if opts.linux_context:
        from linux_context import snapshot
        snapshot()
    from benchmark import exclusive_trial
    with exclusive_trial():
        prepare(home, {"release": opts.release, "release-plain": opts.plain, "release-small": opts.small},
                opts.linux_context)
        if not opts.prepare_only:
            for i in range(1, 4):
                trial(home, i)
            validate(home)
            results = profiles(home)
            with (home / "summary.json").open("x", encoding="utf-8") as f:
                json.dump(results, f, ensure_ascii=False, allow_nan=False, indent=2)
            print("Verified 750 measured launches in 3 sessions plus 15 warm-ups.")
