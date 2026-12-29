"""B15. Prepare or audit paired readings taken on a physical Windows laptop.

This tool neither starts recordings nor changes system or application settings.
Enter positive discharged Wh measured over each interval by a calibrated meter
or validated battery telemetry. Leave the original readings with the lab record.
A field is never inferred from a missing value. See docs/benchmarks.md.
"""
import argparse
import csv
import json
from math import isfinite, sqrt
from pathlib import Path
import random
import re
from statistics import mean, stdev

CONTRASTS = {"resident": ("absent", "reading"), "motion": ("reduced", "enabled")}
N = 5
T_95_DF4 = 2.7764451051977987  # two-sided Student interval on five paired differences
ORDER = ["contrast", "pair", "order", "condition"]
FIELDS = ORDER + [
    "reading_id", "conditions_id", "meter_id", "matched", "on_battery", "seconds",
    "discharged_wh", "resolution_wh", "error_bound_wh", "drift_bound_w", "system_cpu_s",
    "system_wakeups", "app_cpu_s", "app_wakeups", "periodic_app_events", "workers",
]


def schedule():
    rng = random.Random(41)
    for name, conditions in CONTRASTS.items():
        first = rng.randrange(2)
        for i in range(N):
            order = conditions if (i + first) % 2 == 0 else conditions[::-1]
            for position, condition in enumerate(order, start=1):
                yield dict(contrast=name, pair=str(i + 1), order=str(position), condition=condition)


def template(path):
    with path.open("x", encoding="utf-8", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=FIELDS)
        writer.writeheader()
        writer.writerows(schedule())


def ensure(condition, message):
    if not condition:
        raise ValueError(message)


def sample(row):
    for key in ["reading_id", "conditions_id", "meter_id"]:
        ensure(re.fullmatch("[A-Za-z0-9_-]{1,48}", row[key] or ""), f"Use an anonymous {key}")
    ensure(row["matched"] == "yes" and row["on_battery"] == "yes",
           "Unmatched conditions, charging or external power")

    def number(key, integer=False):
        value = (int if integer else float)(row[key])
        ensure(isfinite(value) and value >= 0, f"Invalid {key}")
        return value

    seconds = number("seconds")
    ensure(seconds >= 1800, "Use at least 30 minutes per interval")
    wh, resolution, error = (number(key) for key in ["discharged_wh", "resolution_wh", "error_bound_wh"])
    ensure(wh > 0 and resolution > 0 and error >= resolution,
           "Report positive Wh and a per-interval error bound including meter resolution")
    cpu, app_cpu = number("system_cpu_s"), number("app_cpu_s")
    wake, app_wake = number("system_wakeups", True), number("app_wakeups", True)
    periodic, workers = number("periodic_app_events", True), number("workers", True)
    ensure(app_cpu <= cpu and app_wake <= wake, "App counters exceed the whole system")
    ensure(row["condition"] != "absent" or not (app_cpu or app_wake or periodic or workers),
           "App activity in the no-Mirelle interval")
    return dict(seconds=seconds, watts=wh * 3600 / seconds, error_w=error * 3600 / seconds,
                resolution_w=resolution * 3600 / seconds, drift_w=number("drift_bound_w"),
                system_cpu_one_core_pct=100 * cpu / seconds, app_cpu_one_core_pct=100 * app_cpu / seconds,
                wakeups_per_s=wake / seconds, app_wakeups_per_s=app_wake / seconds,
                periodic_app_events=periodic, workers=workers)


def compare(a, b):
    ensure(abs(a["seconds"] - b["seconds"]) <= .01 * min(a["seconds"], b["seconds"]),
           "Match durations within each pair to within 1%")
    error = a["error_w"] + b["error_w"] + max(a["drift_w"], b["drift_w"])
    return dict(delta_w=b["watts"] - a["watts"], uncertainty_w=error,
                resolution_w=a["resolution_w"] + b["resolution_w"],
                delta_cpu_one_core_pct=b["system_cpu_one_core_pct"] - a["system_cpu_one_core_pct"],
                delta_wakeups_per_s=b["wakeups_per_s"] - a["wakeups_per_s"],
                delta_app_cpu_one_core_pct=b["app_cpu_one_core_pct"] - a["app_cpu_one_core_pct"],
                delta_app_wakeups_per_s=b["app_wakeups_per_s"] - a["app_wakeups_per_s"],
                periodic_app_events=a["periodic_app_events"] + b["periodic_app_events"],
                max_workers=max(a["workers"], b["workers"]))


def analyze(rows):
    ensure(len(rows) == 4 * N, "B15 requires two comparisons of five complete pairs")
    previous = set()
    pairs = {k: [dict() for _ in range(N)] for k in CONTRASTS}
    for row, expected in zip(rows, schedule(), strict=True):
        ensure(list(row) == FIELDS and all(v is not None and v != "" for v in row.values()),
               "Use a completed, unmodified B15 template")
        ensure(all(row[k] == v for k, v in expected.items()), "Condition or pair is out of order")
        ensure(row["reading_id"] not in previous, "Duplicate measurement")
        previous.add(row["reading_id"])
        ensure(all(row[k] == rows[0][k] for k in ["conditions_id", "meter_id"]),
               "Keep the reference laptop, fixed conditions and meter unchanged")
        pairs[row["contrast"]][int(row["pair"]) - 1][row["condition"]] = sample(row)
    results = {}
    for name, (baseline, treatment) in CONTRASTS.items():
        readings = [compare(item[baseline], item[treatment]) for item in pairs[name]]
        deltas = [p["delta_w"] for p in readings]
        diff = mean(deltas)
        half = T_95_DF4 * stdev(deltas) / sqrt(N)
        uncertainty = mean(item["uncertainty_w"] for item in readings)
        lower, upper = diff - half - uncertainty, diff + half + uncertainty
        if any(item["periodic_app_events"] or item["max_workers"] for item in readings):
            decision = "investigate persistent activity"
        elif any(item["resolution_w"] >= .2 for item in readings):
            decision = "inconclusive meter resolution"
        elif lower > .2:
            decision = "investigate added drain"
        elif upper >= .2:
            decision = "inconclusive drain"
        else:
            decision = "upper estimate below 0.2 W, inspect wakeups and CPU"
        results[name] = dict(baseline=baseline, treatment=treatment, pairs=readings,
                             mean_delta_w=diff, paired_t_95_w=[diff - half, diff + half],
                             with_meter_and_drift_w=[lower, upper], power_screen=decision)
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("csv", type=Path)
    parser.add_argument("--template", action="store_true", help="Write a new blank lab schedule and exit")
    args = parser.parse_args()
    if args.template:
        template(args.csv)
    else:
        with args.csv.open(encoding="utf-8-sig", newline="") as source:
            report = analyze(list(csv.DictReader(source)))
        print(json.dumps(report, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
