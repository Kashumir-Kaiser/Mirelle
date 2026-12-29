"""Drive the optimized broker and worker with deterministic fixtures, then check results.

Linux is a comparison lane. For native measurements use the Windows test rig and
ship the pinned qpdf runtime next to the compiled worker before invoking the test.
"""
import argparse
import csv
import hashlib
import json
import os
from pathlib import Path
import platform
import random
import shutil
import subprocess as sp
import sys
import tempfile
import time

import psutil
from counters import tree_memory
from linux_context import recording

ROOT = Path(__file__).resolve().parents[2]


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def compile_test():
    output = sp.check_output(["cargo", "test", "--release", "--locked", "-p", "mirelle-worker",
                              "--features", "lab-counters", "--test", "workloads", "--no-run",
                              "--message-format=json-render-diagnostics"], cwd=ROOT)
    artifacts = [json.loads(line) for line in output.splitlines()]
    for item in artifacts:
        if item["reason"] == "compiler-message":
            print(item["message"]["rendered"])
    exe, = [a["executable"] for a in artifacts if a.get("executable") and a["target"]["name"] == "workloads"]
    worker, = [a["executable"] for a in artifacts if a.get("executable") and a["target"]["name"] == "mirelle-worker"]
    return Path(exe), Path(worker)


def scenarios(name, corpus):
    def task(case, operation, *inputs, quality=85, previews=False):
        return dict(case=case, operation=operation, inputs=list(inputs), quality=quality, previews=previews)

    packet = [task("merge", "merge", "cover.pdf", "report.pdf", "appendix.pdf"),
              task("split", "split", "packet.pdf"), task("extract", "extract", "packet.pdf")]
    small = packet + [task("structure", "structure", "packet.pdf"),
                      task("lossy", "lossy", "scan.pdf"),
                      task("mixed-images", "image", "ramp.png", "arrow.jpg", previews=True),
                      task("nosave", "image", "tiny.jpg", quality=100)]
    big = [task("merge10000", "merge", "volume-0.pdf", "volume-1.pdf", "volume-2.pdf"),
           task("split100", "split100", "hundred.pdf")]
    image = [task("png2", "image", "sample-2mp-4.png"),
             task("jpg12", "image", "large.jpg", previews=True)]
    limit = task("png32", "image", "sample-32mp-4.png")
    if name == "smoke":
        return small + image + big + [limit]
    if name == "limits":
        return [limit]
    if name == "small":
        return small
    if name == "large":
        return big
    if name == "images":
        return image
    if name == "repeat":
        return [packet[0], image[0]]
    if name == "soak":
        return small + [image[0]]
    if name == "endurance":
        return [packet[0], small[5], packet[1], task("cancel", "cancel", "packet.pdf")]
    if name == "corpus":
        pdf = [task(f"{op}-{p}", op, f"{p}.pdf") for p in ["packet", "ledger", "scan", "line", "mixed", "compact"]
               for op in ["structure", "lossy"]]
        png = [task(p.stem, "image", p.name) for p in sorted(corpus.glob("sample-*.png"))]
        groups = [task(f"quality-{q}", "image", *(f"quality-{i:02}.jpg" for i in range(20)),
                       quality=q, previews=True) for q in [75, 85, 90]]
        return pdf + png + groups
    raise ValueError(name)


def requests(args, session):
    cases = scenarios(args.suite, args.corpus)
    if args.suite == "endurance":
        # B16 has a fixed order. An uninterrupted B08 sequence follows
        # after the last timed slot, without restarting the broker.
        if args.warmup or not 1 <= args.runs <= 12:
            raise ValueError("Endurance requires 1 to 12 complete rotations and no warm-up")
        slots = [dict(case, iteration=i, session=session, phase="scheduled")
                 for i in range(1, args.runs + 1) for case in cases]
        return slots + [dict(case, case="post-" + case["case"], iteration=i, session=session, phase="post")
                        for i in range(1, 51) for case in scenarios("repeat", args.corpus)]
    rng = random.Random(40 + session)
    result = []
    for index in range(0 if args.warmup else 1, args.runs + 1):
        if args.suite != "repeat":
            rng.shuffle(cases)
        result.extend(dict(case, iteration=index, session=session) for case in cases)
    return result


def inventory(source, dest):
    meta = json.loads((source / "corpus.json").read_text(encoding="utf-8"))
    dest.mkdir()
    for name, details in meta.items():
        if Path(name).name != name or digest(source / name) != details["sha256"]:
            raise ValueError("Unexpected benchmark input")
        try:
            os.link(source / name, dest / name)
        except OSError:
            shutil.copyfile(source / name, dest / name)
    return meta


def active(path):
    try:
        token = path.read_text(encoding="ascii")
        return token if token.isdigit() else ""
    except OSError:
        return ""


