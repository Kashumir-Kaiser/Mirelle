"""Exercise the Windows GUI test binary in Wine or audit an existing desktop run.

The native runner calls this in audit mode. A successful process exit without
the requested raw measurements fails the audit. The Wine lane never attempts
real file access through the Windows broker or certifies Windows budgets.
"""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from zipfile import ZipFile

from PIL import Image

import summarize as summary
from summarize import ensure

ROOT = Path(__file__).resolve().parents[2]
CAPTURES = ("01-choose", "02-merge", "03-cancel", "04-split", "05-extract", "05b-range", "06-compression",
            "07-images", "07b-consent", "08-error", "09-saved", "10-diagnostics",
            *(f"11-scale-{dpi}" for dpi in (96, 120, 144, 168, 192)),
            "12-paired", "13-after", "14-skipped")
MEASURE = {"MIRELLE_DROP_TEST": "drops", "MIRELLE_STARTUP": "startup", "MIRELLE_PASTE_TEST": "paste",
           "MIRELLE_DIAGNOSTIC_TRIALS": "logging",
           "MIRELLE_UI_STRESS": "ui", "MIRELLE_UI_KEYS": "keyboard",
           "MIRELLE_TIMED_CLIPS": "timing"}


def pictures(root, ui):
    sizes = {}
    for name in CAPTURES + (("15-drop",) if ui else ()):
        path = root / "controls" / (name + ".png")
        with Image.open(path) as image:
            ensure(image.format == "PNG" and min(image.size) >= 32, f"Invalid capture for {name}")
            image.load()
            bounds = image.convert("RGB").getextrema()
            ensure(any(high > low for low, high in bounds), f"Blank capture for {name}")
            sizes[name] = image.size
    return sizes


def edit_clocks(data, native):
    """Keep historical summaries readable, require full clocks on new trials."""
    edits = data["ui"].get("edit_ms", {})
    ensure(set(edits) == {"move", "valid", "invalid"}, "Missing move or edit phases")
    for results in edits.values():
        ensure(all(k in results for k in summary.AFTER_PAINT), "Missing edit queue timings")
    for panel in data["keyboard"].values():
        for results in panel.values():
            ensure(all(k + "_ms" in results for k in summary.AFTER_PAINT), "Missing keyboard queue timings")
    if not native:
        ensure(all(prefix + k + "_ms" in data["paste"]
                   for prefix in ("", "undo_") for k in summary.AFTER_PAINT), "Missing clipboard queue timings")


def audit(root, native, ui, settled):
    if not native:
        from wine import check_trial
        check_trial(root)
    data = {"lane": "Windows developer" if native else "Wine compatibility",
            "captures": pictures(root, ui)}
    if ui:
        data["startup"] = summary.launches(root / "startup")
        data["drops"] = summary.drops(root / "drops")
        data["ui"] = summary.ui(root / "ui")
        data["keyboard"] = summary.keyboard(summary.table(root / "keyboard/keys.csv"))
        data["timing"] = summary.motion(root / "timing")
        data["logging"] = summary.diagnostics(summary.table(root / "logging/logging.csv"))
        ensure((data["drops"]["mode"] == "native") == native, "Wrong storage lane")
        if native:
            ensure(data["startup"]["warm_tray_rectangles"] == 50, "Missing tray rectangles")
            ensure(all(c["available"] for c in data["ui"]["resources"].values()),
                   "Required native counters unavailable")
        else:
            data["paste"] = summary.paste(summary.table(root / "paste/paste.csv"))
        edit_clocks(data, native)
    if settled:
        data["settled"] = summary.settled(root / "settled")
        ensure(all(c["full_duration"] for c in data["settled"].values()), "Shortened settled run")
        ensure(all(c["quiet"] for c in data["settled"].values()), "Activity or display change during settled run")
    if (root / "context.json").exists():
        from linux_context import inspect
        ensure(not native, "Unexpected scheduling counters")
        data["linux_context"] = inspect(root / "context.json")
    return data


def wine_path(path):
    # scripts/cloud/wine.sh creates a fresh prefix with the standard Z: drive.
    return "Z:" + str(path.resolve()).replace("/", "\\")


def gui_runner(root, env):
    """Build and fingerprint the Windows GUI test executable."""
    build = ["cargo", "test", "--locked", "--release", "--target", "x86_64-pc-windows-gnu",
             "-p", "mirelle-desktop", "--lib", "--no-run", "--message-format=json"]
    built = subprocess.run(build, env=env, cwd=ROOT, stdout=subprocess.PIPE, text=True)
    artifacts = []
    for line in built.stdout.splitlines():
        message = json.loads(line)
        if message.get("reason") == "compiler-message" and message["message"].get("rendered"):
            print(message["message"]["rendered"], file=sys.stderr)
        if (message.get("executable") and message.get("profile", {}).get("test") and
                message["target"]["name"] == "mirelle_desktop"):
            artifacts.append(message["executable"])
    built.check_returncode()
    runner, = artifacts
    (root / "runner.sha256").write_text(sha256(Path(runner).read_bytes()).hexdigest() + "\n", encoding="ascii")
    return Path(runner).resolve()


