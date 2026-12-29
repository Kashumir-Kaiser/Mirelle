"""Test the actual portable reader via public OLE drag and cancel operations.

Only use a trusted preview and its synthetic sample kit. Runs the unmodified
application three times in one new, private Wine prefix on its own Xvfb server.
"""
import argparse
import csv
from hashlib import sha256
import json
import os
from pathlib import Path
import select
import shutil
import subprocess as sp
import sys
from tempfile import TemporaryDirectory
from time import monotonic_ns, sleep
from zipfile import ZipFile

import hit_test as hit
from hover_records import audit, STATES
from summarize import ensure
from wine import SERVER_ARGS, get, ui, wait_window

QA = Path(__file__).resolve().parent


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def now():
    return monotonic_ns() // 1000


def compile_clients(tools, delayed=False):
    flags = ["-DMIRELLE_CLASSIFIER_DELAY=160"] if delayed else []
    sp.run(["x86_64-w64-mingw32-gcc", "-municode", "-Wall", "-Wextra", "-Werror",
            "-O2", "-Wl,--no-insert-timestamp", "ole_drag.c", "-o", tools / "drag.exe",
            "-lole32", "-lshell32", "-luuid"], check=True, cwd=QA)
    sp.run(["gcc", "-O3", "-std=c11", "-Wall", "-Werror", "-pthread", *flags, "x11_hover.c",
            "-o", tools / "watch", "-l:libX11.so.6"], check=True, cwd=QA)

    sp.run(["gcc", "-O3", "-std=c11", "-Wall", "-Werror", "x11_notice.c",
            "-o", tools / "notice", "-l:libX11.so.6", "-l:libXdamage.so.1"], check=True, cwd=QA)


def drag(tools, sample, point, count, part, log):
    target = "Z:" + str(sample).replace("/", "\\")
    cmd = ["wine", tools / "drag.exe", target, *map(str, point), str(count)]
    with (part / "client.txt").open("xb") as output, (part / "actions.csv").open("x", newline="") as clocks:
        writer = csv.writer(clocks)
        writer.writerow(("play", "begin_us", "cancel_us", "settled_us"))
        client = sp.Popen(cmd, cwd=tools, stdin=sp.PIPE, stdout=sp.PIPE, stderr=log, bufsize=0)

        def record():
            ensure(select.select([client.stdout], [], [], 12)[0], "OLE client stopped replying")
            line = client.stdout.readline(256)
            ensure(line.endswith(b"\n"), "Incomplete OLE record")
            output.write(line)
            output.flush()
            return line.strip()

        try:
            ensure(record() == b"Motion 1 1", "Enable animation in the disposable test system")
            for play in range(count):
                ensure(record() == f"Ready {play}".encode(), "Drag failed to start")
                start = now()
                client.stdin.write(b"G")
                event = record()
                cancelled = now()
                ensure(event.startswith(f"Play {play} ".encode()), "Missing cancellation")
                # This interval is fixed. No action waits for a particular image.
                sleep(.14)
                writer.writerow((play, start, cancelled, now()))
                clocks.flush()
            ensure(client.wait(timeout=12) == 0 and not client.stdout.read(1), "OLE client failed")
            return client.returncode
        finally:
            if client.poll() is None:
                client.kill()
                client.wait(timeout=10)
            client.stdin.close()
            client.stdout.close()