def members(root, session=False):
    """Find processes at one instant. Linux test workers set a process group
    per job and inherit the test driver's private session. Use session IDs to
    avoid decoding every unrelated /proc stat file on a busy builder. Process
    IDs are checked a second time after acquiring each process reference.
    """
    if not session:
        return root.children(recursive=True)
    if os.getsid(root.pid) != root.pid:
        raise RuntimeError("Lost the workload's private process session")
    children = []
    for pid in psutil.pids():
        if pid == root.pid:
            continue
        try:
            if os.getsid(pid) == root.pid:
                child = psutil.Process(pid)
                if os.getsid(pid) == root.pid and child.is_running():
                    children.append(child)
        except (psutil.NoSuchProcess, ProcessLookupError):
            continue
    return children


def drive(exe, folder, trace, interval=0, recovery=0, timed_slots=0):
    env = dict(os.environ, MIRELLE_MEASURE_ROOT=str(folder),
               MIRELLE_QA_SLOT=str(interval), MIRELLE_QA_RECOVERY=str(recovery))
    t = time.perf_counter()
    session = sys.platform.startswith("linux")
    proc = sp.Popen([str(exe), "--ignored", "--nocapture", "--test-threads=1"], env=env, cwd=ROOT,
                    start_new_session=session)
    try:
        return observe(proc, t, folder, trace, interval, session, timed_slots)
    finally:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except sp.TimeoutExpired:
                proc.kill()
                proc.wait()


CHILD_RESTARTS = 2


def sample_tree(root, session):
    """Rescan a retiring child immediately. Never combine different attempts."""
    for restarts in range(CHILD_RESTARTS + 1):
        children = members(root, session)
        try:
            rss = sum(c.memory_info().rss for c in children)
            private = tree_memory(root, children)
            if not all(c.is_running() for c in children):
                raise ProcessLookupError("Child exited or PID changed during collection")
        except (psutil.NoSuchProcess, ProcessLookupError) as error:
            if not root.is_running():
                raise
            if restarts == CHILD_RESTARTS:
                raise RuntimeError("Unstable process tree after two rescans") from error
            continue
        return len(children), rss, private, restarts


def handle_count(proc, root):
    if os.name == "nt":
        return root.num_handles()
    try:
        return root.num_fds()
    except (psutil.AccessDenied, PermissionError) as error:
        # A Linux process can lose its address space and /proc/PID/fd
        # before waitpid sees its exit. Never excuse a denial while it
        # still has an address space. Require our own child's exit code.
        if not sys.platform.startswith("linux"):
            raise
        if proc.poll() is None:
            try:
                alive = root.memory_info().vms != 0
            except psutil.NoSuchProcess:
                alive = False
            if alive:
                raise
            try:
                proc.wait(timeout=.5)
            except sp.TimeoutExpired:
                raise error from None
        print("Root descriptor query reached process exit. Final status", proc.returncode, flush=True)
        return None


