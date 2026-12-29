"""B02. Sample the minimal popup, registered still and full release separately.

Use profiles.py to verify all packages and build the two benchmark-only
executables. The Windows lane uses an external native sampler. The Wine lane
uses three isolated sessions per image, reporting process RSS separately.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

from profiles import NATIVE, ROOT, digest, validate
from summarize import ensure, report


def run(home, out, smoke):
    before = validate(home)
    order = ["bare", "still", "release"]
    images = {p: home / p / "Mirelle.exe" for p in order}
    if NATIVE and smoke:
        raise ValueError("Use the full interval for Windows")
    out.mkdir(parents=True)
    result = dict(lane=before["lane"], full=not smoke,
                  images={p: digest(exe) for p, exe in images.items()}, samples={p: [] for p in order})
    if NATIVE:
        # idle_suite requires a standard interactive account and starts and
        # closes only its own verified process, three times per image.
        for p in order:
            env = os.environ.copy()
            if p != "release":
                env["MIRELLE_LAB_BASELINE"] = "1"
            subprocess.run([sys.executable, ROOT / "scripts/qa/idle_suite.py", images[p], out / p],
                           env=env, check=True)
            result["samples"][p] = [report(out / p / f"idle-{i}") for i in range(1, 4)]
    else:
        duration = 3 if smoke else 600
        for session in range(1, 2 if smoke else 4):
            # Rotate first position. Every trial has a new Wine prefix,
            # process, virtual display and output directory.
            for p in order:
                dest = out / p / f"idle-{session}"
                print(f"Observing {p} session {session}", flush=True)
                params = [sys.executable, ROOT / "scripts/qa/wine.py", images[p], dest,
                          "--idle", str(duration), "--warmup", "2" if smoke else "60"]
                if p == "release":
                    params.append("--full")
                else:
                    params.extend(["--control", p])
                subprocess.run(params, check=True)
                data = report(dest)
                ensure(data["samples"] == duration + 1 and duration <= round(data["duration_s"], 5) < duration + 1,
                       "Incomplete observation")
                result["samples"][p].append(data)
            order = [*order[1:], order[0]]
    ensure(validate(home) == before, "One or more measured images changed")
    with (out / "comparison.json").open("x", encoding="utf-8") as f:
        json.dump(result, f, indent=2, allow_nan=False)
        f.write("\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("profiles", type=Path, help="Output of profiles.py")
    parser.add_argument("out", type=Path, help="New private evidence directory")
    parser.add_argument("--smoke", action="store_true", help="Short Wine rehearsal only. No qualification.")
    options = parser.parse_args()
    run(options.profiles.resolve(), options.out.resolve(), options.smoke)
