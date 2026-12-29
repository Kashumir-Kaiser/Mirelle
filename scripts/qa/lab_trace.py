"""D10. Validate one clean launch-to-quit trace from the lab-trace provider.

Use XML from tracerpt, with capture already active before launch. This command
accepts synthetic QA traces only. It emits no raw strings or machine identifiers.
"""
import argparse
from collections import Counter
from datetime import datetime
import json
from pathlib import Path
import re
from xml.etree import ElementTree as ET
from summarize import stats

GUID = "e98524cb-68e2-4cc2-a35c-856a9ced37f1"
PAYLOAD = re.compile(r"MIRELLE,1,([1-9][0-9]{0,19}),([1-9]|10),([0-9]),([0-9])\Z")
NAMES = ["", "launch", "ready", "drop", "paper", "begin", "phase", "finish", "frame", "cancel", "stop"]
TASKS = ["", "intake", "process", "preview", "save"]
PHASES = ["", "inspect", "worker", "validate", "publish", "cleanup"]


def check(valid, reason):
    if not valid:
        raise ValueError(reason)


def parse(xml):
    proc = None
    for _, event in ET.iterparse(xml, events=["end"]):
        if event.tag.rsplit("}", 1)[-1] != "Event":
            continue
        system = event.find("{*}System")
        if system is not None:
            provider = system.find("{*}Provider")
            if provider is not None and provider.get("Guid", "").lower().strip("{}") == GUID:
                execution = system.find("{*}Execution")
                check(execution is not None and bool(execution.get("ProcessID")), "Missing process tag")
                pid = execution.get("ProcessID")
                proc = proc or pid
                check(proc == pid, "Only one launch per trace")
                clock = system.find("{*}TimeCreated")
                check(clock is not None and clock.get("SystemTime"), "Missing event time")
                at = datetime.fromisoformat(clock.get("SystemTime"))
                # EventWriteString is string-only ETW. Require exactly one decoded payload.
                data = event.find("{*}EventData")
                check(data is not None, "Missing decoded EventData")
                value = "".join(data.itertext()).strip()
                match = PAYLOAD.fullmatch(value)
                check(match, "Unexpected payload, trace is invalid")
                yield (at, *map(int, match.groups()))
        event.clear()


def audit(events):
    counts = Counter()
    durations = {name: [] for name in TASKS[1:]}
    previous = first = active = ready = None
    running = False
    clipped = [1, 2, 6, 1, 8, 1]
    drops, cancellations = [], []
    incoming = cancelled = None
    inspected = False
    for expected, (time, seq, marker, a, b) in enumerate(events, 1):
        check(seq == expected, "Missing or repeated trace sequence number")
        check((expected == 1) == (marker == 1), "Need exactly one launch at the beginning")
        check(previous is None or previous <= time, "Timestamps out of order")
        previous = time
        if marker == 1:
            first, running = time, True
        check(running and marker < len(NAMES), "Unexpected marker")
        counts[NAMES[marker]] += 1
        if marker in {1, 2, 3, 4, 10}:
            check(not a and not b, "Unexpected marker fields")
        if marker == 2:
            check(ready is None, "Duplicate ready")
            ready = time
        if marker == 3:
            check(ready is not None, "Drop before shell readiness")
            incoming = time
            inspected = False
            drops.append({})
        if marker == 4:
            if incoming is not None:
                elapsed = (time - incoming).total_seconds() * 1000
                drops[-1].setdefault("paper_ms", elapsed)
                if inspected:
                    drops[-1]["counts_ms"] = elapsed
                    incoming = None
            if cancelled is not None:
                cancellations[-1].setdefault("paper_ms", (time - cancelled).total_seconds() * 1000)
        if marker == 5:
            check(ready is not None and active is None and 1 <= a <= 4 and not b, "Unexpected job start")
            active = (a, time)
        elif marker == 6:
            check(active and 1 <= a <= 5 and not b, "Unexpected phase")
            counts[PHASES[a]] += 1
        elif marker == 7:
            check(active and active[0] == a and b in (0, 1), "Unexpected job finish")
            durations[TASKS[a]].append({"ms": (time - active[1]).total_seconds() * 1000, "ok": bool(b)})
            if incoming is not None and a == 1:
                inspected = bool(b)
                if not inspected:
                    incoming = None
            if cancelled is not None:
                cancellations[-1]["finish_ms"] = (time - cancelled).total_seconds() * 1000
                cancelled = None
            active = None
        elif marker == 8:
            check(a < len(clipped) and b < clipped[a], "Invalid frame index")
        elif marker == 9:
            check(active and a in (0, 1) and not b, "Unexpected cancellation")
            if a and cancelled is None:
                cancelled = time
                cancellations.append({})
        elif marker == 10:
            check(not active, "Unfinished job")
            running = False
    check(ready and not running and counts["stop"] == 1, "Incomplete capture")
    return {"events": dict(counts), "jobs": durations, "launch_to_ready_ms": (ready - first).total_seconds() * 1000,
            "drops": drops, "accepted_cancels": cancellations}


def packet_drops(report, required):
    """B04 has one eligible Explorer packet per drop, without picker intake."""
    rows = report["drops"]
    check(required >= 20 and required == len(rows) == len(report["jobs"]["intake"]),
          "Wrong drop or intake count")
    check(all("paper_ms" in r and "counts_ms" in r for r in rows), "Incomplete drop")
    first = stats(r["paper_ms"] for r in rows)
    ended = stats(r["counts_ms"] for r in rows)
    return {"first_paper_ms": first, "count_paper_ms": ended,
            "within_time_budget": first["p95"] < 100 and ended["p95"] <= 1000}


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("trace", type=Path)
    ap.add_argument("--expect", type=Path, help="JSON mapping marker names to required counts.")
    ap.add_argument("--drops", type=int, help="Require a complete B04 trace with this many packet drops.")
    args = ap.parse_args()
    sanitized = audit(parse(args.trace))
    if args.drops is not None:
        sanitized["B04"] = packet_drops(sanitized, args.drops)
    if args.expect:
        for name, n in json.loads(args.expect.read_text(encoding="utf-8")).items():
            check(name in NAMES[1:] + PHASES[1:] and sanitized["events"].get(name, 0) == n,
                  "Phase count differed from the expected scenario")
    print(json.dumps(sanitized, indent=2))
    if args.drops is not None and not sanitized["B04"]["within_time_budget"]:
        raise SystemExit("B04 exceeded. Keep the trace for investigation.")

