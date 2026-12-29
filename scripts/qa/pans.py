"""B13. Check first zoom, jumps and small pans separately on a 20-row review."""
import argparse
import csv
import json
import os
from pathlib import Path
import shutil
import subprocess as sp

from summarize import account, ensure, stats, load

POSITIONS = ((0, 0), (1372, 1872), (2744, 3744), (1301, 1999), (5, 3721), (2719, 19))
QUALITIES = (75, 85, 90)


def records(path, columns, count):
    with path.open(newline="", encoding="ascii") as f:
        rd = csv.reader(f)
        ensure(next(rd, None) == columns.split(), "Incorrect pan record schema")
        data = [dict(zip(columns.split(), map(int, row), strict=True)) for row in rd]
    ensure(len(data) == count, f"Expected {count} records in {path.name}")
    return data


def counter_summary(path, movements, method):
    """Join CPU and job observations to every movement, including warm-ups."""
    ensure(method in ("getrusage", "job-object"), "Missing or invalid CPU accounting")
    native = method == "job-object"
    config = dict(accounting=method, system="Windows" if native else "Linux")
    fields = "jobs processes peak_commit read_bytes written_bytes".split()
    steps = ("jump", "pan", "return")
    counters = records(path, "round x y step elapsed_us parent_cpu_100ns worker_cpu_100ns "
                             "jobs processes peak_commit read_bytes written_bytes", len(movements) * len(steps))
    groups = {p: {op: [] for op in steps} for p in POSITIONS}
    for i, entry in enumerate(counters):
        pos, step = divmod(i, len(steps))
        move = movements[pos]
        op = steps[step]
        ensure(all(entry[k] == move[k] for k in ("round", "x", "y")) and entry["step"] == step
               and entry["elapsed_us"] == move[op + "_us"], "Counter records belong to another preview")
        parent, worker = entry["parent_cpu_100ns"], entry["worker_cpu_100ns"]
        ensure(0 <= parent < 2**64 and 0 <= worker < 2**64, "Invalid pan CPU reading")
        if step:
            ensure(worker == 0, "Worker time recorded on a retained crop")
        if native and not step:
            ensure(entry["jobs"] == 1, "Expected one job for each jump")
            job = {key: entry[key] for key in fields[1:]}
            account(dict(parent_cpu_100ns=parent, worker_cpu_100ns=worker,
                         windows_jobs=dict(invocations=1, **job)), config)
        else:
            ensure(all(entry[k] == -1 for k in fields), "Unexpected Job Object record")
            if not step:
                ensure(worker > 0, "Missing Linux worker CPU")
        if move["round"]:
            groups[move["x"], move["y"]][op].append(entry)
    result = {}
    for (x, y), group in groups.items():
        output = result[f"{x},{y}"] = {}
        for name, series in group.items():
            ensure(len(series) == 30, "Incomplete pan CPU series")
            output[name] = dict(broker_ms=stats(row["parent_cpu_100ns"]/10000 for row in series),
                                worker_ms=stats(row["worker_cpu_100ns"]/10000 for row in series))
            if native and name == "jump":
                output[name]["peak_commit"] = max(row["peak_commit"] for row in series)
    return result


def session(root, quality, method=None, edge=384):
    ensure((root / "quality.txt").read_text(encoding="ascii").strip() == str(quality), "Incorrect JPEG quality")
    finished, = records(root / "complete.csv", "quality prepare_us verified overlap_checks return_checks", 1)
    ensure(finished == dict(quality=quality, prepare_us=finished["prepare_us"], verified=20,
                            overlap_checks=186, return_checks=186) and finished["prepare_us"] > 0,
           "Missing pan verification or wrong JPEG quality")
    views = records(root / "rows.csv",
                    "order row width height fit_us actual_us fit_live actual_live fit_calls actual_calls", 21)
    for i, view in enumerate(views):
        index = i % 20
        w, h = (3000, 4000) if index == 0 else (1024, 1024)
        expected = dict(order=i, row=index, width=w, height=h, fit_calls=1, actual_calls=0,
                        fit_live=8 * (704 ** 2 + (192 if index == 0 else 256) * 256),
                        actual_live=8 * (704 ** 2 + 256 ** 2))
        ensure(all(view[k] == v for k, v in expected.items()) and min(view["fit_us"], view["actual_us"]) > 0,
               "Missing fresh view, retained center or row change")
    movements = records(root / "pans.csv",
                        "round x y relative_x jump_us pan_us return_us peak_live jump_calls pan_calls return_calls", 186)
    groups = {p: {name: [] for name in ("jump", "pan", "return")} for p in POSITIONS}
    for i, m in enumerate(movements):
        turn, position = divmod(i, len(POSITIONS))
        x, y = POSITIONS[position]
        dx = 64 if x < 1372 else -64
        expected = dict(round=turn, x=x, y=y, relative_x=dx, jump_calls=1, pan_calls=0, return_calls=0,
                        peak_live=8 * (edge ** 2 + 256 ** 2))
        ensure(all(m[k] == v for k, v in expected.items()), "Wrong location, memory or worker request count")
        for key, values in groups[x, y].items():
            value = m[key + "_us"]
            ensure(value > 0, "Missing crop duration")
            if turn:
                values.append(value / 1000)
    result = dict(quality=quality, verified=20, prepare_ms=finished["prepare_us"]/1000,
                fit_ms=[v["fit_us"]/1000 for v in views], actual_ms=[v["actual_us"]/1000 for v in views],
                peak_live=max(v["actual_live"] for v in views),
                positions={f"{x},{y}": {k: dict(stats(seq), over_250=sum(v > 250 for v in seq))
                                        for k, seq in group.items()} for (x, y), group in groups.items()})
    counters = root / "counters.csv"
    ensure(counters.is_file() == bool(method), "Mismatched pan counter files")
    if method:
        result["cpu"] = counter_summary(counters, movements, method)
    return result