def observe(tools, sample, point, part, count, transport, log):
    with (part / "observer.txt").open("xb") as out, (part / "notice.txt").open("xb") as events:
        monitor = sp.Popen([tools / "notice", "1" if transport == "shared" else "0"],
                           cwd=part, stdout=events, stderr=log)
        obs = sp.Popen([tools / "watch", "1" if transport == "shared" else "0"],
                       cwd=part, stdout=out, stderr=log)
        try:
            hit.await_result(lambda: (part / "notifying").exists() or monitor.poll() is not None,
                             "Event observer failed to start")
            ensure(monitor.poll() is None, "Event observer is not running")
            hit.await_result(lambda: (part / "ready").exists() or obs.poll() is not None,
                             "Observer failed to start")
            ensure(obs.poll() is None, "Observer is not running")
            sleep(.075)
            status = drag(tools, sample, point, count, part, log)
            sleep(.25)
            (part / "done").touch(exist_ok=False)
            listening = monitor.wait(timeout=10)
            code = obs.wait(timeout=10)
            (part / "notice-exit.txt").write_text(str(listening))
            ensure(listening == 0, "Bad event images")
            (part / "return.json").write_text(json.dumps(dict(client=status, observer=code)) + "\n")
            ensure(code == 0, "Observer found damaged drawings")
        finally:
            if monitor.poll() is None:
                monitor.terminate()
                monitor.wait(timeout=5)
            if obs.poll() is None:
                obs.terminate()
                obs.wait(timeout=5)


