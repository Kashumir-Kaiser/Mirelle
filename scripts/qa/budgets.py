"""Check individual benchmark sessions from raw evidence. No cross-session averaging.

Writes all numeric misses before returning failure. A missing Windows-only
observation remains explicit in a compatibility run and fails --native.
This covers the supplied measurements only. It never certifies a release.
"""
import argparse
import json
import math
import operator
from pathlib import Path

import presentation
import summarize as metrics
from summarize import MIB, ensure

RELATIONS = {"<": operator.lt, "<=": operator.le, "==": operator.eq, ">=": operator.ge}


class Checks:
    def __init__(self):
        self.rows = []

    def check(self, case, series, name, value, relation, limit, unit):
        ensure(relation in RELATIONS, "Unknown budget rule")
        status = "missing"
        if value is not None:
            ensure(type(value) in (int, float) and math.isfinite(value), "Non-numeric observation")
            status = "met" if RELATIONS[relation](value, limit) else "miss"
        self.rows.append(dict(test=case, series=str(series), metric=name, value=value,
                              unit=unit, relation=relation, limit=limit, status=status))

    def trial(self, case, n, name, stats, limit, expected, relation="<="):
        ensure(stats["n"] == expected and 0 <= stats["median"] <= stats["p95"] <= stats["max"],
               "Missing or inconsistent trials")
        self.check(case, n, name + " p95", stats["p95"], relation, limit, "ms")

    def edit(self, n, name, data):
        self.trial("B05", n, name, data, 50, 100)
        self.check("B05", n, name + " maximum", data["max"], "<=", 100, "ms")

    def controls(self, root, edits_only=False):
        ui = metrics.ui(root / "ui")
        for kind, data in ui["input_ms"].items():
            self.edit("editor", kind, data)
        for size, operations in metrics.keyboard(metrics.table(root / "keyboard/keys.csv")).items():
            for kind, data in operations.items():
                self.edit(size + " spans", kind, data["total_ms"])
        if (root / "paste/paste.csv").is_file():
            pasted = metrics.paste(metrics.table(root / "paste/paste.csv"))
            self.edit("paste", "paste and validate", pasted["total_ms"])
            self.edit("paste", "undo", pasted["undo_ms"])
        if edits_only:
            return
        launches = metrics.launches(root / "startup")
        self.trial("B01", "release", "warm reader", launches["warm_reader_ms"], 500, 50)
        self.trial("B01", "release", "warm picker", launches["warm_to_picker_ms"]["all"], 500, 50)
        for session in metrics.drops(root / "drops")["sessions"]:
            n = session["session"]
            self.trial("B04", n, "drop to Cancel", session["cancel_button_ms"], 100, 100, "<")
            if session["counts_ms"]:
                self.trial("B04", n, "drop to counts", session["counts_ms"], 1000, 100)
            else:
                self.check("B04", n, "drop to counts p95", None, "<=", 1000, "ms")
        # This independent run has no screen observer. Keep submission
        # timing separate from the two readers' presentation scores.
        for clip, motion in metrics.motion(root / "timing").items():
            self.check("B06", clip, "minimum submission interval including warmup",
                       motion["minimum_gap_us"], ">=", 35_000, "us")
            self.check("B06", clip, "submitted", motion["submitted"] * 100 / motion["expected"],
                       ">=", 99, "%")
            self.check("B06", clip, "absolute submission error p95",
                       motion["absolute_error_ms"]["p95"], "<=", 35, "ms")
        for name in ("handles", "gdi", "user", "commit_bytes"):
            series = ui["resources"][name]
            value = series.get("delta") if series["available"] else None
            self.check("B07", "1000 cycles", name + " difference", value, "<=",
                       2 * MIB if name == "commit_bytes" else 2, "bytes" if name == "commit_bytes" else "count")

    def profiles(self, root):
        profiles = metrics.profiles(root)
        ensure(len(profiles["sessions"]) == 3, "Missing activation series")
        for i, session in enumerate(profiles["sessions"], 1):
            release = session["release"]
            self.trial("B01", i, "warm reader", release["window_ms"], 500, 50)
            self.trial("B01", i, "warm picker", release["picker_ms"], 500, 50)

    def screen(self, root, *, native=False):
        import incident
        dual = any((root / path).exists() for path in ("transport.json", "x11.log", "96/x11.csv", "192/x11.csv"))
        if native or not dual or (root / "gdi-source.txt").exists():
            presentation.require_gdi(root, native=native, timed=True)
        if dual:
            import x11_motion
            record = x11_motion.audit(root, 100)
            ensure(not record.get("negative_control"), "Injected screen damage is not a performance trial")
            self.check("B06", "both", "reader errors", sum(n != 0 for n in record["process_status"]), "==", 0, "count")
            for source in ("gdi", "x11"):
                self.screen_groups(record[source], source + " ")
            states = [record["saved_pairs"][str(n)] for n in incident.AFFECTED]
            readers = "GDI and X11"
        else:
            self.screen_groups(presentation.audit(root, 100, track_submissions=True), "")
            states = incident.recorded_gdi_pairs(root)
            readers = "GDI"
        for play, state in zip(incident.AFFECTED, states, strict=True):
            self.check("B06", f"{readers} Saved {play} {state}", "drawing 11 to 12 at 200%",
                       int(state == "observed"), "==", 1, "boolean")

    def screen_groups(self, groups, prefix):
        for scale, data in groups.items():
            dpi = prefix + str(scale)
            self.check("B06", dpi, "unidentified including warmup", data["unknown_including_warmup"], "==", 0, "reads")
            if "missed_submissions" in data:
                self.check("B06", dpi, "missed submissions including warmup",
                           sum(len(event["drawings"]) for event in data["missed_submissions"]), "==", 0, "drawings")
            if "final_holds" in data:
                self.check("B06", dpi, "minimum final hold including warmup",
                           data["final_holds"]["minimum_us"], ">=", presentation.SLOT_US, "us")
            if "pacing" in data:
                self.check("B06", dpi, "shortest within-clip submission interval",
                           data["pacing"]["minimum_us"], ">=", 35_000, "us")
            self.check("B06", dpi, "observation frequency", data["sample_hz"], ">=", 60, "Hz")
            self.check("B06", dpi, "observation interval p95", data["interval_us"]["p95"], "<=", 16667, "us")
            for clip, group in data["clips"].items():
                self.check("B06", dpi, clip + " complete", group["fraction"] * 100, ">=", 99, "%")
                self.check("B06", dpi, clip + " absolute error p95", group["display_abs_us"]["p95"], "<=", 35000, "us")

    def replay(self, root, *, native=False):
        import replay
        single_wine = not native and (root / "gdi-source.txt").exists()
        result = replay.audit(root, native=native, single_wine=single_wine)
        if "process_status" in result:
            self.check("B06", "both", "reader errors", sum(code != 0 for code in result["process_status"]),
                       "==", 0, "count")
        for name, scenario in result["scenarios"].items():
            for source in ("gdi", "x11"):
                if source in scenario:
                    data = scenario[source]
                    self.check("B06", name, source + " unidentified", data["unknown"], "==", 0, "reads")
                    self.check("B06", name, source + " expected drawings seen",
                               int(data["expected_drawings_seen"]), "==", 1, "boolean")

    def idle(self, root):
        for i in (1, 2, 3):
            record = metrics.idle(root / f"idle-{i}")
            ensure(record["b02_session_meets_budget"] is not None, "B02 requires a native full-length run")
            self.check("B02", i, "private working set median", record["median_private_ws_mib"], "<=", 16, "MiB")
            self.check("B02", i, "peak private commit", record["max_private_commit_mib"], "<=", 32, "MiB")
            self.check("B02", i, "CPU", record["cpu_percent_one_core"], "<", .1, "% of one CPU")

    def cancel(self, path):
        recorded = metrics.cancellations(path)["all"]
        self.check("B14", "40 requests", "broker acknowledgement p95",
                   recorded["synchronous_ack_us"]["p95"], "<", 100000, "us")
        self.check("B14", "40 requests", "cleanup maximum", recorded["cleanup_us"]["max"], "<", 2000000, "us")

    def planner(self, path):
        for case, result in metrics.planner(path).items():
            data = result["planner"]
            self.check("B09", case, "planner p95", data["elapsed_ns"]["p95"], "<=", 5000000, "ns")

    def settled(self, directory):
        for key, series in metrics.settled(directory).items():
            ensure(series["full_duration"], "Shortened rest interval")
            for counter in metrics.SETTLED_COUNTERS:
                self.check("B03", key, counter, series[counter], "==", 0, "count")

    def regions(self, root, *, native=False):
        """Keep the six positions distinct, including the far end of the stored JPEG."""
        from paired import POSITIONS, session_result
        report = metrics.load(root / "summary.json")
        ensure(report["lane"] == "WIC" if native else report["lane"] in ("WIC", "libjpeg-turbo"),
               "Unexpected JPEG decoder for the selected platform")
        digest = report["sha256"]
        ensure(isinstance(digest, str) and len(digest) == 64 and all(c in "0123456789abcdef" for c in digest),
               "Missing JPEG input identity")
        ensure(len(report["sessions"]) == 3, "Expected three paired crop sessions")
        for i, saved in enumerate(report["sessions"], 1):
            current = session_result(root / f"session-{i}", i, 30 * len(POSITIONS))
            ensure(current == saved, "Crop report differs from the scheduled observations")
            for x, y in POSITIONS:
                position = f"{x},{y}"
                self.trial("B13", i, f"JPEG crop at {position}", current["by_position"][position], 250, 30)

    def pans(self, root, *, native=False):
        import pans
        for trial in pans.audit(root, native=native):
            quality = trial["quality"]
            self.check("B13", quality, "display and detail", trial["peak_live"], "<=", 8 * MIB, "bytes")
            for location, values in trial["positions"].items():
                for operation, timings in values.items():
                    self.trial("B13", quality, f"JPEG {operation} at {location}", timings, 250, 30)

    def workloads(self, root, *, native=False):
        config = metrics.load(root / "build.json")
        suite = config["suite"]
        required = {"small": (30, 3, True), "large": (5, 1, True), "images": (30, 3, True),
                    "corpus": (1, 1, False), "repeat": (50, 1, False), "endurance": (12, 1, False)}
        ensure((config["runs"], config["sessions"], config["warmup"]) == required[suite],
               "Wrong repetitions, sessions or warmups for " + suite)
        result = metrics.jobs(root, config)
        for session in result["sessions"]:
            i = session["session"]
            groups = session["cases"]
            # Earlier monitors counted dropped queries. This is a failure
            # even when another sample in the same job provided counters.
            # A successful rescan has complete counters and a separate field.
            cadence = session["cadence"]
            if "lost_snapshots" in cadence:
                self.check("B08", i, "resource snapshots lost", cadence["lost_snapshots"], "==", 0, "count")
            if suite == "small":
                for operation in ("merge", "split", "extract"):
                    self.trial("B10", i, operation + " job", groups[operation]["job_ms"], 2000, 30)
                    self.trial("B10", i, operation + " elapsed", groups[operation]["elapsed_ms"], 2000, 30)
            if suite == "large":
                for operation in ("merge10000", "split100"):
                    self.check("B10", i, operation + " maximum job", groups[operation]["job_ms"]["max"],
                               "<=", 600000, "ms")
            if suite == "images":
                self.trial("B12", i, "PNG 2 MP", groups["png2"]["job_ms"], 3000, 30)
                jpg = groups["jpg12"]
                self.trial("B13", i, "JPEG initial comparison", jpg["comparison_ms"], 2000, 30)
                self.trial("B13", i, "JPEG new crop", jpg["crop_ms"], 250, 30)
                self.check("B13", i, "pair capacity", jpg["pair_bytes"]["max"], "<=", 8 * MIB, "bytes")
                if native or "preview_layout" in config:
                    self.check("B13", i, "displayed and retained bytes",
                               jpg.get("pair_live_bytes", {}).get("max"), "<=", 8 * MIB, "bytes")
            if suite == "corpus":
                minimum = session["min_ssim"]
                ensure("quality-85" in minimum and any(k.startswith("lossy-") for k in minimum)
                       and any(k.startswith("structure-") for k in minimum), "Missing quality evidence")
                for k, score in minimum.items():
                    if k.startswith(("structure-", "lossy-")) or k == "quality-85":
                        self.check("B13" if k == "quality-85" else "B11", i, k + " minimum",
                                   score, ">=", 1.0 if k.startswith("structure-") else .95, "SSIM")
            if suite in ("repeat", "endurance"):
                for operation, detail in groups.items():
                    self.check("B08", i, operation + " worker peak",
                               detail.get("job_peak_commit_mib", {}).get("max"), "<=", 768, "MiB")
                if suite == "endurance":
                    r = session["residency"]
                    self.check("B16", i, "eight-hour schedule", int(r["eight_hour_schedule"]), "==", 1, "flag")
                    self.check("B16", i, "post-soak jobs", r["post_soak"]["jobs"], "==", 100, "jobs")
                    self.check("B16", i, "post-soak broker commit delta", r["post_soak"].get("commit_change_mib"),
                               "<=", 2, "MiB")

    def report(self, native):
        ensure(bool(self.rows), "No applicable numeric checks")
        missed = sum(row["status"] == "miss" for row in self.rows)
        absent = sum(row["status"] == "missing" for row in self.rows)
        return dict(metrics=self.rows, missed=missed, missing=absent,
                    failed=missed > 0 or bool(native and absent))


