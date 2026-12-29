"""UX02. Send real pointer events only inside a fresh, disposable Wine/Xvfb desktop.

The independent window underneath the reader records its own button events.
No screen recording, user files, Windows hooks or app test switches are needed.
"""
import argparse
import csv
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import subprocess as sp
import sys
from tempfile import TemporaryDirectory
from time import monotonic, sleep
from zipfile import ZipFile

from summarize import ensure
from wine import SERVER_ARGS, VISIBLE_SEARCH, check_exit, get, ui, wait_window

READER = "Mirelle · Choose files"
PICKER = "Choose local PDFs"
RECEIVER = "UX02 receiving window"
SCALES = (96, 120, 144, 168, 192)
EVENT = re.compile(r"^Button(Press|Release) event, .*synthetic NO, .*root:\((\d+),(\d+)\), .*button 1,")


def points(dpi, drawing):
    """Check all bilinear neighbors. Only test fully transparent or fully opaque pixels."""
    ensure(dpi in SCALES and len(drawing) == 384 * 384 * 4, "Wrong DPI or BGRA source")
    side = dpi * 2
    inset = 12 * dpi // 96
    book, stack = ((x * dpi // 96, y * dpi // 96) for x, y in ((111, 109), (56, 171)))
    probes = [
        ("upper-left", 0, 0), ("upper-right", side - 1, 0),
        ("lower-left", 0, side - 1), ("lower-right", side - 1, side - 1),
        ("left-gap", 48 * dpi // 96, 79 * dpi // 96),
        ("right-gap", 150 * dpi // 96, 79 * dpi // 96),
        ("book", *book), ("stack", *stack),
    ]
    for name, x, y in probes:
        expected = 255 if name in ("book", "stack") else 0

        def neighbors(pos):
            first = max(0, min(383, ((2 * pos + 1) * 384 - side) // (2 * side)))
            return first, min(first+1, 383)

        alpha = {drawing[(j * 384 + i)*4 + 3] for i in neighbors(x) for j in neighbors(y)}
        ensure(alpha == {expected}, f"Hit target changed at {name}")
    return (inset, 800 - inset - side, side), probes


def received(raw):
    buttons = []
    for line in raw.splitlines():
        if line.startswith("Button"):
            match = EVENT.match(line)
            ensure(match, "Unexpected receiver button event")
            buttons.append((match[1], int(match[2]), int(match[3])))
    return buttons


def button_pair(x, y):
    return [("Press", x, y), ("Release", x, y)]


def await_result(test, message, timeout=5):
    until = monotonic() + timeout
    while not test():
        if monotonic() > until:
            raise RuntimeError(message)
        sleep(.03)


def desktop(package, folder, dpi, art):
    prefix = Path(os.environ["WINEPREFIX"])
    ensure(os.environ.get("MIRELLE_DISPOSABLE_DESKTOP") == "1" and
           os.environ["DISPLAY"] != os.environ.get("PARENT_DISPLAY") and
           prefix.name == "prefix" and not prefix.exists(), "Expected a new private display and prefix")
    work = prefix.parent
    with ZipFile(package) as kit:
        kit.extractall(work / "Local test")
    exe, = (work / "Local test").glob("*/Mirelle.exe")
    ensure(exe.is_file(), "Missing portable executable")
    (folder / "identity.json").write_text(json.dumps({
        "dpi": dpi, "zip_sha256": sha256(package.read_bytes()).hexdigest(),
        "exe_sha256": sha256(exe.read_bytes()).hexdigest(), "art_sha256": sha256(art).hexdigest(),
    }, indent=2) + "\n", encoding="ascii")
    (left, top, side), probes = points(dpi, art)
    with (folder / "wine.log").open("x") as log, (folder / "receiver.log").open("x") as events, (
            folder / "clicks.csv").open("x", newline="") as target:
        csv_out = csv.writer(target)
        csv_out.writerow(["stage", "point", "root_x", "root_y", "receiver_events", "picker"])
        receiver = proc = None
        try:
            if dpi != 96:
                sp.run(["wine", "reg", "add", r"HKCU\Control Panel\Desktop", "/v", "LogPixels", "/t",
                        "REG_DWORD", "/d", str(dpi), "/f"], check=True, stdout=log, stderr=log, timeout=60)
                sp.run(["wineserver", "-w"], check=True, timeout=30)
            receiver = sp.Popen(["stdbuf", "-oL", "xev", "-geometry", "1280x800+0+0", "-bw", "0",
                                 "-name", RECEIVER, "-event", "button", "-1"], stdout=events, stderr=log)
            wait_window(receiver, RECEIVER)
            expected = []

            def recorded():
                return received((folder / "receiver.log").read_text(encoding="ascii"))

            def click(stage, name, x, y):
                px, py = x + left, y + top
                want_dialog = stage == "visible" and name in ("book", "stack")
                before = len(expected)
                ensure(recorded() == expected, "Late or extra click before " + name)
                ui("mousemove", px, py, "click", 1)
                if want_dialog:
                    wait_window(proc, PICKER, 8)
                else:
                    expected.extend(button_pair(px, py))
                    await_result(lambda: len(recorded()) >= len(expected), "Click did not pass through " + name)
                actual = recorded()
                dialog = PICKER in get("xwininfo", "-root", "-tree")
                csv_out.writerow([stage, name, px, py, len(actual) - before, int(dialog)])
                target.flush()
                ensure(actual == expected and dialog == want_dialog, "Wrong recipient at " + name)
                if dialog:
                    ui("key", "Escape")
                    await_result(lambda: PICKER not in get("xwininfo", "-root", "-tree"), "Picker stayed open")
                    ensure(proc.poll() is None, "Reader exited on Cancel")

            for row in probes[-2:]:
                click("before", *row)
            proc = sp.Popen(["wine", str(exe)], cwd=exe.parent, stdout=log, stderr=log)
            wait_window(proc, READER, 45)
            # The app registers a hidden 1 × 1 window before creating its
            # bitmap. Measure placement once, when the reader is mapped.
            visible = get(*VISIBLE_SEARCH, "^Mirelle .*Choose files$")
            ensure(len(visible.splitlines()) == 1, "Expected one visible reader")
            geometry = f"{side}x{side}+{left}+{top}"
            tree = get("xwininfo", "-root", "-tree")
            matches = [row for row in tree.splitlines() if READER in row]
            ensure(len(matches) == 1 and geometry in matches[0], f"Expected {geometry}, observed {matches}")
            for row in probes:
                click("visible", *row)
            _, x, y = probes[-2]
            ui("mousemove", left + x, top + y, "click", 3)
            sleep(.3)
            ui("key", "End", "Return")
            ensure(proc.wait(timeout=10) == 0, "Reader failed to quit")
            for row in probes[-2:]:
                click("after", *row)
            ensure(recorded() == expected and receiver.poll() is None, "Unexpected final receiver state")
        finally:
            if receiver is not None:
                receiver.terminate()
                receiver.wait(timeout=5)
            if prefix.exists():
                sp.run(["wineserver", "-k"], stderr=log, timeout=10)
                sp.run(["wineserver", "-w"], stderr=log, timeout=15)
            if proc is not None:
                proc.wait(timeout=10)


def audit(folder, dpi, art):
    (left, top, _), probes = points(dpi, art)
    expected, events = [], []
    for stage in ("before", "visible", "after"):
        for name, x, y in (probes if stage == "visible" else probes[-2:]):
            px, py = left + x, top + y
            dialog = stage == "visible" and name in ("book", "stack")
            if not dialog:
                events.extend(button_pair(px, py))
            expected.append([stage, name, str(px), str(py), "0" if dialog else "2", str(int(dialog))])
    with (folder / "clicks.csv").open(newline="") as file:
        rows = list(csv.reader(file))
    ensure(rows == [["stage", "point", "root_x", "root_y", "receiver_events", "picker"], *expected],
           "Incomplete or inconsistent click sequence")
    ensure(received((folder / "receiver.log").read_text(encoding="ascii")) == events, "Wrong underlying clicks")
    check_exit((folder / "wine.log").read_bytes(), "wine.log")
    print(f"{dpi} DPI. Six transparent targets, two picker activations and four control clicks passed.", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("zip", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--drawing", type=Path, default=Path("target/mirelle-art/cache/read.bgra"))
    parser.add_argument("--dpi", type=int, choices=SCALES)
    parser.add_argument("--inside", action="store_true", help=argparse.SUPPRESS)
    args = parser.parse_args()
    image = args.drawing.read_bytes()
    if args.inside:
        desktop(args.zip, args.out, args.dpi, image)
    else:
        args.out.mkdir(parents=True)
        for dpi in (args.dpi,) if args.dpi else SCALES:
            dest = args.out.resolve() / str(dpi)
            dest.mkdir()
            with TemporaryDirectory(prefix="mirelle-click-") as tmp:
                env = dict(os.environ, WINEPREFIX=str(Path(tmp) / "prefix"), WINEARCH="win64",
                           LC_ALL="C.UTF-8", WINEDEBUG="-all,err+module", WINEDLLOVERRIDES="mscoree,mshtml=",
                           MIRELLE_DISPOSABLE_DESKTOP="1", PARENT_DISPLAY=os.environ.get("DISPLAY", ""))
                sp.run(["xvfb-run", "-a", "-s", SERVER_ARGS, sys.executable, __file__,
                        str(args.zip.resolve()), str(dest), "--drawing", str(args.drawing.resolve()),
                        "--dpi", str(dpi), "--inside"], check=True, env=env, timeout=210)
            audit(dest, dpi, image)