def audit(path, *, native=False):
    result = load(path / "summary.json")
    ensure(result["lane"] in ("WIC", "libjpeg-turbo") and (not native or result["lane"] == "WIC"),
           "Native pan evidence requires the Windows decoder")
    for field in ("sha256", "worker_sha256", "harness_sha256"):
        value = result[field]
        ensure(len(value) == 64 and all(c in "0123456789abcdef" for c in value), "Invalid pan study identity")
    method = result.get("accounting")
    if "accounting" in result or native:
        ensure(method == ("job-object" if result["lane"] == "WIC" else "getrusage"),
               "Wrong pan accounting for decoder")
    # Pre-change archives used a fixed 512-square margin. Keep their exact
    # byte check for offline audits. New native runs require the current size.
    edge = result.get("tile_edge", 512)
    ensure(edge == 384 or ("tile_edge" not in result and not native), "Unexpected pan tile")
    measured = [session(path / f"quality-{q}", q, method, edge) for q in QUALITIES]
    ensure(result["sessions"] == measured, "Pan statistics changed")
    return measured


def measure(corpus, out):
    from measure import ROOT, digest
    ensure(__debug__, "Pan checks require enabled assertions")
    image = corpus / "large.jpg"
    checksum = load(corpus / "corpus.json")[image.name]["sha256"]
    ensure(checksum == digest(image), "Wrong test photo")
    out.mkdir(parents=True, exist_ok=False)
    built = sp.check_output(["cargo", "test", "--locked", "--release", "-p", "mirelle-worker",
                             "--features", "lab-counters", "--test", "detail", "--no-run",
                             "--message-format=json-render-diagnostics"], cwd=ROOT, text=True)
    executables = {item["target"]["name"]: Path(item["executable"]) for item in map(json.loads, built.splitlines())
                   if item.get("executable")}
    harness = executables["detail"]
    worker = executables["mirelle-worker"]
    result = dict(lane="WIC" if os.name == "nt" else "libjpeg-turbo", sha256=checksum,
                  worker_sha256=digest(worker), harness_sha256=digest(harness), sessions=[])
    result["tile_edge"] = 384
    result["accounting"] = "job-object" if os.name == "nt" else "getrusage"
    for q in QUALITIES:
        where = out / f"quality-{q}"
        where.mkdir()
        (where / "quality.txt").write_text(str(q) + "\n", encoding="ascii")
        fixture = where / image.name
        shutil.copyfile(image, fixture)
        try:
            sp.run([str(harness), "--ignored", "--exact", "pans::b13_twenty_rows", "--test-threads=1"], cwd=ROOT,
                   env=dict(os.environ, MIRELLE_PAN_ROOT=str(where.resolve())), check=True)
            ensure(digest(fixture) == checksum, "Test input changed")
        finally:
            fixture.unlink()
        result["sessions"].append(session(where, q, result["accounting"]))
        ensure(digest(harness) == result["harness_sha256"] and digest(worker) == result["worker_sha256"],
               "Pan study binaries changed during the trial")
    (out / "summary.json").write_text(json.dumps(result, indent=2) + "\n", encoding="ascii")
    return audit(out)


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("corpus", type=Path)
    ap.add_argument("out", type=Path)
    args = ap.parse_args()
    from benchmark import exclusive_trial
    with exclusive_trial():
        for report in measure(args.corpus, args.out):
            print("Quality", report["quality"], "verified", report["verified"], "files and 186 return paths")