def observe(proc, t, folder, trace, interval, session, timed_slots=0):
    root = psutil.Process(proc.pid)
    due = t
    with trace.open("w", newline="", encoding="utf-8") as data:
        csvout = csv.writer(data)
        csvout.writerow(["elapsed_s", "root_rss", "children_rss", "children", "handles_or_fds", "sequence", "root_cpu_s", "children_cpu_s",
                         "private_ws", "private_commit", "children_private_commit",
                         "collect_ms", "late_ms", "child_exit_restarts", "free_bytes"])
        while proc.poll() is None:
            before = time.perf_counter()
            delay = .05
            try:
                seq = active(folder / "active")
                child_count, child_rss, private, restarts = sample_tree(root, session)
                handles = handle_count(proc, root)
                if handles is None:
                    break
                cpu = root.cpu_times()
                finished = getattr(cpu, "children_user", 0) + getattr(cpu, "children_system", 0)
                rss = root.memory_info().rss
                available = shutil.disk_usage(folder).free
                if active(folder / "active") != seq:
                    seq = ""
                if not seq and interval and (not timed_slots or time.perf_counter() - t < timed_slots * interval):
                    # Keep the observer out of long quiet stretches. Sample
                    # at 20 Hz during work and near each planned launch.
                    position = (time.perf_counter() - t) % interval
                    if 4 < position < interval - 2:
                        delay = 1.
                after = time.perf_counter()
                csvout.writerow([f"{after - t:.6f}", rss, child_rss,
                                 child_count, handles, seq, cpu.user + cpu.system, finished if os.name != "nt" else "",
                                 *private, f"{(after - before) * 1000:.3f}", f"{max(0., before - due) * 1000:.3f}",
                                 restarts, available])
            except (psutil.NoSuchProcess, ProcessLookupError):
                # The process can end between poll() and the last counter.
                # No other sampler failure may disappear at the end of a run.
                if proc.poll() is not None:
                    break
                raise
            # An absolute schedule avoids adding collection time to every
            # period. Never issue a burst of catch-up observations.
            now = time.perf_counter()
            due += delay
            if due <= now:
                due += (int((now - due) // delay) + 1) * delay
            try:
                proc.wait(timeout=max(.0001, due - now))
            except sp.TimeoutExpired:
                pass
    return proc.returncode


def main(args):
    if not __debug__:
        raise RuntimeError("Enable Python assertions.")
    if args.linux_context:
        from linux_context import snapshot
        snapshot()  # Fail before a long trial when the required counters are unavailable.
    interval = args.interval if args.suite in ("soak", "endurance") else 0
    recovery = 30 if args.suite in ("repeat", "endurance") else 0
    if args.suite == "endurance" and not (4 <= interval <= 600 and 1 <= args.runs <= 12 and not args.warmup):
        raise ValueError("Endurance requires 4–600 s slots and 1–12 rotations without warm-up")
    if args.suite == "soak" and (args.warmup or not 1 <= interval <= 600):
        raise ValueError("Soak requires a 1–600 second slot and no warm-up jobs")
    exe, worker = compile_test()
    args.out.mkdir(parents=True, exist_ok=False)
    monitor = {"suite": args.suite, "first_seed": 41, "runs": args.runs, "warmup": args.warmup, "sessions": args.sessions,
               "system": platform.system(), "version": platform.release(), "arch": platform.machine(),
               "interval_s": interval, "recovery_s": recovery, "sample_period_ms": 50, "storage_samples": True,
               "sampler": "private-session" if sys.platform.startswith("linux") else "process-tree",
               "child_restart_limit": CHILD_RESTARTS, "preview_layout": "fit-detail-v2",
               "accounting": "job-object" if os.name == "nt" else "getrusage",
               "compiler": sp.check_output(["rustc", "-V"], text=True).strip(),
               "worker_sha256": digest(worker), "harness_sha256": digest(exe),
               "corpus_sha256": digest(args.corpus / "corpus.json")}
    if args.linux_context:
        monitor["linux_context"] = True
    if args.suite == "endurance":
        monitor["cancel_reply"] = True
    (args.out / "build.json").write_text(json.dumps(monitor, indent=2) + "\n", encoding="utf-8")
    shutil.copyfile(args.corpus / "corpus.json", args.out / "corpus.json")
    for s in range(1, args.sessions + 1):
        session = args.out / f"session-{s}"
        session.mkdir()
        inputs = requests(args, s)
        with tempfile.TemporaryDirectory(prefix="synthetic-", dir=session) as work:
            folder = Path(work).resolve()
            meta = inventory(args.corpus, folder / "corpus")
            (folder / "requests.json").write_text(json.dumps(inputs), encoding="utf-8")
            slots = 4 * args.runs if args.suite == "endurance" else 0
            log = folder / "results.jsonl"
            try:
                with recording(session / "context.json" if args.linux_context else None):
                    status = drive(exe, folder, session / "samples.csv", interval, recovery, slots)
            except Exception as error:
                # Keep the last completed rows even if counter access failed.
                # Do not persist paths, process arguments or error text.
                if log.exists():
                    shutil.copyfile(log, session / log.name)
                details = dict(stage="Observe", error=type(error).__name__,
                               sequence=active(folder / "active"), free_bytes=shutil.disk_usage(folder).free)
                (session / "failure.json").write_text(json.dumps(details, indent=2) + "\n", encoding="utf-8")
                raise
            if log.exists():
                shutil.copyfile(log, session / log.name)
            if status:
                failure = folder / "failure.json"
                details = json.loads(failure.read_text()) if failure.exists() else {}
                details.update(status=status, sequence=active(folder / "active"),
                               free_bytes=shutil.disk_usage(folder).free)
                (session / "failure.json").write_text(json.dumps(details, indent=2) + "\n", encoding="utf-8")
                raise RuntimeError(f"Failed workload suite, status {status}")
            for name, props in meta.items():
                assert digest(folder / "corpus" / name) == props["sha256"]
            from verify_workloads import verify
            verify(folder, session)
    print(f"Verified {args.sessions} session(s). Results at {args.out}")


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("corpus", type=Path)
    ap.add_argument("out", type=Path, help="New result folder")
    ap.add_argument("--suite", choices=["limits", "smoke", "small", "large", "images", "repeat", "corpus", "soak", "endurance"], default="smoke")
    ap.add_argument("--interval", type=int, default=600, help="Seconds per scheduled job. Use --suite endurance --runs 12 for B16 plus B08.")
    ap.add_argument("--runs", type=int, default=1)
    ap.add_argument("--sessions", type=int, default=1)
    ap.add_argument("--warmup", action="store_true")
    ap.add_argument("--linux-context", action="store_true",
                    help="Include CPU times for this affinity set, observer CPU time and cgroup v2 counters")
    options = ap.parse_args()
    if options.runs < 1 or options.sessions < 1:
        sys.exit("Use at least one run in at least one session.")
    from benchmark import exclusive_trial
    with exclusive_trial():
        main(options)
