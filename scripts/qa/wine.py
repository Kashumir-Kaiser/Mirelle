#!/usr/bin/env python3
"""Run a trusted Mirelle build in disposable Wine/Xvfb and capture its actual windows.

Wine is used only for compatibility smoke tests. It cannot validate security,
installation or shell semantics on Windows 11. No real user input files are used.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import csv
import json
import os
from pathlib import Path
import re
import shutil
import subprocess as sp
import sys
from tempfile import TemporaryDirectory
from time import monotonic, sleep

# xsetroot exits before Wine opens its first connection. Keep this private
# display alive across the gap. xvfb-run still shuts it down on exit.
SERVER_ARGS = "-screen 0 1280x800x24 -nolisten tcp -noreset"
VISIBLE_SEARCH = ("xdotool", "search", "--onlyvisible", "--sync", "--name")


def check_exit(diagnostics, source):
    """A process can return zero before another Wine process faults at shutdown."""
    if re.search(rb"wine\.sh: line [0-9]+: [^\r\n]*unbound variable", diagnostics):
        raise ValueError(f"Launcher error in {source}. Preserve the log and repeat the full trial.")
    failure = re.search(rb"Unhandled (?:page fault|exception)|wine: Call [^\n]*unimplemented function",
                        diagnostics, re.IGNORECASE)
    if failure:
        kind = failure.group(0).decode("utf-8", "replace")[:120]
        raise ValueError(f"Wine fault in {source} ({kind}). Preserve the log and repeat the full trial.")


def check_trial(root):
    """A complete table cannot establish that the launcher finished successfully."""
    record = root / "runner-status.txt"
    log = root / "runner.log"
    if log.exists():
        check_exit(log.read_bytes(), log)
    if record.exists() and (record.read_bytes() != b"started\nreturned 0\n" or not log.is_file()):
        raise ValueError(f"Missing or unsuccessful desktop launcher exit in {root}.")


def run(*args, **opts):
    return sp.run(args, check=True, text=True, **opts)


def get(*args):
    # Enumerating while a dialog is being destroyed can briefly report a
    # vanished XID. Retry only the passive read, never the user interaction.
    for attempt in range(5):
        probe = sp.run(args, text=True, capture_output=True, timeout=5)
        if probe.returncode == 0:
            return probe.stdout
        print(f"{args[0]} attempt {attempt + 1} exited {probe.returncode}. {probe.stderr.strip()}",
              file=sys.stderr, flush=True)
        vanished = (args[0] == "xwininfo" and
                    any(msg in probe.stderr for msg in ("Bad Drawable", "Bad Window")))
        # xdotool can combine a search and an action. Only this exact
        # read-only command with one title argument is safe to repeat.
        vanished |= args[:-1] == VISIBLE_SEARCH and "BadWindow" in probe.stderr
        if attempt == 4 or not vanished:
            raise sp.CalledProcessError(probe.returncode, args, probe.stdout, probe.stderr)
        sleep(0.03)


def ui(*args):
    run("xdotool", *map(str, args))


def grab(out, title):
    sleep(0.25)
    run("ffmpeg", "-nostdin", "-y", "-loglevel", "error", "-f", "x11grab",
        "-video_size", "1280x800", "-i", os.environ["DISPLAY"],
        "-frames:v", "1", "-threads", "1", str(out / f"{title}.png"))
    (out / f"{title}.txt").write_text(get("xwininfo", "-root", "-tree"))


def wait_window(proc, name, timeout=20):
    end = monotonic() + timeout
    while monotonic() <= end:
        if proc.poll() is not None:
            raise RuntimeError(f"Exited early with {proc.returncode}")
        if name in get("xwininfo", "-root", "-tree"):
            return
        sleep(0.10)
    raise TimeoutError(f"No window for {name}")


def observe_shell(interval, cycle, snapshot, events, samples):
    """Poll on one absolute clock while an independent thread drives the UI."""
    actions = csv.writer(events)
    actions.writerow(("step", "interval_s", "started_s", "picker_s", "dismissed_s"))
    zero = monotonic()
    base = snapshot(zero)
    # Include one whole interval after the initial observation. Never move
    # a future deadline on account of a slow sample, CSV write or picker.
    anchor = monotonic()
    stats = csv.DictWriter(samples, fieldnames=["scheduled_s", *base])
    stats.writeheader()

    def record(n, row):
        stats.writerow(dict(scheduled_s=n, **row))
        samples.flush()
        if row["children"]:
            raise RuntimeError("Unexpected shell descendant")
        if not n <= row["seconds"] < n + 1:
            raise RuntimeError(f"Shell observation outside second {n}")

    def interact(i):
        started, opened, closed = cycle()
        actions.writerow((i, interval, started-zero, opened-zero, closed-zero))
        events.flush()
        if closed >= zero + (i+1) * interval:
            raise RuntimeError("Interaction overran the next slot")

    record(0, base)
    with ThreadPoolExecutor(max_workers=1) as pool:
        for i in range(48):
            # Each action starts after the boundary sample. It has no
            # access to the sampler, the process counters or their file.
            action = pool.submit(interact, i)
            for n in range(i * interval + 1, (i+1) * interval + 1):
                wait = anchor + n - monotonic()
                if wait > 0:
                    sleep(wait)
                # A wake-up a few ms late still belongs to this second.
                # An entire lost slot is fatal and cannot be backfilled.
                record(n, snapshot(zero))
                if action.done():
                    action.result()
            action.result()


def shell_series(proc, out, interval):
    """Keep the packaged reader alive across 48 picker/cancel cycles.

    No real file is sent to a Wine broker. The worker series is an independent
    measurement. Retain one sample per second even during interactions.
    """
    import psutil
    from counters import snapshot
    from summarize import shell, shell_modules

    process = psutil.Process(proc.pid)
    title = "Choose local PDFs"
    reader = "Mirelle · Choose files"
    observed = set()
    checkpoints = {}

    def modules(stage):
        # Report module names only. The Linux compatibility process can
        # load system codecs unrelated to the Mirelle worker.
        names = sorted({Path(m.path).name for m in process.memory_maps()
                        if m.path.lower().endswith((".exe", ".dll"))})
        # A successful first snapshot cannot stand in for a missing last one.
        shell_modules(names)
        checkpoints[stage] = names
        observed.update(names)

    def cycle():
        if proc.poll() is not None:
            raise RuntimeError("Shell terminated early")
        started = monotonic()
        ui("mousemove", 123, 705, "click", 1)
        wait_window(proc, title)
        opened = monotonic()
        ui("key", "Escape")
        deadline = opened + 15
        while monotonic() < deadline:
            tree = get("xwininfo", "-root", "-tree")
            if title not in tree and reader in tree:
                return started, opened, monotonic()
            sleep(0.05)
        raise RuntimeError("Dismissal did not restore the reader")

    modules("before")
    cycle()  # warm-up includes common dialog initialization
    sleep(1)
    modules("warmed")
    with (out / "shell-events.csv").open("x", newline="", encoding="utf-8") as events, \
         (out / "shell-samples.csv").open("x", newline="", encoding="utf-8") as samples:
        observe_shell(interval, cycle, lambda zero: snapshot(process, zero), events, samples)
    modules("end")
    listing = {"observed_pe_modules": sorted(observed), "source": "Wine/Linux process maps",
               "checkpoints": checkpoints}
    (out / "shell-modules.json").write_text(json.dumps(listing, indent=2) + "\n", encoding="utf-8")
    summary = shell(out)
    text = json.dumps(summary, indent=2)
    (out / "shell.json").write_text(text + "\n", encoding="utf-8")
    print(text, flush=True)


def desktop(args):
    out = args.out
    run("xsetroot", "-solid", "#5a738b")
    env = dict(os.environ)
    if args.control:
        env["MIRELLE_LAB_BASELINE"] = "1"
    with (out / "wine.log").open("w") as log:
        if args.first_launch:
            # Separate Wine's own OS setup from the first Mirelle launch.
            # No prior reader, files, or commands from the archive are run.
            setup = monotonic()
            run("wine", "cmd.exe", "/d", "/c", "exit", "0", env=env,
                stdout=log, stderr=log, timeout=90)
            # Debian Wine's own USER32 imports zlib1.dll. An unpacked
            # installation may leave this system dependency outside the
            # prefix. Use its packaged copy only in the disposable OS.
            env.pop("WINEPATH", None)
            system = Path(env["WINEPREFIX"]) / "drive_c/windows/system32"
            library = system / "zlib1.dll"
            if not library.exists() and env.get("WINELOADER"):
                wine_root = Path(env["WINELOADER"]).parent.parent
                source = wine_root / "x86_64-linux-gnu/wine/x86_64-windows/zlib1.dll"
                if source.is_file():
                    with source.open("rb") as src, library.open("xb") as dst:
                        shutil.copyfileobj(src, dst)
            # Check the OS without any developer search path before timing.
            run("wine", "cmd.exe", "/d", "/c", "exit", "0", env=env,
                stdout=log, stderr=log, timeout=45)
            setup_ms = (monotonic() - setup) * 1000
        started = monotonic()
        proc = sp.Popen(["wine", str(args.exe)], cwd=args.exe.parent, env=env, stdout=log, stderr=log)
        try:
            name = "Mirelle · Window baseline" if args.control == "bare" else "Mirelle · Choose files"
            wait_window(proc, name, 45)
            if args.first_launch:
                visible = monotonic()
                ui("mousemove", 123, 705, "click", 1)
                wait_window(proc, "Choose local PDFs")
                picker = monotonic()
                ui("key", "Escape")
                sleep(0.25)
                timings = dict(setup_ms=setup_ms, reader_ms=(visible-started)*1000,
                               picker_ms=(picker-started)*1000)
                (out / "first-launch.json").write_text(json.dumps(timings, allow_nan=False))
            grab(out, "idle")
            if args.shell_interval:
                shell_series(proc, out, args.shell_interval)
            if args.idle:
                from counters import idle
                idle(proc.pid, out / "counter-trace", args.idle, args.warmup)
                grab(out, "settled")
            ui("mousemove", 123, 705, "click", 3)
            if args.control:
                # The dedicated baseline programs exit immediately on right click.
                if proc.wait(timeout=10) != 0:
                    raise RuntimeError("Control did not close normally")
                return
            grab(out, "menu")
            ui("key", "Escape")
            sleep(0.15)
            ui("mousemove", 123, 705, "click", 1)
            wait_window(proc, "Choose local PDFs")
            grab(out, "choose")
            ui("key", "Escape")
            sleep(0.25)
            if proc.poll() is not None:
                raise RuntimeError("Picker cancellation terminated the app")
            if args.full:
                ui("mousemove", 123, 705, "click", 3)
                sleep(0.3)
                ui("key", "End", "Up", "Return")
                wait_window(proc, "Diagnostics")
                grab(out, "diagnostics")
                ui("key", "Escape")
                sleep(0.35)
            ui("mousemove", 123, 705, "click", 3)
            sleep(0.25)
            ui("key", "End", "Return")
            if proc.wait(timeout=10) != 0:
                raise RuntimeError("Application exit was unsuccessful")
        except Exception as error:
            try:
                grab(out, "error")
            except (OSError, sp.SubprocessError) as capture:
                error.add_note(f"Could not capture the failing desktop. {capture}")
            raise
        finally:
            sp.run(["wineserver", "-k"], stderr=log, timeout=10)
            sp.run(["wineserver", "-w"], stderr=log, timeout=15)
            proc.wait(timeout=10)


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("exe", type=Path)
    ap.add_argument("out", type=Path)
    ap.add_argument("--inside", action="store_true", help=argparse.SUPPRESS)
    ap.add_argument("--first-launch", action="store_true", help="Time first activation on a newly initialized Wine OS")
    ap.add_argument("--full", action="store_true")
    ap.add_argument("--control", choices=["bare", "still"], help="Only for the two QA baseline binaries")
    ap.add_argument("--idle", type=int, default=0)
    ap.add_argument("--warmup", type=int, default=60)
    ap.add_argument("--shell-interval", type=int, default=0, metavar="SECONDS",
                    help="48 picker cycles in the same shell. 600 seconds runs for eight hours.")
    a = ap.parse_args()
    if a.control and (a.full or a.shell_interval or a.first_launch):
        ap.error("Baseline controls support idle observations only")
    if a.shell_interval and not 4 <= a.shell_interval <= 600:
        ap.error("Use an interval from 4 to 600 seconds")
    a.exe = a.exe.resolve(strict=True)
    a.out = a.out.resolve()
    a.out.mkdir(parents=True, exist_ok=True)
    if a.inside:
        desktop(a)
    else:
        with TemporaryDirectory(prefix="mirelle-wine-") as root:
            env = dict(os.environ, WINEPREFIX=str(Path(root) / "prefix"),
                       WINEARCH="win64", WINEDLLOVERRIDES="mscoree,mshtml=",
                       WINEDEBUG=os.environ.get("WINEDEBUG", "-all,err+module"))
            env.pop("TMPDIR", None)
            run("xvfb-run", "-a", "-s", SERVER_ARGS,
                sys.executable, __file__, *sys.argv[1:], "--inside", env=env,
                timeout=110 + (135 if a.first_launch else 0) + a.idle + a.warmup + a.shell_interval * 48)
        check_exit((a.out / "wine.log").read_bytes(), "wine.log")
        print(f"Wine smoke passed. Captures in {a.out}")
