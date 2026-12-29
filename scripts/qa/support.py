"""UX18 and D06. Drive the portable build's diagnostics on a disposable Wine desktop.

Use a fresh prefix and the supplied synthetic fault only. A read-only Win32 client
reports the selected control, checkbox and actual JSON Lines in the preview.
A refused export is checked for safe handling and is never called a successful export.
"""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import select
import subprocess as sp
import sys
from tempfile import TemporaryDirectory
from time import monotonic, sleep
from zipfile import ZipFile

from summarize import ensure
from wine import SERVER_ARGS, VISIBLE_SEARCH, check_exit, get, ui, wait_window

DETAIL, LOG, EXPORT, CLEAR, KEEP, MAIN = 148, 149, 150, 151, 133, 105
SAVE = "Choose a new name"
READER = "Mirelle · Choose files"
HEADER = dict(v=1, build="0.1.0", detailed=False, dropped=0)
FAULT = dict(v=1, seq=1, attempt=0, event="shell.fault", op="none", result="error",
             code="PREFS", elapsed="na")
CANARY = "QA-private-4189"
# Only these errors can be present while no document has been chosen.
STARTUP = {"PREFS", "ACCESS", "NOT_LOCAL", "ISOLATION"}


def serialize(items):
    return "".join(json.dumps(item, separators=(",", ":")) + "\n" for item in items)


def parse_snapshot(raw, enabled):
    """Accept only the precise schema and events under test. Never record arbitrary text."""
    ensure(raw.isascii() and raw.endswith("\n") and "\r" not in raw and CANARY not in raw,
           "Unexpected preview encoding or private marker")
    items = [json.loads(line) for line in raw.splitlines()]
    ensure(items and type(enabled) is bool and serialize(items[:1]) == serialize([dict(HEADER, detailed=enabled)]),
           "Incorrect session header")
    ensure(serialize(items) == raw, "Unexpected serialization")
    details, codes = [], []
    for row in items[1:]:
        ensure(type(row) is dict, "Unexpected preview line")
        if "seq" in row:
            ensure(enabled and serialize([row]) == serialize([FAULT]) and not details, "Unexpected detailed event")
            details.append(row)
        else:
            ensure(not details and set(row) == {"code", "count"} and row["code"] in STARTUP and
                   type(row["count"]) is int and 1 <= row["count"] <= 2, "Unexpected error record")
            codes.append(row)
    return dict(detail=enabled, codes=codes, events=details, sha256=sha256(raw.encode()).hexdigest())


def merge_fault(codes):
    if codes and codes[-1]["code"] == "PREFS":
        return [*codes[:-1], dict(code="PREFS", count=codes[-1]["count"] + 1)]
    return [*codes, dict(code="PREFS", count=1)]


def audit(record, steps):
    """Check focus, opt-in, cancellation, refusal, confirmation and two kinds of restart."""
    ensure(record["steps"] == steps, "Journal and final record disagree")
    for name in ("exe_sha256", "zip_sha256", "probe_sha256"):
        value = record[name]
        ensure(len(value) == 64 and all(ch in "0123456789abcdef" for ch in value), "Missing artifact hash")
    ensure(steps and "codes" in steps[0], "Missing first launch")
    base = steps[0]["codes"]
    ensure(base in ([], [dict(code="NOT_LOCAL", count=1)], [dict(code="ACCESS", count=1)],
                    [dict(code="ISOLATION", count=1)]), "Unexpected startup fault")
    first = [dict(code="PREFS", count=1), *base]
    codes = merge_fault(first)
    expected = []

    def page(name, focus, detail, errors, events=(), notice="none"):
        raw = serialize([dict(HEADER, detailed=detail), *errors, *events])
        expected.append(dict(step=name, view="log", focus=focus, notice=notice, **parse_snapshot(raw, detail)))

    def prompt(name, focus):
        expected.append(dict(step=name, view="confirm", focus=focus))

    page("first launch", DETAIL, False, base)
    page("unreadable preferences", DETAIL, False, first)
    page("opt in", DETAIL, True, first)
    page("failed preference save", DETAIL, True, codes, [FAULT])
    page("focus preview", LOG, True, codes, [FAULT])
    page("focus clear", CLEAR, True, codes, [FAULT])
    prompt("safe default", KEEP)
    page("keep", DETAIL, True, codes, [FAULT])
    page("focus export", EXPORT, True, codes, [FAULT])
    page("cancel export", EXPORT, True, codes, [FAULT])
    notice = steps[len(expected)]["notice"] if len(steps) > len(expected) else None
    ensure((record["export"], notice) in {("exact", "saved"), ("refused", "unavailable"),
                                        ("refused", "failed"), ("refused", "streams")},
           "Export status does not match the notice")
    page("save attempt", EXPORT, True, codes, [FAULT], notice)
    page("opt out", DETAIL, False, codes)
    page("opt back in", DETAIL, True, codes)
    prompt("clear again", KEEP)
    prompt("select clear", MAIN)
    page("confirmed clear", CLEAR, True, [], notice="cleared")
    page("reopen", DETAIL, True, [])
    page("relaunch", DETAIL, False, base)
    ensure(serialize(steps) == serialize(expected), "Unexpected controls, log entries or focus sequence")
    return dict(launches=3, observations=len(steps), export=record["export"], startup=base)


