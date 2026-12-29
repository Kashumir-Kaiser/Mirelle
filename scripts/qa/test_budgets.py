"""The observer must fail a measured miss even when other sessions are fast."""
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import budgets


def stats(value, maximum=None, count=100):
    return dict(n=count, median=value / 2, p95=value, max=value if maximum is None else maximum)


class Budgets(unittest.TestCase):
    def test_live_preview_bytes_cover_warmup_and_do_not_hide_the_retained_area(self):
        from summarize import check_preview
        config = {"preview_layout": "fit-detail-v2"}
        row = dict(saved=1, request=dict(iteration=0, operation="image", previews=True, case="jpg12"),
                   pair_bytes=524288, pair_live_bytes=4489216)
        check_preview(row, config)
        legacy = dict(row)
        del legacy["pair_live_bytes"]
        check_preview(legacy, {})
        for trial, rules in [(legacy, config), (row, {}), (row, {"preview_layout": "unknown"}),
                             (dict(row, saved=0), config)]:
            with self.assertRaises(ValueError):
                check_preview(trial, rules)
        for bad in [-1, True, 1.0, 524287, 524288, 4489215, (8 << 20)+1]:
            with self.assertRaises(ValueError):
                check_preview(dict(row, pair_live_bytes=bad), config)

    def test_region_budget_replays_every_crop_and_detects_a_slow_corner(self):
        import paired
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            sessions = []
            for i in range(1, 4):
                folder = root / f"session-{i}"
                folder.mkdir()
                schedule = list(paired.order(i, 180))
                (folder / "order.txt").write_text("".join(f"{m} {x} {y}\n" for m, x, y in schedule))
                rows = ["iteration,x,y,first,full_us,window_us,full_surface_bytes,window_surface_bytes,pair_bytes\n"]
                delayed = 0
                for j, (first, x, y) in enumerate(schedule):
                    slow = i == 2 and (x, y) == (0, 0) and delayed < 2
                    delayed += int(slow)
                    us = 250001 if slow or not j else 125000
                    rows.append(f"{j},{x},{y},{first},350000,{us},36000000,{paired.window_bytes(x,y)},524288\n")
                (folder / "paired.csv").write_text("".join(rows))
                sessions.append(paired.session_result(folder, i, 180))
                self.assertEqual(sessions[-1]["window_ms"]["p95"], 125.)
            summary = root / "summary.json"
            data = dict(lane="libjpeg-turbo", sha256="a"*64, sessions=sessions)
            summary.write_text(json.dumps(data))
            result = budgets.collect("regions", root)
            self.assertTrue(result["failed"])
            self.assertEqual((len(result["metrics"]), result["missed"]), (18, 1))
            miss, = [r for r in result["metrics"] if r["status"] == "miss"]
            self.assertEqual((miss["series"], miss["metric"], miss["value"]), ("2", "JPEG crop at 0,0 p95", 250.001))
            with self.assertRaisesRegex(ValueError, "decoder"):
                budgets.collect("regions", root, native=True)
            data["lane"] = "WIC"
            sessions[1]["by_position"]["0,0"]["p95"] = 250.
            summary.write_text(json.dumps(data))
            with self.assertRaisesRegex(ValueError, "differs"):
                budgets.collect("regions", root, native=True)

    def test_a_dropped_resource_read_fails_even_when_every_job_was_sampled(self):
        settings = dict(suite="repeat", sessions=1, runs=50, warmup=False)
        case = {"merge": dict(jobs_sampled=50, job_peak_commit_mib={"max": 90})}
        for cadence, missed in (({"lost_snapshots": 0}, 0), ({"lost_snapshots": 8}, 1),
                                ({"observations_restarted": 3, "child_exit_restarts": 4}, 0)):
            data = dict(sessions=[dict(session=1, cases=case, cadence=cadence)])
            with patch.object(budgets.metrics, "load", return_value=settings), (
                    patch.object(budgets.metrics, "jobs", return_value=data)):
                result = budgets.collect("workloads", Path("test"))
            self.assertEqual(result["missed"], missed)
            self.assertEqual(result["failed"], bool(missed))
            if missed:
                row, = (m for m in result["metrics"] if m["status"] == "miss")
                self.assertEqual((row["metric"], row["value"]), ("resource snapshots lost", 8))

    def test_exact_boundary_missing_and_bad_measurements(self):
        data = budgets.Checks()
        data.check("B04", 1, "counts", None, "<=", 1000, "ms")
        self.assertFalse(data.report(False)["failed"])
        self.assertTrue(data.report(True)["failed"])
        data.trial("B05", 1, "edit", stats(50, 100), 50, 100)
        self.assertFalse(data.report(False)["failed"])
        data.trial("B04", 1, "cancel", stats(100), 100, 100, "<")
        self.assertTrue(data.report(False)["failed"])
        for wrong in [stats(25, count=99), stats(-1), stats(10, 9)]:
            with self.assertRaises(ValueError):
                data.trial("B05", 1, "edit", wrong, 50, 100)
        for wrong in [True, float("nan"), float("inf"), "23"]:
            with self.assertRaises(ValueError):
                data.check("B05", 1, "duration", wrong, "<=", 50, "ms")

    def test_a_display_change_invalidates_even_the_last_idle_interval(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "settled"
            root.mkdir()
            path = root / "settled.csv"
            items = ["dpi,mode,detail,warm_s,requested_s,elapsed_ms,cpu_100ns,frames,paper,tasks,ticks,geometry"]
            items.extend(f"{dpi},{mode},{detail},60,600,600021,300000,0,0,0,0,0"
                         for dpi in (96, 192) for mode in ("visible", "hidden", "locked") for detail in (0, 1))
            clean = "\n".join(items)
            path.write_text(clean + "\n")
            record = budgets.collect("settled", root)
            self.assertEqual(len(record["metrics"]), 60)
            self.assertFalse(record["failed"])
            path.write_text(clean[:-1] + "1\n")
            record = budgets.collect("settled", root)
            self.assertTrue(record["failed"])
            miss, = [v for v in record["metrics"] if v["status"] == "miss"]
            self.assertEqual((miss["metric"], miss["series"]), ("geometry", "192-locked-1"))

    def test_one_stall_still_fails(self):
        data = budgets.Checks()
        for i, peak in enumerate([10, 100, 101, 20]):
            data.edit(i, "valid", stats(9, peak))
        report = data.report(False)
        self.assertTrue(report["failed"])
        self.assertEqual(report["missed"], 1)
        offender, = [r for r in report["metrics"] if r["status"] == "miss"]
        self.assertEqual(offender["series"], "2")
        self.assertEqual(offender["value"], 101)

    def test_launch_miss_keeps_all_sessions_and_fails_command(self):
        with tempfile.TemporaryDirectory() as directory:
            out = Path(directory) / "result.json"
            runs = [{"release": {"window_ms": stats(200, count=50), "picker_ms": stats(v, count=50)}}
                    for v in [400, 501, 400]]
            with patch.object(budgets.metrics, "profiles", return_value={"sessions": runs}), (
                    patch("sys.argv", ["budgets.py", "--out", str(out), "--profiles", "series"])), (
                    patch("builtins.print")), self.assertRaises(SystemExit):
                budgets.main()
            single, = json.loads(out.read_text())
            self.assertEqual(single["missed"], 1)
            self.assertEqual(len(single["metrics"]), 6)

    def test_last_drawing_requires_a_full_slot_even_when_every_change_is_visible(self):
        for hold in (50_000, 99_999, 100_000):
            sample = dict(unknown_including_warmup=0, sample_hz=150, interval_us=stats(8000),
                          final_holds=dict(minimum_us=hold), clips={"Look": dict(fraction=1., display_abs_us=stats(10))})
            data = budgets.Checks()
            data.screen_groups({"192": sample}, "gdi ")
            self.assertEqual(data.report(False)["failed"], hold < 100_000)

    def test_unknown_hard_fails_even_when_every_change_is_visible(self):
        sample = dict(unknown_including_warmup=1, sample_hz=150, interval_us=stats(8000),
                      clips={"Saved": dict(fraction=1., display_abs_us=stats(1600))})
        with patch.object(budgets.presentation, "require_gdi"), (
                patch.object(budgets.presentation, "audit", return_value={"192": sample})), (
                patch("incident.recorded_gdi_pairs", return_value=["observed"] * 37)):
            result = budgets.collect("screen", Path("test"))
        self.assertTrue(result["failed"])
        self.assertEqual(result["missed"], 1)

    def test_a_late_turn_read_fails_the_budget_even_when_coverage_is_above_99_percent(self):
        sample = dict(unknown_including_warmup=0, sample_hz=150, interval_us=stats(8000),
                      clips={"Turn": dict(fraction=599/600, display_abs_us=stats(1600))})
        for reader in ("gdi", "x11"):
            for play in (0, 7):
                checks = budgets.Checks()
                late = dict(clip="Turn", play=play, drawings=[8], next_drawing=8, next_end_us=3587)
                group = dict(sample, missed_submissions=[late])
                checks.screen_groups({"192": group}, reader + " ")
                self.assertTrue(checks.report(False)["failed"])
                misses = [m for m in checks.rows if m["status"] == "miss"]
                self.assertEqual(len(misses), 1)
                self.assertEqual(misses[0]["series"], reader + " 192")

    def test_exact_saved_check_overrides_good_percentiles_on_both_paths(self):
        sample = dict(unknown_including_warmup=0, sample_hz=150, interval_us=stats(8000),
                      clips={"Saved": dict(fraction=.995, display_abs_us=stats(1600))})
        groups = {"192": sample}
        states = ["missed-gdi"] + ["observed"] * 36
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "gdi-source.txt").write_bytes(b"win32\n")
            (root / "rgb-tolerance.txt").write_bytes(b"0\n")
            for filename in ("scales.txt", "timed-format.txt", "probes.csv", "unknown.csv", "final-slot.txt",
                             "post-roll.txt", "pacing.txt"):
                (root / filename).touch()
            with patch.object(budgets.presentation, "audit", return_value=groups), (
                    patch("incident.recorded_gdi_pairs", return_value=states)):
                first = budgets.collect("screen", root, native=True)
                budgets.presentation.audit.assert_called_once_with(root, 100, track_submissions=True)
            (root / "gdi-source.txt").unlink()
            for native in (False, True):
                with self.assertRaisesRegex(ValueError, "display source"):
                    budgets.collect("screen", root, native=native)
            (root / "transport.json").touch()
            from x11_motion import apply_saved_rule
            record = dict(gdi=groups, x11=groups, process_status=[0, 0], passed=True)
            apply_saved_rule(record, states)
            self.assertFalse(record["passed"])
            self.assertTrue(record["aggregate_passed"])
            with patch("x11_motion.audit", return_value=record):
                second = budgets.collect("screen", root)
        for result in [first, second]:
            self.assertTrue(result["failed"])
            self.assertEqual(result["missed"], 1)
            misses = [m for m in result["metrics"] if m["status"] == "miss"]
            self.assertIn("Saved 0 missed-gdi", misses[0]["series"])


if __name__ == "__main__":
    unittest.main()

