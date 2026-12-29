"""Record the scheduling context around an isolated Linux workload session.

These aggregate CPU times cover all work on the selected logical processors.
The visible cgroup can contain other processes. Neither source attributes a
delay to a particular job. Never remove a trial or rescale a latency using them.
"""
from contextlib import contextmanager
import json
import math
import os
from pathlib import Path
import sys
import time

import psutil

FIELDS = ("busy", "idle", "iowait", "steal")
GROUP = ("nr_periods", "nr_throttled", "throttled_usec")


def require(condition, msg):
    if not condition:
        raise ValueError("Linux session context. " + msg)


def read_cpus(cpus, times):
    # Linux guest and guest_nice are already included in user and nice.
    return {str(i): dict(busy=times[i].user + times[i].nice + times[i].system +
                          times[i].irq + times[i].softirq, idle=times[i].idle,
                          iowait=times[i].iowait, steal=times[i].steal) for i in sorted(cpus)}


def snapshot():
    require(sys.platform.startswith("linux"), "Requested outside Linux.")
    group = Path("/sys/fs/cgroup")
    quota, period = (group / "cpu.max").read_text(encoding="ascii").split()
    counters = dict(line.split() for line in (group / "cpu.stat").read_text(encoding="ascii").splitlines())
    return dict(cpus=read_cpus(os.sched_getaffinity(0), psutil.cpu_times(percpu=True)),
                quota_us=None if quota == "max" else int(quota), period_us=int(period),
                cgroup={field: int(counters[field]) for field in GROUP},
                observer_cpu_s=time.process_time(), monotonic_s=time.monotonic())


def between(start, end):
    def diff(a, b):
        require(all(type(v) in (float, int) and math.isfinite(v) and v >= 0 for v in (a, b)),
                "Invalid clock.")
        # Per-CPU iowait can move backwards on Linux. Do not silently
        # substitute zero or reassign the time to another category.
        require(b >= a, "Counter regressed.")
        return b - a

    for point in (start, end):
        require(set(point) == {"cpus", "period_us", "quota_us", "cgroup", "observer_cpu_s", "monotonic_s"},
                "Unexpected schema.")
        require(point["cpus"] and all(k.isascii() and k.isdigit() and str(int(k)) == k for k in point["cpus"]),
                "Invalid CPU set.")
        require(set(point["cgroup"]) == set(GROUP)
                and all(type(v) is int and v >= 0 for v in point["cgroup"].values()), "Invalid cgroup counts.")
        require(type(point["period_us"]) is int and point["period_us"] > 0
                and (point["quota_us"] is None or type(point["quota_us"]) is int and point["quota_us"] > 0),
                "Invalid period or quota.")
    require(start["cpus"].keys() == end["cpus"].keys(), "Affinity changed.")
    require(start["quota_us"] == end["quota_us"] and start["period_us"] == end["period_us"], "Quota changed.")
    duration = diff(start["monotonic_s"], end["monotonic_s"])
    require(duration > 0, "Empty interval.")
    delta = {k: diff(start["cgroup"][k], end["cgroup"][k]) for k in GROUP}
    per_cpu = {}
    totals = dict.fromkeys(FIELDS, 0.)
    for idx, previous in start["cpus"].items():
        later = end["cpus"][idx]
        require(set(previous) == set(later) == set(FIELDS), "Missing CPU times.")
        values = {k: diff(previous[k], later[k]) for k in FIELDS}
        total = sum(values.values())
        require(total > 0, "No measured time on a selected CPU.")
        per_cpu[idx] = {k: v * 100 / total for k, v in values.items()}
        for k in FIELDS:
            totals[k] += values[k]
    return dict(elapsed_s=duration, observer_cpu_s=diff(start["observer_cpu_s"], end["observer_cpu_s"]),
                quota_cores=start["quota_us"] / start["period_us"] if start["quota_us"] else None,
                cgroup=delta, selected_times_s=totals, per_cpu_percent=per_cpu,
                selected_percent={k: v * 100 / sum(totals.values()) for k, v in totals.items()})


@contextmanager
def recording(path):
    """Keep the raw counters even when the workload returns a failure."""
    if path is None:
        yield
        return
    with path.open("x", encoding="utf-8") as stream:
        start = snapshot()
        try:
            yield
        finally:
            end = snapshot()
            end["monotonic_s"] -= start["monotonic_s"]
            start["monotonic_s"] = 0
            json.dump(dict(start=start, end=end), stream, indent=2, allow_nan=False)
            stream.write("\n")


def inspect(path):
    with path.open(encoding="utf-8") as stream:
        raw = json.load(stream)
    require(set(raw) == {"start", "end"}, "Missing start or end of session.")
    return between(raw["start"], raw["end"])