def trial(folder, dist, references, dpi, transport, plays, delayed=False):
    prefix = Path(os.environ["WINEPREFIX"])
    ensure(prefix.name == "prefix" and not prefix.exists() and
           os.environ["DISPLAY"] != os.getenv("PARENT_DISPLAY") and
           os.getenv("MIRELLE_DISPOSABLE_DESKTOP") == "1" and os.getenv("MIRELLE_X11_OBSERVER") == "1",
           "A new temporary Wine prefix and a new X server are required")
    tools = prefix.parent
    package = dist / "Mirelle-0.1.0-win64.zip"
    with ZipFile(package) as kit:
        kit.extractall(tools / "Private app")
    exe, = (tools / "Private app").glob("*/Mirelle.exe")
    with ZipFile(dist / "Mirelle-samples.zip") as kit:
        kit.extract("Mirelle samples/cover.pdf", tools)
    sample = tools / "Mirelle samples/cover.pdf"
    with (references / "192/reference.bgra").open("rb") as source:
        art = source.read(384 * 384 * 4)
    guide = references / str(dpi) / "reference.bgra"
    (left, top, side), probes = hit.points(dpi, art)
    ensure(guide.stat().st_size == 19 * side * side * 4, "Missing pictures")
    _, x, y = probes[-2]
    point = left + x, top + y
    info = dict(dpi=dpi, transport=transport, plays=plays, capture="bounded-64",
                delayed_ms=160 if delayed else 0, exe=digest(exe), archive=digest(package),
                reference=digest(guide), client=digest(tools / "drag.exe"), observer=digest(tools / "watch"),
                source=digest(sample), notice=digest(tools / "notice"))
    (folder / "identity.json").write_text(json.dumps(info, indent=2) + "\n", encoding="ascii")

    def menu(up):
        ui("mousemove", *point, "click", 3)
        sleep(.35)
        ui("key", "End", *(["Up"] * up), "Return")
        sleep(.25)

    app = None
    with (folder / "wine.log").open("xb") as log, (folder / "app-exits.txt").open("x") as status:
        try:
            if dpi != 96:
                sp.run(["wine", "reg", "add", r"HKCU\Control Panel\Desktop", "/v", "LogPixels", "/t",
                        "REG_DWORD", "/d", str(dpi), "/f"], check=True, stdout=log, stderr=log, timeout=60)
                sp.run(["wineserver", "-w"], check=True, timeout=30)
            for mode, setting in STATES.items():
                part = folder / mode
                part.mkdir()
                app = sp.Popen(["wine", exe], cwd=exe.parent, stdout=log, stderr=log)
                wait_window(app, hit.READER, 45)
                sleep(.3)
                matches = [r for r in get("xwininfo", "-root", "-tree").splitlines() if hit.READER in r]
                ensure(len(matches) == 1 and f"{side}x{side}+{left}+{top}" in matches[0],
                       "Reader position changed")
                home, = (prefix / "drive_c/users").glob("*/AppData/Local/Mirelle")
                prefs = home / "LocalState/settings.v1"
                actual = prefs.read_bytes().hex() if prefs.exists() else "default"
                ensure(actual == setting, "Wrong persisted motion setting")
                (part / "preferences.txt").write_text(actual, encoding="ascii")
                (part / "subject.txt").write_text(matches[0].split()[0] + "\n")
                (part / "area.txt").write_text(f"{left} {top} {side}\n")
                # Each folder uses the same compiled reference. Preserve one
                # copy in the main display test, never any personal screen data.
                local = part / "reference.bgra"
                shutil.copyfile(guide, local)
                observe(tools, sample, point, part, plays if mode == "initial" else 4, transport, log)
                ensure(digest(local) == info["reference"], "Changing reference")
                local.unlink()
                ensure(app.poll() is None and hit.PICKER not in get("xwininfo", "-root", "-tree"),
                       "Reader exited or opened a picker during a drag")
                choice = bytes((1, 1, int(mode == "initial")))
                if mode != "restored":
                    menu(2)
                    hit.await_result(lambda: prefs.exists() and prefs.read_bytes() == choice,
                                     "Motion toggle did not persist")
                menu(0)
                result = app.wait(timeout=15)
                print(mode, result, file=status, flush=True)
                ensure(result == 0 and prefs.read_bytes() == choice, "Bad exit or changed preferences")
                sleep(.25)
        finally:
            if prefix.exists():
                sp.run(["wineserver", "-k"], stderr=log, timeout=10)
                sp.run(["wineserver", "-w"], stderr=log, timeout=20)
            if app is not None:
                app.wait(timeout=10)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    mode = p.add_mutually_exclusive_group(required=True)
    mode.add_argument("--wine", action="store_true")
    mode.add_argument("--audit", action="store_true")
    p.add_argument("--dist", type=Path)
    p.add_argument("--references", type=Path, help="B06 timed-shared folder with compiled references")
    p.add_argument("--dpi", type=int, choices=hit.SCALES, default=192)
    p.add_argument("--transport", choices=["shared", "copied"], default="shared")
    p.add_argument("--plays", type=int, default=101, help="Includes one warm-up")
    p.add_argument("--delayed-check", action="store_true",
                   help="Control only. Hold classification of one Look sample for 160 ms")
    p.add_argument("--inside", action="store_true", help=argparse.SUPPRESS)
    a = p.parse_args()
    dest = a.folder.resolve()
    if a.wine:
        ensure(1 <= a.plays <= 101 and a.dist and a.references, "Expected play count, kit and references")
        if a.inside:
            trial(dest, a.dist.resolve(), a.references.resolve(), a.dpi, a.transport, a.plays, a.delayed_check)
            sys.exit(0)
        from benchmark import exclusive_trial
        with exclusive_trial():
            dest.mkdir(parents=True)
            with TemporaryDirectory(prefix="mirelle-ole-") as tmp:
                compile_clients(Path(tmp), a.delayed_check)
                env = dict(os.environ, WINEPREFIX=str(Path(tmp) / "prefix"), WINEARCH="win64", LC_ALL="C.UTF-8",
                           WINEDEBUG="-all,err+module", WINEDLLOVERRIDES="mscoree,mshtml=",
                           MIRELLE_DISPOSABLE_DESKTOP="1", MIRELLE_X11_OBSERVER="1",
                           PARENT_DISPLAY=os.getenv("DISPLAY", ""))
                server = SERVER_ARGS + (" -extension MIT-SHM" if a.transport == "copied" else "")
                sp.run(["xvfb-run", "-a", "-s", server, sys.executable, __file__, *sys.argv[1:], "--inside"],
                       env=env, check=True, timeout=340)
    summary = audit(dest, references=a.references)
    file = dest / "summary.json"
    if a.wine:
        with file.open("x") as result:
            json.dump(summary, result, indent=2)
            result.write("\n")
    else:
        ensure(json.loads(file.read_text()) == summary, "Different drag summary")
    print(summary)
