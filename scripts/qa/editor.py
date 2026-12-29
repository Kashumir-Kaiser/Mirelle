"""B05. Repeat native editing in a disposable Wine desktop and recheck all 1,500 actions."""
import argparse
import json
import os
from pathlib import Path
import re

import budgets
import desktop
import linux_context
import selection
import summarize
from summarize import ensure
from wine import check_trial

CASES = ("b05_extraction_action_paint_matches_approval", "b05_extraction_keeps_footer_targets_still",
         "b05_private_clipboard_paste_undo_and_approval", "b05_b07_cycles_and_input",
         "b05_keyboard_range_sizes")


def require_tests(log):
    names = re.findall(r"^test win::app::tests::(?:stress|ranges)::(\w+) \.\.\. ", log, re.MULTILINE)
    ensure(sorted(names) == sorted(CASES) and log.count("test result:") == 1 and
           "test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured;" in log and
           "7 action paints, 0 enabled-state mismatches" in log, "Incomplete editor run")


def run(folder):
    folder.mkdir(parents=True)
    env = os.environ.copy()
    for name in (*selection.OUTPUTS, "MIRELLE_UI_NATIVE", "MIRELLE_UI_CAPTURES", "MIRELLE_STARTUP_EXE"):
        env.pop(name, None)
    env.update(MIRELLE_WINE_TIMEOUT="600s", MIRELLE_DISPOSABLE_DESKTOP="1")
    env.update({k: desktop.wine_path(folder / path) for k, path in desktop.MEASURE.items()
                if path in ("paste", "ui", "keyboard")})
    desktop.gui_test(folder, env, "--ignored", "b05_", *selection.exclusions(env), context=True)


def audit(folder):
    check_trial(folder)
    ensure((folder / "runner-status.txt").read_bytes() == b"started\nreturned 0\n", "Missing exit record")
    require_tests((folder / "runner.log").read_text(encoding="utf-8"))
    identity = {}
    for name in ("runner", "launcher"):
        digest = (folder / (name + ".sha256")).read_text(encoding="ascii").strip()
        ensure(re.fullmatch("[0-9a-f]{64}", digest), "Invalid editor test signature")
        identity[name] = digest
    data = dict(ui=summarize.ui(folder / "ui"),
                keyboard=summarize.keyboard(summarize.table(folder / "keyboard/keys.csv")),
                paste=summarize.paste(summarize.table(folder / "paste/paste.csv")),
                linux_context=linux_context.inspect(folder / "context.json"), identity=identity)
    desktop.edit_clocks(data, False)
    data["budgets"] = budgets.collect("edits", folder)
    ensure(len(data["budgets"]["metrics"]) == 30 and not data["budgets"]["missing"],
           "Expected p95 and maximum for each of 15 input groups")
    return data


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--wine", action="store_true", help="Use a new private X display and its clipboard")
    mode.add_argument("--audit", action="store_true", help="Recalculate without starting any application")
    args = parser.parse_args()
    if args.wine:
        from benchmark import exclusive_trial
        with exclusive_trial():
            run(args.folder)
    report = audit(args.folder)
    path = args.folder / "summary.json"
    if args.wine:
        with path.open("x", encoding="utf-8") as output:
            print(json.dumps(report, indent=2, allow_nan=False), file=output)
    else:
        ensure(report == summarize.load(path), "Different editor recording")
    print("1,500 measured edits, 15 groups, 30 limits")
    for entry in report["budgets"]["metrics"]:
        if entry["status"] != "met":
            print(entry["series"], entry["metric"], entry["value"], entry["unit"])
    ensure(not report["budgets"]["failed"], "B05 missed one or more input limits")
