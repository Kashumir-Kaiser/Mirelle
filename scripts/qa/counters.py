"""External resource sampler. No hooks, filenames, account names or content.

On Windows, target the running engineering or signed build by process ID.
A host-only Wine trace measures its Linux process and cannot meet native gates.
"""
import argparse
import csv
import ctypes as ct
import json
from math import isfinite
import os
from pathlib import Path
import platform
from statistics import median
from time import monotonic, sleep

import psutil

MIB = 1048576


class Memory(ct.Structure):
    _fields_ = [("cb", ct.c_uint32), ("faults", ct.c_uint32)] + [
        (n, ct.c_size_t) for n in ("peak_ws", "ws", "peak_paged", "paged", "peak_np", "np",
                                   "pagefile", "peak_pagefile", "private_commit", "private_ws")
    ] + [("shared_commit", ct.c_uint64)]


class Native:
    def __init__(self):
        kernel = ct.WinDLL("kernel32.dll", use_last_error=True)
        psapi = ct.WinDLL("psapi.dll", use_last_error=True)
        user = ct.WinDLL("user32.dll", use_last_error=True)
        self.open = kernel.OpenProcess
        self.open.argtypes = (ct.c_uint32, ct.c_int, ct.c_uint32)
        self.open.restype = ct.c_void_p
        self.close = kernel.CloseHandle
        self.close.argtypes = (ct.c_void_p,)
        self.query = psapi.GetProcessMemoryInfo
        self.query.argtypes = (ct.c_void_p, ct.POINTER(Memory), ct.c_uint32)
        self.gui = user.GetGuiResources
        self.gui.argtypes = (ct.c_void_p, ct.c_uint32)
        self.gui.restype = ct.c_uint32
        if ct.sizeof(Memory) != 96:
            raise RuntimeError("Use 64-bit Python on Windows 11.")

    def sample(self, pid, gui):
        handle = self.open(0x0400 | 0x0010, False, pid)  # QUERY_INFORMATION | VM_READ
        if not handle:
            raise ct.WinError(ct.get_last_error())
        try:
            memory = Memory(cb=ct.sizeof(Memory))
            if not self.query(handle, ct.byref(memory), ct.sizeof(memory)):
                raise ct.WinError(ct.get_last_error())
            info = dict(private_ws=memory.private_ws, private_commit=memory.private_commit)
            if gui:
                info.update(gdi=self.gui(handle, 0), user=self.gui(handle, 1))
            return info
        finally:
            self.close(handle)


WIN = Native() if os.name == "nt" else None


def tree_memory(process, children):
    if not WIN:
        return "", "", ""
    root = WIN.sample(process.pid, False)
    commit = 0
    for p in children:
        try:
            commit += WIN.sample(p.pid, False)["private_commit"]
        except OSError as error:
            # OpenProcess on an already retired PID returns INVALID_PARAMETER.
            # An access refusal is a real error, even if a child just exited.
            if getattr(error, "winerror", None) == 87 and not p.is_running():
                raise ProcessLookupError("Child ended during memory query") from error
            raise
    return root["private_ws"], root["private_commit"], commit


def snapshot(proc, start):
    if not proc.is_running():
        raise RuntimeError("Mirelle exited during the trial")
    with proc.oneshot():
        times = proc.cpu_times()
        io = proc.io_counters()
        handles = proc.num_handles() if WIN else proc.num_fds()
        result = dict(seconds=round(monotonic() - start, 5), cpu_s=times.user + times.system,
                      rss=proc.memory_info().rss, handles_or_fds=handles, threads=proc.num_threads(),
                      reads=io.read_count, writes=io.write_count, children=len(proc.children(recursive=True)))
    if WIN:
        result.update(WIN.sample(proc.pid, True))
    return result


