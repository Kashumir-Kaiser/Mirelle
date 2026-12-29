"""D08, Linux only. Count network syscalls across synthetic jobs and descendants.

The second pass denies socket creation only inside each disposable test tree.
This is an observation of these tests. Windows connection and deployment trials
remain independent. No endpoints, raw buffers or arguments enter the output.
"""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[2]
NAMES = {"journeys", "recovery", "diagnostics"}


def counts(text):
    rows = {}
    for line in text.splitlines():
        line = line.strip()
        if not line or line.startswith("-") or line.split() == ["calls", "errors", "syscall"]:
            continue
        row = re.fullmatch(r"([0-9]+)\s+(?:([0-9]+)\s+)?([A-Za-z0-9_]+)", line)
        if not row:
            raise ValueError("Unknown trace summary format")
        calls, errors, name = row.groups()
        if name in rows or int(errors or 0) > int(calls):
            raise ValueError("Invalid trace counters")
        rows[name] = dict(calls=int(calls), errors=int(errors or 0))
    total = rows.pop("total", None)
    if (not total or any(total[k] != sum(r[k] for r in rows.values()) for k in ("calls", "errors"))
            or not rows.get("execve", {}).get("calls")):
        raise ValueError("Empty or truncated process-tree trace")
    return rows


def classify(text):
    # Command::pre_exec can use an anonymous Unix socketpair to learn
    # whether exec succeeded. The summary alone hides the protocol family.
    # Exempt only verified AF_UNIX pairs and reads from Unix descriptors.
    header = re.search(r"(?m)^ *calls +errors +syscall\s*$", text)
    if not header:
        raise ValueError("Missing syscall summary")
    detail = text[:header.start()]
    rows = counts(text[header.start():])
    local = {}
    for name, pattern in (
        ("socketpair", r"socketpair\(AF_UNIX, "),
        ("recvfrom", r"recvfrom\([0-9]+<UNIX(?:-STREAM|-SEQPACKET|-DGRAM)?:\[")):
        n = len(re.findall(r"(?m)^\s*(?:[0-9]+ +)?" + pattern, detail))
        if n and rows.get(name) == dict(calls=n, errors=0):
            local[name] = rows.pop(name)["calls"]
    if local.get("socketpair") != local.get("recvfrom"):
        raise ValueError("Unmatched local process handshake")
    return rows, local


def binaries():
    command = ["cargo", "test", "--workspace", "--locked", "--no-run", "--message-format=json"]
    for name in sorted(NAMES):
        command += ["--test", name]
    artifacts = subprocess.check_output(command, cwd=ROOT)
    found = {}
    for line in artifacts.splitlines():
        obj = json.loads(line)
        if obj.get("executable") and obj["target"]["name"] in NAMES:
            found[obj["target"]["name"]] = obj["executable"]
    if found.keys() != NAMES:
        raise RuntimeError("Did not find all integration tests")
    return found


def trace(command, offline):
    env = dict(os.environ, LC_ALL="C")
    # Keep the independent Python oracle and Cargo out of the observed process.
    env.pop("MIRELLE_RENDER", None)
    with TemporaryDirectory() as temp:
        path = Path(temp) / "summary"
        tracer = ["strace", "-qq", "-f", "-yy", "-s", "0", "-e", "trace=%network,execve", "-C",
                  "-U", "calls,errors,name", "-o", str(path)]
        if offline:
            tracer += ["-e", "inject=socket:error=ENETDOWN"]
        subprocess.run(tracer + command, check=True, env=env, cwd=ROOT, timeout=300)
        return classify(path.read_text(encoding="utf-8", errors="replace"))


def audit(out):
    if sys.platform != "linux" or not __debug__:
        raise RuntimeError("Use Linux, enable assertions and allow tracing of child processes.")
    if out.exists():
        raise FileExistsError("Choose a new report name")
    actual = binaries()
    record = {}
    failures = []
    for offline, ticket in enumerate(("observed", "socket_denied")):
        # The positive control opens a socket and closes it without making a
        # connection. Verify the tracer is live and the denial is effective.
        control, _ = trace([sys.executable, "-c", """
import errno, socket, sys
try:
    s = socket.socket()
except OSError as e:
    assert sys.argv[1] == "1" and e.errno == errno.ENETDOWN
else:
    s.close()
    assert sys.argv[1] == "0"
""", str(offline)], offline)
        if control.get("socket") != dict(calls=1, errors=offline):
            raise RuntimeError("Network trace control failed")
        record[ticket] = {"control": control}
        for name, exe in sorted(actual.items()):
            evidence, local = trace([exe, "--test-threads=1"], offline)
            executions = evidence.pop("execve")["calls"]
            if name != "diagnostics" and executions < 10:
                raise RuntimeError("Missing worker or codec descendants")
            record[ticket][name] = dict(exec_observations=executions, network=evidence, unix_local=local)
            if evidence:
                failures.append((ticket, name))
    with out.open("x", encoding="utf-8") as stream:
        json.dump(record, stream, indent=2)
        stream.write("\n")
    if failures:
        raise RuntimeError(f"Investigate unexpected network syscalls in {failures}")
    print("Only local Unix process handshakes in both passes. Positive and denial controls verified.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    audit(parser.parse_args().out)
