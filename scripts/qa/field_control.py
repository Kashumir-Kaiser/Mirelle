"""B05 diagnostic. Compare the complete operation to the same native edit in isolation.

The comparison is a lower bound for the work of the control under Wine. It
cannot remove a stall from the B05 score or qualify native Windows timings.
"""
import argparse
import json
import os
from pathlib import Path
import re
from statistics import median

from linux_context import inspect
from summarize import ensure, paired, stats, table
from wine import check_trial

TEST = "win::app::tests::ranges::pair::b05_standalone_field"
FIELDS = ("plain", "app")
OPS = ("replace", "paste")
COUNTS = ("control_us", "settled_us", "thread_100ns", "lines", "units", "begin_unix_us", "end_unix_us")
HEADER = ("iteration", "operation", "rank", "field", *COUNTS)


def schedule(session):
    """Match the test's Fisher-Yates shuffle including a separate warm-up pair."""
    for operation_index, operation in enumerate(OPS):
        seed = 41 + 2 * session + operation_index
        order = [i % 2 == 0 for i in range(101)]
        for i in range(100, 1, -1):
            seed = (seed * 6364136223846793005 + 1) % (1 << 64)
            j = 1 + (seed >> 32) % i
            order[i], order[j] = order[j], order[i]
        for i, plain in enumerate(order):
            for rank, name in enumerate(FIELDS if plain else FIELDS[::-1]):
                yield str(i), operation, str(rank), name


def compare(rows, session):
    groups = {(k, field): [] for k in OPS for field in FIELDS}
    last_end = 0
    lines = set()
    stalls = []
    for row, position in zip(rows, schedule(session), strict=True):
        ensure(tuple(row) == HEADER and tuple(row[k] for k in HEADER[:4]) == position,
               "Missing, mismatched or reordered B05 comparison")
        ensure(all(re.fullmatch(r"0|[1-9][0-9]*", row[k] or "") for k in COUNTS), "Bad control counter")
        t = {k: int(row[k]) for k in COUNTS}
        ensure(0 < t["control_us"] <= t["settled_us"] and last_end <= t["begin_unix_us"] < t["end_unix_us"],
               "Inconsistent or overlapping field timings")
        last_end = t["end_unix_us"]
        # 3,892 digits and commas plus 108 soft CR CR LF continuations.
        lines.add(t["lines"])
        ensure(len(lines) == 1 and 109 <= t["lines"] <= t["units"] == 4216, "Field layout differs")
        iteration, op, rank, field = position
        if iteration != "0":
            groups[op, field].append(t)
            if t["settled_us"] > 100_000:
                stalls.append(dict(iteration=int(iteration), operation=op, rank=int(rank), field=field, **t))
    comparison = {}
    for op in OPS:
        data = {}
        for measure in ("control_us", "settled_us"):
            a, b = ([t[measure] / 1000 for t in groups[op, field]] for field in FIELDS)
            data[measure.replace("_us", "_ms")] = dict(plain=stats(a), app=stats(b),
                median_pair_difference_ms=median(y - x for x, y in zip(a, b)), app_change=paired(a, b))
        comparison[op] = data
    return dict(session=session, lines=lines.pop(), per_operation=comparison, over_100_ms=stalls)


def audit(root):
    sessions = []
    hashes = set()
    for i in range(1, 4):
        folder = root / str(i)
        check_trial(folder)
        ensure((folder / "runner-status.txt").read_bytes() == b"started\nreturned 0\n", "Missing runner exit")
        log = (folder / "runner.log").read_bytes()
        ensure(f"test {TEST} ... ok".encode() in log and b"test result: ok. 1 passed; 0 failed;" in log,
               "Missing field test result")
        digest = (folder / "runner.sha256").read_text(encoding="ascii").strip()
        hashes.add(digest)
        ensure(re.fullmatch("[0-9a-f]{64}", digest) and len(hashes) == 1, "Mismatched runner")
        values = compare(table(folder / "fields.csv"), i)
        sessions.append(dict(values, context=inspect(folder / "context.json")))
    return dict(runner_sha256=hashes.pop(), sessions=sessions)


def run(root):
    from desktop import MEASURE, gui_test, wine_path
    root.mkdir(parents=True)
    for i in range(1, 4):
        folder = root / str(i)
        folder.mkdir()
        env = os.environ.copy()
        for key in (*MEASURE, "MIRELLE_UI_CAPTURES", "MIRELLE_SETTLED", "MIRELLE_UI_NATIVE"):
            env.pop(key, None)
        env.update(MIRELLE_FIELD_PAIR=wine_path(folder), MIRELLE_DISPOSABLE_DESKTOP="1", MIRELLE_WINE_TIMEOUT="600s")
        gui_test(folder, env, "--ignored", "--exact", TEST, context=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--wine", action="store_true", help="Use three new private displays and clipboards")
    mode.add_argument("--audit", action="store_true", help="Read original results without starting a GUI")
    args = parser.parse_args()
    if args.wine:
        run(args.folder)
    data = audit(args.folder)
    result = json.dumps(data, indent=2, allow_nan=False)
    if args.wine:
        with (args.folder / "summary.json").open("x", encoding="utf-8") as output:
            print(result, file=output)
    print(result)


if __name__ == "__main__":
    main()