def idle_record(rows, *, lane, os_build, mode, scale, warm_s):
    """Recompute an idle record from raw counters, independent of the local OS."""
    if (lane not in ("Windows", "Wine/Linux") or not os_build or
            mode not in ("visible", "hidden", "locked") or scale not in (100, 125, 150, 175, 200)
            or not isinstance(warm_s, int) or warm_s < 0 or len(rows) < 2):
        raise ValueError("Invalid idle trace metadata or no observation period")
    native = lane == "Windows"
    integral = ["threads", "rss", "handles_or_fds", "children", "reads", "writes"]
    if native:
        integral.extend(["private_ws", "private_commit", "gdi", "user"])
    samples = []
    deadlines = any("scheduled_s" in row for row in rows)
    for index, row in enumerate(rows):
        s = {k: int(row[k]) for k in integral}
        s.update(seconds=float(row["seconds"]), cpu_s=float(row["cpu_s"]))
        if (not all(isfinite(x) and x >= 0 for x in s.values()) or
                not min(s["threads"], s["handles_or_fds"], s["rss"])):
            raise ValueError("Invalid resource sample")
        if native and min(s["gdi"], s["user"], s["private_ws"], s["private_commit"]) == 0:
            raise ValueError("Native counters not available for the entire interval")
        if (deadlines and str(row.get("scheduled_s")) != str(index)) or (
                (native or deadlines) and not index <= s["seconds"] < index + 1):
            raise ValueError(f"Missing or misplaced idle reading at second {index}")
        if samples and (s["seconds"] <= samples[-1]["seconds"] or any(
                s[k] < samples[-1][k] for k in ("cpu_s", "reads", "writes"))):
            raise ValueError("Non-monotonic time or process counter")
        samples.append(s)
    first, last = samples[0], samples[-1]
    elapsed = last["seconds"] - first["seconds"]
    if deadlines and round(elapsed, 5) < len(samples) - 1:
        raise ValueError("Shortened idle observation span")

    def diff(key):
        return last[key] - first[key]

    result = dict(lane=lane, os_build=os_build, mode=mode, scale=scale, warm_s=warm_s,
                  duration_s=elapsed, samples=len(samples),
                  cpu_percent_one_core=100 * diff("cpu_s") / elapsed,
                  reads=diff("reads"), writes=diff("writes"), handles_delta=diff("handles_or_fds"),
                  max_children=max(s["children"] for s in samples),
                  max_interval=max(b["seconds"] - a["seconds"] for a, b in zip(samples, samples[1:])),
                  median_rss_mib=median(r["rss"] for r in samples) / MIB)
    if native:
        result.update(median_private_ws_mib=median(s["private_ws"] for s in samples) / MIB,
                      max_private_commit_mib=max(s["private_commit"] for s in samples) / MIB,
                      gdi_delta=diff("gdi"), user_delta=diff("user"))
    return result


def idle_gate(record):
    """Return no verdict outside the scope of B02. Never grant a host pass."""
    if (record["lane"] != "Windows" or record["mode"] != "visible" or record["scale"] != 100 or
            record["samples"] < 601 or record["warm_s"] < 60):
        return None
    duration = record["samples"] - 1
    if not duration <= round(record["duration_s"], 5) <= duration + .5 or record["max_interval"] > 1.5:
        raise ValueError("Invalid sample interval")
    return (record["max_children"] == 0 and record["median_private_ws_mib"] <= 16 and
            record["max_private_commit_mib"] <= 32 and record["cpu_percent_one_core"] < .1)


def idle(pid, dest, duration=600, warm=60, mode="visible", scale=100):
    if duration < 1 or warm < 0:
        raise ValueError("Use a positive duration and nonnegative warm-up.")
    proc = psutil.Process(pid)
    if WIN and proc.name().lower() != "mirelle.exe":
        raise ValueError("Select the Mirelle.exe process.")
    dest = Path(dest)
    dest.mkdir(exist_ok=False, parents=True)
    sleep(warm)
    start = monotonic()
    anchor = start
    samples = []
    with (dest / "idle.csv").open("x", encoding="utf8", newline="") as stream:
        for i in range(duration + 1):
            wait = anchor + i - monotonic()
            if wait > 0:
                sleep(wait)
            row = dict(scheduled_s=i, **snapshot(proc, start))
            if not samples:
                # File creation and the first process query take time. Start
                # the interval only after that observation is complete. Keep
                # every later deadline on this same clock to avoid drift.
                anchor = monotonic()
                writer = csv.DictWriter(stream, fieldnames=row)
                writer.writeheader()
            samples.append(row)
            writer.writerow(row)
            stream.flush()
    result = idle_record(samples, lane="Windows" if WIN else "Wine/Linux",
                         os_build=platform.version() if WIN else platform.release(),
                         mode=mode, scale=scale, warm_s=warm)
    text = json.dumps(result, indent=2)
    (dest / "idle.json").write_text(text + "\n", encoding="utf8")
    print(text, flush=True)
    if round(result["duration_s"], 5) < duration:
        raise RuntimeError("The interval between the first and last idle readings was too short")
    if result["max_children"]:
        raise RuntimeError("A descendant was present during the idle trial")
    if idle_gate(result) is False:
        raise RuntimeError("B02 exceeded. Keep this trace for investigation.")
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pid", type=int)
    parser.add_argument("out", type=Path)
    parser.add_argument("--seconds", type=int, default=600)
    parser.add_argument("--warmup", type=int, default=60)
    parser.add_argument("--mode", choices=["visible", "hidden", "locked"], default="visible")
    parser.add_argument("--scale", type=int, choices=[100, 125, 150, 175, 200], default=100)
    opts = parser.parse_args()
    idle(opts.pid, opts.out, opts.seconds, opts.warmup, opts.mode, opts.scale)