def inspect_run(folder):
    result = json.loads((folder / "support.json").read_text(encoding="ascii"))
    rows = [json.loads(s) for s in (folder / "steps.jsonl").read_text(encoding="ascii").splitlines()]
    return audit(result, rows)


def desktop(package, output):
    prefix = Path(os.environ["WINEPREFIX"])
    ensure(os.environ.get("MIRELLE_DISPOSABLE_DESKTOP") == "1" and
           os.environ["DISPLAY"] != os.environ.get("PARENT_DISPLAY") and
           prefix.name == "prefix" and not prefix.exists(), "Missing fresh private desktop")
    work = prefix.parent
    # Use the same prefix-local volume for the portable app, state and export.
    # The broker's normal volume, identity and access checks stay in effect.
    with (output / "setup.log").open("x") as setup:
        sp.run(["wine", "cmd.exe", "/d", "/c", "exit", "0"], check=True, timeout=75,
               stdout=setup, stderr=setup)
        sp.run(["wineserver", "-w"], check=True, timeout=25, stderr=setup)
    install = prefix / "drive_c" / "Local test"
    with ZipFile(package) as kit:
        kit.extractall(install)
    exe, = install.glob("*/Mirelle.exe")
    helper = work / "support-probe.exe"
    sp.run(["x86_64-w64-mingw32-gcc", "-std=c11", "-O2", "-Wall", "-Wextra", "-Werror",
            Path(__file__).with_name("support_probe.c"), "-luser32", "-o", helper], check=True)
    result = dict(zip_sha256=sha256(package.read_bytes()).hexdigest(),
                  exe_sha256=sha256(exe.read_bytes()).hexdigest(),
                  probe_sha256=sha256(helper.read_bytes()).hexdigest(), steps=[])
    proc = None
    with (output / "wine.log").open("x") as log, (output / "steps.jsonl").open("x") as journal:
        observer = sp.Popen(["wine", helper], stdin=sp.PIPE, stdout=sp.PIPE, stderr=log)

        def check(state, focus=None, *, detail=None, notices=None, step=None):
            stop = monotonic() + 12
            while True:
                ensure(proc.poll() is None, "Reader exited unexpectedly")
                observer.stdin.write(b"?")
                observer.stdin.flush()
                ensure(select.select([observer.stdout], [], [], 12)[0], "No observer response")
                line = observer.stdout.readline()
                ensure(line.endswith(b"\n"), f"Observer stopped with status {observer.poll()}")
                status, _, encoded = line.decode("ascii").rstrip("\r\n").partition("\t")
                raw = bytes.fromhex(encoded).decode("ascii")
                fields = status.split()
                if (fields and fields[0] == state and
                        (focus is None or int(fields[1]) == focus) and
                        (detail is None or (int(fields[2]) == int(detail) and raw and
                                            fields[4:] == ["enabled", "active", "front", "other"])) and
                        (not notices or fields[3] in notices)):
                    break
                if monotonic() > stop:
                    raise RuntimeError(f"Expected {state} focus {focus}, detail {detail}, got {status}")
                sleep(.06)
            if step:
                row = dict(step=step, view=state, focus=focus)
                if state == "log":
                    row.update(notice=fields[3], **parse_snapshot(raw, detail))
                print(json.dumps(row), file=journal, flush=True)
                result["steps"].append(row)
            return raw

        def launch():
            nonlocal proc
            proc = sp.Popen(["wine", exe], cwd=exe.parent, stdout=log, stderr=log)
            wait_window(proc, READER, 60)
            ensure(len(get(*VISIBLE_SEARCH, "^Mirelle .*Choose files$").splitlines()) == 1, "No visible reader")

        def menu(up):
            ui("mousemove", 123, 705, "click", 3)
            check("menu")
            ui("key", "End", *(["Up"] * up), "Return")

        def open_log(step, detail):
            menu(1)
            return check("log", DETAIL, detail=detail, step=step)

        def close():
            ui("key", "Escape")
            check("hidden")

        def quit_reader():
            menu(0)
            ensure(proc.wait(timeout=15) == 0, "Reader did not close normally")

        def save_dialog():
            ui("key", "Return")
            wait_window(proc, SAVE)
            ensure(len(get(*VISIBLE_SEARCH, "^" + SAVE + "$").splitlines()) == 1, "Save picker did not open")
            check("picker")

        try:
            launch()
            original = open_log("first launch", False)
            close()
            quit_reader()
            root, = (prefix / "drive_c/users").glob("*/AppData/Local/Mirelle")
            ensure(not any(p.is_file() for p in root.rglob("*")), "Unrequested persistent state at first exit")
            config = root / "LocalState/settings.v1"
            # A directory occupying the preference name is unreadable as a settings file.
            # The canary must survive the attempted atomic rename without entering the log.
            config.mkdir()
            marker = config / CANARY
            marker.write_bytes(b"synthetic")
            dest = prefix / "drive_c" / CANARY
            dest.mkdir()
            launch()
            open_log("unreadable preferences", False)
            ui("key", "space")
            check("log", DETAIL, detail=True, step="opt in")
            close()
            menu(2)  # change reduced motion, provoking a real preference write failure
            check("hidden")
            detail = open_log("failed preference save", True)
            ui("key", "Tab")
            check("log", LOG, detail=True, step="focus preview")
            ui("key", "Tab")
            check("log", CLEAR, detail=True, step="focus clear")
            ui("key", "Return")
            check("confirm", KEEP, step="safe default")
            ui("key", "Return")
            ensure(check("log", DETAIL, detail=True, step="keep") == detail, "Keep changed the log")
            ui("key", "shift+Tab")
            check("log", EXPORT, detail=True, step="focus export")
            save_dialog()
            ui("key", "Escape")
            ensure(check("log", EXPORT, detail=True, step="cancel export") == detail,
                   "Cancelled export changed the log")
            ensure(not list(prefix.rglob("*.jsonl")), "Export written after cancellation")
            save_dialog()
            ui("key", "ctrl+a")
            ui("type", "--delay", 18, "C:\\" + CANARY + "\\review.jsonl")
            check("destination")
            ui("key", "Return")
            after = check("log", EXPORT, detail=True, notices={"saved", "failed", "unavailable", "streams"},
                          step="save attempt")
            ensure(after == detail, "Export created a recursive diagnostic")
            file = dest / "review.jsonl"
            files = list(prefix.rglob("*.jsonl"))
            success = result["steps"][-1]["notice"] == "saved"
            if success:
                ensure(files == [file] and file.read_bytes() == detail.encode(), "Saved bytes differ from preview")
            else:
                ensure(not files and not list(dest.iterdir()), "Refused export left a file")
            result["export"] = "exact" if success else "refused"
            ui("key", "Tab")
            check("log", DETAIL, detail=True)
            ui("key", "space")
            check("log", DETAIL, detail=False, step="opt out")
            ui("key", "space")
            check("log", DETAIL, detail=True, step="opt back in")
            ui("key", "Tab", "Tab", "Return")
            check("confirm", KEEP, step="clear again")
            ui("key", "shift+Tab")
            check("confirm", MAIN, step="select clear")
            ui("key", "Return")
            check("log", CLEAR, detail=True, notices={"cleared"}, step="confirmed clear")
            close()
            open_log("reopen", True)
            close()
            quit_reader()
            ensure(marker.read_bytes() == b"synthetic", "Overwrote the settings directory")
            config.rename(root / "LocalState" / CANARY)
            launch()
            ensure(open_log("relaunch", False) == original, "Session state survived exit")
            close()
            quit_reader()
            ensure([p for p in root.rglob("*") if p.is_file()] == [root / "LocalState" / CANARY / CANARY],
                   "Unexpected file persisted in the application state folders")
            if success:
                ensure(file.read_bytes() == after.encode(), "Clear or exit modified the approved export")
            (output / "support.json").write_text(json.dumps(result, indent=2) + "\n", encoding="ascii")
        finally:
            observer.stdin.close()
            observer.stdout.close()
            if observer.poll() is None:
                try:
                    observer.wait(timeout=5)
                except sp.TimeoutExpired:
                    observer.terminate()
                    observer.wait(timeout=5)
            if prefix.exists():
                sp.run(["wineserver", "-k"], stderr=log, timeout=10)
                sp.run(["wineserver", "-w"], stderr=log, timeout=15)
            if proc is not None:
                proc.wait(timeout=10)
        ensure(observer.returncode == 0, "Observer failed to exit cleanly")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("zip", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--inside", action="store_true", help=argparse.SUPPRESS)
    args = parser.parse_args()
    if args.inside:
        desktop(args.zip, args.out)
    else:
        args.out.mkdir(parents=True)
        with TemporaryDirectory(prefix="mirelle-support-") as tmp:
            env = dict(os.environ, WINEPREFIX=str(Path(tmp) / "prefix"), WINEARCH="win64",
                       LC_ALL="C.UTF-8", WINEDEBUG="-all,err+module", WINEDLLOVERRIDES="mscoree,mshtml=",
                       MIRELLE_DISPOSABLE_DESKTOP="1", PARENT_DISPLAY=os.environ.get("DISPLAY", ""))
            sp.run(["xvfb-run", "-a", "-s", SERVER_ARGS, sys.executable, __file__,
                    str(args.zip.resolve()), str(args.out.resolve()), "--inside"],
                   check=True, env=env, timeout=300)
        for name in ("setup.log", "wine.log"):
            check_exit((args.out / name).read_bytes(), name)
        observation = inspect_run(args.out)
        print("Diagnostics", observation, flush=True)
        ensure(observation["export"] == "exact", "Export did not complete. See the recorded refusal.")
