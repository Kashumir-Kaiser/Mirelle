"""Exercise the real Saved window with synthetic broker replies on disposable Wine/Xvfb."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import sys
from tempfile import TemporaryDirectory

from drag_hover import QA, digest
from hit_test import READER, SCALES, await_result
from result_records import CASE, audit
from summarize import ensure
from wine import SERVER_ARGS, get


def build(folder):
    cargo = ["cargo", "test", "--locked", "--release", "--target", "x86_64-pc-windows-gnu",
             "-p", "mirelle-desktop", "--features", "lab-baselines", "--lib", "--no-run",
             "--message-format=json-render-diagnostics"]
    output = sp.check_output(cargo, text=True, cwd=QA.parents[1])
    exe, = [Path(m["executable"]) for m in map(json.loads, output.splitlines())
            if m.get("executable") and m["target"]["name"] == "mirelle_desktop"]
    manifest = (QA.parents[1] / "crates/desktop/art/app.manifest").read_bytes()
    ensure(b"PerMonitorV2" in manifest and exe.read_bytes().count(manifest) == 1,
           "The GUI test runner lacks the exact desktop DPI manifest")
    shutil.copyfile(exe, folder / "test.exe")
    for src, exe in [("x11_hover.c", "watch"), ("x11_notice.c", "notice")]:
        sp.run(["gcc", "-O3", "-std=c11", "-Wall", "-Werror", "-pthread", src,
                "-o", folder / exe, "-l:libX11.so.6", "-l:libXdamage.so.1"], cwd=QA, check=True)


def recording(folder, tools, dpi, lane, log):
    app = sp.Popen(["wine", tools / "test.exe", "--ignored", "--exact", CASE, "--nocapture",
                    "--test-threads=1"], stdout=log, stderr=log, cwd=tools)
    children = [app]
    try:
        def ready(name, limit=10):
            marker = folder / name
            await_result(lambda: marker.is_file() or any(c.poll() is not None for c in children),
                         f"No {name} marker", limit)
            ensure(marker.is_file() and all(c.poll() is None for c in children), f"Early exit before {name}")

        ready("waiting", 70)
        matches = [s for s in get("xwininfo", "-root", "-tree").splitlines() if READER in s]
        x, y, side = dpi // 8, 800 - dpi // 8 - 2 * dpi, 2 * dpi
        ensure(len(matches) == 1 and f"{side}x{side}+{x}+{y}" in matches[0], "Reader moved or wrong DPI")
        (folder / "subject.txt").write_text(matches[0].split()[0] + "\n")
        (folder / "area.txt").write_text(f"{x} {y} {side}\n")
        for exe, report in [("watch", "observer"), ("notice", "notice")]:
            with (folder / (report + ".txt")).open("xb") as sink:
                proc = sp.Popen([tools / exe, str(int(lane == "shared"))], cwd=folder, stdout=sink, stderr=log)
                children.append(proc)
        ready("ready")
        ready("notifying")
        (folder / "begin").touch(exist_ok=False)
        ready("complete", 214)
        (folder / "done").touch(exist_ok=False)
        statuses = [proc.wait(timeout=10) for proc in children[1:]]
        (folder / "release").touch(exist_ok=False)
        statuses.insert(0, app.wait(timeout=10))
        (folder / "exits.json").write_text(json.dumps(statuses) + "\n")
        ensure(statuses == [0, 0, 0], f"Failed test or observer {statuses}")
    finally:
        for proc in children:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=10)


def trial(folder, reference, dpi, lane, plays):
    prefix = Path(os.environ["WINEPREFIX"])
    tools = prefix.parent
    ensure(prefix.name == "prefix" and not prefix.exists() and os.environ["DISPLAY"] != os.getenv("PARENT_DISPLAY")
           and os.getenv("MIRELLE_DISPOSABLE_DESKTOP") == "1" and os.getenv("MIRELLE_X11_OBSERVER") == "1",
           "Need a private X server and a new temporary Wine prefix")
    info = dict(dpi=dpi, transport=lane, plays=plays, capture="bounded-64", reader=digest(tools / "test.exe"),
                watch=digest(tools / "watch"), notice=digest(tools / "notice"), reference=digest(reference))
    (folder / "identity.json").write_text(json.dumps(info, indent=2) + "\n")
    (folder / "count.txt").write_text(str(plays) + "\n")
    guide = folder / "reference.bgra"
    shutil.copyfile(reference, guide)
    with (folder / "wine.log").open("xb") as log:
        try:
            if dpi != 96:
                sp.run(["wine", "reg", "add", r"HKCU\Control Panel\Desktop", "/v", "LogPixels", "/t",
                        "REG_DWORD", "/d", str(dpi), "/f"], check=True, stdout=log, stderr=log, timeout=80)
                sp.run(["wineserver", "-w"], check=True, timeout=40)
            recording(folder, tools, dpi, lane, log)
        finally:
            if prefix.exists():
                sp.run(["wineserver", "-k"], stderr=log, timeout=10)
                sp.run(["wineserver", "-w"], stderr=log, timeout=20)
    ensure(digest(guide) == info["reference"] and digest(tools / "test.exe") == info["reader"],
           "Changed reference or reader during test")
    guide.unlink()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--references", type=Path, required=True, help="Recorded B06 timed-shared directory")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--wine", action="store_true")
    mode.add_argument("--audit", action="store_true")
    parser.add_argument("--dpi", type=int, choices=SCALES, default=192)
    parser.add_argument("--transport", choices=["shared", "copied"])
    parser.add_argument("--plays", type=int, default=101, help="First play is a warm-up")
    parser.add_argument("--inside", action="store_true", help=argparse.SUPPRESS)
    args = parser.parse_args()
    folder = args.folder.resolve()
    info = {} if args.wine else json.loads((folder / "identity.json").read_bytes())
    if args.wine and args.transport is None:
        args.transport = "shared"
    if args.audit and args.transport:
        ensure(info["transport"] == args.transport, "Different transport")
    reference = args.references.resolve() / str(info.get("dpi", args.dpi)) / "reference.bgra"
    if args.wine:
        ensure(1 <= args.plays <= 101 and reference.is_file(), "Missing reference or out-of-range play count")
        if args.inside:
            trial(folder, reference, args.dpi, args.transport, args.plays)
            return
        from benchmark import exclusive_trial
        with exclusive_trial():
            folder.mkdir(parents=True)
            with TemporaryDirectory(prefix="mirelle-result-") as tmp:
                build(Path(tmp))
                env = dict(os.environ, WINEPREFIX=str(Path(tmp) / "prefix"), WINEARCH="win64",
                           LC_ALL="C.UTF-8", WINEDEBUG="-all,err+module", WINEDLLOVERRIDES="mscoree,mshtml=",
                           MIRELLE_DISPOSABLE_DESKTOP="1", MIRELLE_X11_OBSERVER="1", PARENT_DISPLAY=os.getenv("DISPLAY", ""),
                           MIRELLE_RESULT_WINDOW="Z:" + str(folder).replace("/", "\\"))
                server = SERVER_ARGS + (" -extension MIT-SHM" if args.transport == "copied" else "")
                sp.run(["xvfb-run", "-a", "-s", server, sys.executable, __file__, *sys.argv[1:], "--inside"],
                       env=env, check=True, timeout=410)
    summary = audit(folder, reference)
    record = folder / "summary.json"
    if args.wine:
        with record.open("x") as file:
            file.write(json.dumps(summary, indent=2) + "\n")
    else:
        ensure(json.loads(record.read_bytes()) == summary, "Result recording changed since the run")
    print(f'{summary["plays"]} completions, {summary["changes"]} updates, {summary["reads"]} exact reads, '
          f'{len(summary["affected"])} affected plays checked.')


if __name__ == "__main__":
    main()
