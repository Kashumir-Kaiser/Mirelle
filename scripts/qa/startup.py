"""B01. Verify one freshly installed candidate and its ten reboot trials.

Run on the QA host, outside the clean guest. Include the complete startup
directory. A .started file without a matching result is a failed trial.
"""
import argparse
import json
from pathlib import Path
import re
from statistics import median

from summarize import ensure, load, stats

MARKER = {"phase", "boot", "sha256"}
RESULT = MARKER | {"trials"}
SAMPLE = {"iteration", "route", "reader_us", "tray_us", "picker_us"}


def audit(root, package_hash):
    ensure(re.fullmatch("[0-9A-Fa-f]{64}", package_hash), "Invalid package digest")
    files = list(root.iterdir())
    ensure(all(p.is_file() and not p.is_symlink() for p in files), "Unexpected item in startup evidence")
    records = sorted(p for p in files if p.suffix == ".json")
    ensure(len(records) == 12 and set(files) == set(records) | {Path(str(p) + ".started") for p in records},
           "Incomplete first launch, reboot or warm series")
    sessions, seen, iterations = {}, set(), set()
    for path in records:
        record = load(path)
        marker = load(Path(str(path) + ".started"))
        ensure(set(record) == RESULT and set(marker) == MARKER and
               all(marker[k] == record[k] for k in MARKER), "Invalid or mismatched start record")
        ensure(record["sha256"].lower() == package_hash.lower(), "Mixed candidates")
        phase, boot = record["phase"], record["boot"]
        ensure(re.fullmatch("[0-9]{14}", boot), "Invalid boot marker")
        rows = record["trials"]
        ensure(isinstance(rows, list) and len(rows) == (51 if phase == "Warm" else 1), "Wrong trial count")
        if phase == "Reboot":
            ensure(path.name == f"boot-{boot}.json" and boot not in seen, "Repeated post-reboot session")
            seen.add(boot)
        else:
            ensure(phase in ("Fresh", "Warm") and path.name == f"{phase.lower()}.json", "Wrong session type")
        for index, trial in enumerate(rows):
            ensure(set(trial) == SAMPLE and type(trial["iteration"]) is int, "Invalid measurement schema")
            i = trial["iteration"]
            if phase == "Reboot":
                ensure(i not in iterations and 1 <= i <= 10, "Invalid reboot order")
                iterations.add(i)
            else:
                ensure(i == (index if phase == "Warm" else 1), "Unexpected iteration")
            ensure(trial["route"] == ("reader" if i % 2 else "tray-event"), "Missing launch route")
            counts = [trial[k] for k in ("reader_us", "tray_us", "picker_us")]
            ensure(all(type(x) is int for x in counts) and 0 < counts[0] <= counts[1] <= counts[2] <= 20_200_000,
                   "Impossible activation measurement")
        sessions[path.stem] = record
    ensure("fresh" in sessions and "warm" in sessions and len(seen) == 10 and
           sessions["fresh"]["boot"] not in seen, "Missing clean launch or distinct boots")
    fresh = sessions["fresh"]["trials"][0]
    warm = sessions["warm"]["trials"][1:]
    boots = sorted((v["trials"][0] for v in sessions.values() if v["phase"] == "Reboot"),
                   key=lambda row: row["iteration"])
    out = {}
    for milestone in ("reader", "tray", "picker"):
        key = milestone + "_us"
        reboot_ms = [row[key] / 1000 for row in boots]
        out[milestone] = dict(first_ms=fresh[key] / 1000, reboot_ms=reboot_ms,
                              reboot_median_ms=median(reboot_ms),
                              warm_ms={route: stats(row[key] / 1000 for row in warm
                                                    if route == "all" or route == row["route"])
                                       for route in ("all", "reader", "tray-event")})
    last = out["picker"]
    return dict(sha256=package_hash.lower(), milestones=out, warmups=1,
                first_pass=last["first_ms"] <= 2000, reboot_pass=last["reboot_median_ms"] <= 1500,
                warm_pass=last["warm_ms"]["all"]["p95"] <= 500)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("startup", type=Path)
    parser.add_argument("--sha256", required=True)
    options = parser.parse_args()
    result = audit(options.startup, options.sha256)
    print(json.dumps(result, indent=2, allow_nan=False))
    ensure(all(result[k] for k in ("first_pass", "reboot_pass", "warm_pass")), "B01 startup budget missed")