def collect(kind, source, native=False):
    if not native and kind in ("edits", "controls", "settled"):
        from wine import check_trial
        check_trial(source.parent if kind == "settled" else source)
    checks = Checks()
    if kind in ("screen", "replay", "regions", "pans", "workloads"):
        getattr(checks, kind)(source, native=native)
    elif kind == "edits":
        checks.controls(source, edits_only=True)
    else:
        getattr(checks, kind)(source)
    return checks.report(native)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    kinds = ("workloads", "regions", "pans", "profiles", "controls", "edits", "screen", "replay", "planner", "settled", "idle", "cancel")
    for kind in kinds:
        p.add_argument("--" + kind, type=Path, action="append", default=[])
    p.add_argument("--native", action="store_true", help="Also fail missing native counters")
    p.add_argument("--out", type=Path, required=True, help="New result file, kept on a missed budget")
    args = p.parse_args()
    entries = []
    for kind in kinds:
        for path in getattr(args, kind):
            result = collect(kind, path, args.native)
            entries.append(dict(source=path.name, kind=kind, **result))
            print(f"{path.name} {kind}  {result['missed']} missed, {result['missing']} missing")
            for item in result["metrics"]:
                if item["status"] == "miss":
                    print(" ", item["test"], item["series"], item["metric"], item["value"], item["unit"])
    ensure(bool(entries), "Supply at least one evidence set")
    with args.out.open("x", encoding="utf-8") as stream:
        json.dump(entries, stream, indent=2, allow_nan=False)
        stream.write("\n")
    if any(e["failed"] for e in entries):
        raise SystemExit("One or more performance checks failed. All measured series are retained.")


if __name__ == "__main__":
    main()