def gui_test(root, env, *tests, context=False):
    """Build once, record the actual test binary, then use a new display."""
    runner = gui_runner(root, env)
    launcher = ROOT / "scripts/cloud/wine.sh"
    launcher_digest = sha256(launcher.read_bytes()).hexdigest()
    with (root / "launcher.sha256").open("x", encoding="ascii") as source:
        source.write(launcher_digest + "\n")
    command = ["bash", "scripts/cloud/wine.sh", runner, *tests, "--test-threads=1", "--nocapture"]
    log = root / "runner.log"
    print(f"Running desktop tests. See {log}", flush=True)
    from linux_context import recording
    # Keep a start record even if the runner is interrupted after it writes
    # the final measurement. A later offline audit must reject that trial.
    with (root / "runner-status.txt").open("xb") as status:
        status.write(b"started\n")
        status.flush()
        with log.open("xb") as target, recording(root / "context.json" if context else None):
            outcome = subprocess.run(command, cwd=ROOT, env=env, stdout=target, stderr=subprocess.STDOUT)
        # A successful client exit alone cannot prove the same launcher
        # remained in place. Leave an incomplete status if the file changed.
        ensure(sha256(launcher.read_bytes()).hexdigest() == launcher_digest,
               "Wine launcher changed during trial. Repeat with a stable copy.")
        status.write(f"returned {outcome.returncode}\n".encode("ascii"))
    outcome.check_returncode()
    from wine import check_trial
    check_trial(root)


def run_wine(root, dist, ui, settled, context=False):
    ensure(sys.platform.startswith("linux"), "Use windows.ps1 for native qualification")
    sys.path.insert(0, str(ROOT / "scripts/pack"))
    from check import check
    from assemble import PACKAGE
    check(dist, objdump="x86_64-w64-mingw32-objdump")
    root.mkdir(parents=True)
    package = dist / f"{PACKAGE}.zip"
    digest = sha256(package.read_bytes()).hexdigest()
    (root / "package.sha256").write_text(f"{digest}  {package.name}\n", encoding="ascii")
    with tempfile.TemporaryDirectory(prefix="mirelle-desktop-") as work:
        with ZipFile(package) as archive:
            archive.extractall(work)
        exe = Path(work) / PACKAGE / "Mirelle.exe"
        ensure(exe.is_file(), "Missing reader")
        env = os.environ.copy()
        for key in (*MEASURE, "MIRELLE_FIELD_PAIR", "MIRELLE_SETTLED", "MIRELLE_UI_NATIVE", "MIRELLE_ATLAS_CACHE",
                    "MIRELLE_PRESENTATION", "MIRELLE_DISPOSABLE_DESKTOP", "MIRELLE_PRESENTATION_PLAYS",
                    "MIRELLE_PRESENTATION_ALL_SCALES",
                    "MIRELLE_PROFILE_SET", "MIRELLE_RESULT_WINDOW", "MIRELLE_COVER_REPLAY", "MIRELLE_X11_OBSERVER",
                    "MIRELLE_REPLAY_FULL_REDRAW", "MIRELLE_REPLAY_NO_REPLY",
                    "MIRELLE_ATLAS_BENCH", "MIRELLE_REGION_BENCH", "MIRELLE_ART_DIR"):
            env.pop(key, None)
        env.update(MIRELLE_UI_CAPTURES=wine_path(root / "controls"),
                   MIRELLE_STARTUP_EXE=wine_path(exe),
                   MIRELLE_WINE_TIMEOUT="12000s" if settled else "1800s")
        if ui:
            env.update({k: wine_path(root / v) for k, v in MEASURE.items()})
        if settled:
            env.update(MIRELLE_SETTLED=wine_path(root / "settled"), MIRELLE_SETTLED_SECONDS="600")
        # Keep timings sequential and in a single disposable interactive prefix.
        from selection import exclusions
        gui_test(root, env, "--include-ignored", *exclusions(env), context=context)
        log = (root / "runner.log").read_bytes()
        for case in ("d02_detail_choice_during_export_matches_the_checkbox",
                     "ux16_b06_saved_follows_current_success_and_keeps_done_available",
                     "ux16_b06_cancelled_or_failed_jobs_never_play_saved"):
            ensure(f"::{case} ... ok".encode("ascii") in log, f"The {case} regression did not run")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path, help="New for --wine or existing for audit")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--wine", action="store_true", help="Execute then audit a local Wine trial")
    mode.add_argument("--native", action="store_true", help="Require evidence from the Windows native runner")
    parser.add_argument("--dist", type=Path, default=ROOT / "dist", help="Verified local layout plus portable ZIP")
    parser.add_argument("--ui", action="store_true", help="B01, B04–B07. Includes the full motion run.")
    parser.add_argument("--settled", action="store_true", help="B03. Allow 132 minutes.")
    parser.add_argument("--linux-context", action="store_true", help="Record Linux CPU and cgroup counters in Wine")
    args = parser.parse_args()
    if args.linux_context and not args.wine:
        parser.error("--linux-context is available only with --wine")
    if args.wine:
        from benchmark import exclusive_trial
        with exclusive_trial():
            run_wine(args.folder.resolve(), args.dist.resolve(), args.ui, args.settled, args.linux_context)
    report = audit(args.folder, args.native, args.ui, args.settled)
    with (args.folder / "desktop.json").open("x", encoding="utf-8") as stream:
        json.dump(report, stream, allow_nan=False, indent=2)
        stream.write("\n")
    print(f"Verified {len(report['captures'])} captures and requested measurement series.")
