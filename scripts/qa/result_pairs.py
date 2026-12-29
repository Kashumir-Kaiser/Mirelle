"""Join the 37 original failures to two independent full result-window recordings."""
import argparse
from hashlib import sha256
import json
from pathlib import Path

import incident
from notice_records import event_times
import result_records
from summarize import ensure, load, table


def trial(folder, path, reference):
    info = load(folder / "identity.json")
    ensure(info["transport"] == path and info["dpi"] == 192 and info["plays"] == 101,
           "Expected full 200% result window test on each display")
    report = result_records.audit(folder, reference)
    ensure(report == load(folder / "summary.json") and report["changes"] == 909 and
           report["reads"] == report["processing"]["checked"], "Incomplete result trial")
    signature = tuple(info[k] for k in ("reference", "reader", "watch", "notice"))
    return signature, report, table(folder / "updates.csv"), table(folder / "result.csv")


def measurements(play, match, events, timings):
    ensure(play == match["play"], "Different play number")
    start = event_times(events[play * 9 + 2])[0]
    first = match["server_11_us"] - start
    second = match["server_12_us"] - start
    end = event_times(events[play * 9 + 9])[0] - start
    gap = match["first_12_us"] - match["last_11_us"]
    ensure(0 < first < second < end and gap > 0 and min(match["reads_11"], match["reads_12"]) >= 1,
           "Missing or disordered transition from drawing 11 to 12")
    return dict(server11_ms=first // 1000, server12_ms=second // 1000,
                drawing11_ms=(second-first) // 1000, screen11=match["reads_11"], screen12=match["reads_12"],
                last11_to_first12_us=gap, done_checks=int(timings[play*8 + 7]["focus_checks"]))


def check(original, shared, copied, reference):
    digest = sha256((original / "samples.csv").read_bytes()).hexdigest()
    ensure(digest == incident.ORIGINAL_SHA256, "Changed original recording")
    past = list(incident.original_rows(table(original / "samples.csv"), incident.windows(original)))
    ensure([r["play"] for r in past] == list(incident.AFFECTED), "Missing or changed original failure")
    rows = [dict(csv_row=r["csv_row"], play=r["play"], warmup=int(r["play"] == 0),
                 initial_elapsed_us=r["completion_in_play_us"]) for r in past]
    windows = {}
    origins = set()
    checks = 0
    for path, folder in (("shared", shared), ("copied", copied)):
        signature, report, events, timings = trial(folder, path, reference)
        origins.add(signature)
        checks += sum(int(r["focus_checks"]) for r in timings[7::8])
        windows[path] = {k: v for k, v in report.items() if k != "affected"}
        for row, match in zip(rows, report["affected"], strict=True):
            values = measurements(row["play"], match, events, timings)
            row.update({path + "_" + k: v for k, v in values.items()})
    ensure(len(origins) == 1, "Different renderer, drawings or observers")
    (source, runner, poll, server), = origins
    return dict(reads=rows, dpi=192, affected=len(rows), verified_per_display=101,
                exact_screen_reads=sum(w["reads"] for w in windows.values()),
                changes=sum(w["changes"] for w in windows.values()),
                focus_checks_through_final_frame=checks, original_sha256=digest,
                references=source, test_sha256=runner, poll_sha256=poll, event_sha256=server,
                displays=windows)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("original", "shared", "copied", "reference", "out"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    results = check(args.original, args.shared, args.copied, args.reference)
    args.out.mkdir(parents=True)
    (args.out / "Mirelle-result-window.csv").write_bytes(incident.export(results))
    (args.out / "result-window.json").write_text(json.dumps(results, indent=2) + "\n", encoding="ascii")
    print(f'{results["affected"]} matched pairs per display, {results["exact_screen_reads"]} exact reads.')

