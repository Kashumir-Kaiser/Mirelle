"""Join each original acceptance rule to its observation. Run from any directory."""
import argparse
import csv
import json
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[2]
GROUPS = {
    "U": ("Unit tests", 18),
    "V": ("Generated cases and proofs", 6),
    "I": ("Integration", 14),
    "F": ("Faults and recovery", 10),
    "E": ("Journeys", 9),
    "UX": ("Interaction and access", 18),
    "N": ("Installation", 16),
    "B": ("Performance", 16),
    "D": ("Diagnostics", 10),
}
STATES = ("Pass", "In progress", "Blocked", "Fail")
# Four longer installation procedures span several paragraphs in the source plan.
PROCEDURES = {
    "N01": ("Use the standard account on a fresh offline Windows image. Test graphical and PowerShell deployment separately.",
            "One correct registration and Start entry. No elevation, trust import, download, reboot or startup entry."),
    "N02": ("Launch from Start, check activation a second time and open the picker from the tray by keyboard.",
            "One responsive reader and tray icon. No prompt, stolen focus, persistent worker, clipboard access or disk scan."),
    "N03": ("With Windows still offline, assemble the nine-page packet, split, extract and compress, review both images, cancel and restart.",
            "Check every file independently. Preserve originals and reject collisions. No partial saves, remembered draft, history or login launch."),
    "N16": ("Provision core and full profiles on independent blank Linux VMs with empty tool homes and caches.",
            "Complete setup, recovery, maintenance and verification for both profiles. Record elapsed time and failures independently."),
}


def plain(s):
    s = re.sub(r"\[([^]]+)\]\([^)]+\)", r"\1", s)
    return s.replace("**", "").replace(chr(96), "").replace("\\|", "|").strip()


def rows(path, columns):
    for i, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        if not re.match(r"^\| [A-Z]+\d+ \|", line):
            continue
        parts = [plain(c) for c in re.split(r"(?<!\\)\|", line)[1:-1]]
        if len(parts) != columns or not all(parts) or not line.endswith("|"):
            raise ValueError(f"Incomplete row at {path.name} line {i}")
        yield parts


def index(entries):
    result = {}
    for key, *values in entries:
        if key in result:
            raise ValueError(f"Duplicate case {key}")
        result[key] = values
    return result


def records(root=ROOT):
    docs = root / "docs"
    plan = docs / "plan"
    names = "verification", "interaction", "installation", "benchmarks", "diagnostics"
    rules = index((key, path.name, action, rule)
                  for path in (plan / f"{name}.md" for name in names)
                  for key, action, rule in rows(path, 3))
    installation = (plan / "installation.md").read_text(encoding="utf-8")
    for key, (action, rule) in PROCEDURES.items():
        if key in rules or not re.search(rf"^#{{2,3}} {key} · ", installation, re.MULTILINE):
            raise ValueError(f"Check the installation procedure for {key}")
        rules[key] = ["installation.md", action, rule]
    observations = index(rows(docs / "verification.md", 4))
    expected = {f"{prefix}{i+1:02}": group for prefix, (group, count) in GROUPS.items() for i in range(count)}
    for name, actual in [("requirements", rules), ("observations", observations)]:
        difference = actual.keys() ^ expected.keys()
        if difference:
            raise ValueError(f"Missing or unexpected {name} for {sorted(difference)}")
    results = []
    for key, group in expected.items():
        filename, action, rule = rules[key]
        state, record, observation = observations[key]
        if state not in STATES:
            raise ValueError(f"Unrecognized result for {key}")
        results.append(dict(id=key, group=group, status=state, record=record,
                            observation=observation, action=action, rule=rule, plan="docs/plan/" + filename))
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--csv", action="store_true", help="print UTF-8 CSV instead of JSON")
    args = parser.parse_args()
    result = records()
    sys.stdout.reconfigure(encoding="utf-8", newline="")
    if args.csv:
        writer = csv.DictWriter(sys.stdout, fieldnames=result[0])
        writer.writeheader()
        writer.writerows(result)
    else:
        print(json.dumps(result, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
