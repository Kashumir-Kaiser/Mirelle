"""Exercise selection and timing of the external workload sampler."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import time
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

import counters
import psutil
import measure
from measure import members, observe, requests
import sampling
from summarize import MIB, account, cadence, residency, table

CONFIG = dict(system="Linux", sample_period_ms=50, sampler="private-session", interval_s=0)


class Sampler(unittest.TestCase):
    def test_endurance_rotation_and_post_soak_recovery(self):
        config = dict(suite="endurance", runs=12, warmup=False, interval_s=600, recovery_s=30)
        generated = requests(SimpleNamespace(**config, corpus=Path()), 1)
        self.assertEqual([r["operation"] for r in generated[:48]], ["merge", "image", "split", "cancel"] * 12)
        self.assertEqual([r["case"] for r in generated[48:]], ["post-merge", "post-png2"] * 50)
        self.assertTrue(all(r["inputs"] == ["ramp.png", "arrow.jpg"] for r in generated[1:48:4]))
        rows = [dict(request=req, start_ms=min(i, 48)*600000 + max(0, i - 48)*200 + 4, elapsed_ms=160)
                for i, req in enumerate(generated)]
        for i, row in enumerate(rows[:48]):
            row["scheduled_ms"] = 600000*i
        samples = [dict(elapsed_s=k, root_rss=4096, private_commit=2*MIB, children=0,
                        sequence="", handles_or_fds=4) for k in [*range(28850), 28849.7]]
        samples[-1].update(private_commit=3*MIB)
        metrics = residency(rows, samples, config)
        self.assertTrue(metrics["eight_hour_schedule"])
        self.assertEqual(metrics["intervals_checked"], 49)
        self.assertEqual(metrics["post_soak"]["commit_change_mib"], 1)
        for broken in [rows[:-1], rows[:48] + [dict(rows[48], start_ms=28799000)] + rows[49:],
                       rows[:-1] + [dict(rows[-1], scheduled_ms=28800000)]]:
            with self.assertRaises(ValueError):
                residency(broken, samples, config)
        with self.assertRaises(ValueError):
            residency(rows, samples[:-1], config)
        with self.assertRaises(ValueError):
            residency(rows, samples[:200] + samples[240:], config)
        for value in (dict(warmup=True), dict(runs=0), dict(runs=13)):
            with self.assertRaises(ValueError):
                requests(SimpleNamespace(**(config | value), corpus=Path()), 1)

    def test_accounting_distinguishes_commit_and_samples(self):
        linux = {"system": "Linux", "accounting": "getrusage"}
        windows = {"system": "Windows", "accounting": "job-object"}
        usage = dict(invocations=3, processes=6, read_bytes=1077, written_bytes=243,
                     peak_commit=768 * MIB)
        result = dict(parent_cpu_100ns=1000000, worker_cpu_100ns=5000000)
        self.assertEqual(account(result, {}), [])
        self.assertNotIn("job_peak_commit_mib", account(result, linux))
        self.assertAlmostEqual(result["total_cpu_s"], .6)
        with self.assertRaises(ValueError):
            account(result, windows)
        sample = dict(result, windows_jobs=usage)
        self.assertIn("job_peak_commit_mib", account(sample, windows))
        self.assertEqual(sample["job_peak_commit_mib"], 768)
        self.assertEqual(sample["job_invocations"], 3)
        with self.assertRaises(ValueError):
            account(sample, linux)
        for broken in [dict(usage, processes=2), dict(usage, invocations=0), dict(usage, peak_commit=0),
                       dict(usage, peak_commit=768 * MIB + 1), dict(usage, read_bytes=-1), dict(usage, path="a")]:
            with self.assertRaises(ValueError):
                account(dict(result, windows_jobs=broken), windows)
        for bad in (float("nan"), None, True, -1):
            with self.assertRaises(ValueError):
                account(dict(result, worker_cpu_100ns=bad), linux)

    def test_paired_order_size_and_count(self):
        seed = 41
        rows = []
        for case, size in sampling.CASES.items():
            for n in range(31):
                seed = (seed * 6364136223846793005 + 1) % 2**64
                rows.append(dict(case=case, iteration=n, optimized_first=seed >> 63,
                                 bytes=size * 4, reference_ns=2000, candidate_ns=1000))
        result = sampling.summarize(rows, 41)
        self.assertEqual(result["crop"]["paired"]["median_percent"], -50)
        self.assertEqual(result["tall"]["candidate_ns"]["n"], 30)
        with self.assertRaises(ValueError):
            sampling.summarize(rows, 42)
        for bad in (rows[1:], [dict(rows[0], bytes=1)] + rows[1:],
                    [dict(rows[0], candidate_ns=0)] + rows[1:], rows[::-1]):
            with self.assertRaises(ValueError):
                sampling.summarize(bad, 41)

    def test_rate_gaps_and_regressing_counters(self):
        series = [{"elapsed_s": t, "late_ms": .5, "collect_ms": 7, "lost_snapshots": count}
                  for t, count in ((.007, 0), (.057, 0), (.207, 1))]
        result = cadence(series, CONFIG)
        self.assertEqual(result["gaps_over_100_ms"], 1)
        self.assertAlmostEqual(result["period_ms"]["max"], 150.)
        self.assertEqual(result["lost_snapshots"], 1)
        self.assertNotIn("gaps_over_100_ms", cadence(series, dict(CONFIG, interval_s=600)))
        for rows in (series[::-1], series + series[-1:], series + [dict(series[0], elapsed_s=.8)]):
            with self.assertRaises(ValueError):
                cadence(rows, CONFIG)
        with self.assertRaises(ValueError):
            cadence(series, dict(CONFIG, system="Windows"))

    def test_storage_samples_require_every_observation_including_zero(self):
        rows = [dict(elapsed_s=t, free_bytes=n) for t, n in enumerate([100, 0, 80])]
        result = cadence(rows, {"storage_samples": True})
        self.assertEqual(result["minimum_free_bytes"], 0)
        self.assertEqual(result["end_free_bytes"], 80)
        for broken in (None, -1, "NA", 1 << 64):
            with self.assertRaises(ValueError):
                cadence([rows[0], dict(rows[1], free_bytes=broken)], {})
        with self.assertRaises(ValueError):
            cadence([dict(elapsed_s=1)], {"storage_samples": True})

    def test_retired_child_invalidates_only_the_current_collection_attempt(self):
        root, early, ended, current = Mock(), Mock(), Mock(), Mock()
        root.is_running.return_value = True
        early.memory_info.return_value.rss = 65536
        ended.memory_info.side_effect = psutil.NoSuchProcess(89)
        current.memory_info.return_value.rss = 8192
        current.is_running.return_value = True
        with (patch.object(measure, "members", side_effect=[[early, ended], [current]]) as scan,
              patch.object(measure, "tree_memory", return_value=(10, 20, 30)) as private):
            self.assertEqual(measure.sample_tree(root, True), (1, 8192, (10, 20, 30), 1))
        self.assertEqual(scan.call_count, 2)
        private.assert_called_once_with(root, [current])
        with patch.object(measure, "members", return_value=[ended]) as scan:
            with self.assertRaisesRegex(RuntimeError, "Unstable process tree"):
                measure.sample_tree(root, True)
            self.assertEqual(scan.call_count, 3)
        for error in (psutil.AccessDenied(89), PermissionError("private")):
            ended.memory_info.side_effect = error
            with patch.object(measure, "members", return_value=[ended]) as scan, self.assertRaises(type(error)):
                measure.sample_tree(root, True)
            self.assertEqual(scan.call_count, 1)

    def test_native_invalid_parameter_requires_an_exited_child(self):
        native, root, child = Mock(), Mock(), Mock()
        with patch.object(counters, "WIN", native):
            for code, alive in [(87, False), (87, True), (5, False)]:
                error = OSError()
                error.winerror = code
                child.is_running.return_value = alive
                native.sample.side_effect = [dict(private_ws=1, private_commit=2), error]
                with self.assertRaises(OSError) as raised:
                    counters.tree_memory(root, [child])
                self.assertEqual(isinstance(raised.exception, ProcessLookupError), code == 87 and not alive)

    @unittest.skipUnless(sys.platform.startswith("linux"), "Linux /proc descriptor query")
    def test_denied_descriptor_read_requires_a_confirmed_process_exit(self):
        proc, root = Mock(), Mock()
        root.num_fds.side_effect = psutil.AccessDenied(91)
        proc.poll.return_value = None
        root.memory_info.return_value.vms = 4096
        with self.assertRaises(psutil.AccessDenied):
            measure.handle_count(proc, root)
        proc.wait.assert_not_called()
        root.memory_info.return_value.vms = 0
        proc.wait.side_effect = subprocess.TimeoutExpired("worker", .5)
        with self.assertRaises(psutil.AccessDenied):
            measure.handle_count(proc, root)
        proc.wait.side_effect = None
        proc.wait.return_value = proc.returncode = 101
        with patch("builtins.print") as report:
            self.assertIsNone(measure.handle_count(proc, root))
            self.assertIn(101, report.call_args.args)
        for status in (0, 101):
            proc.poll.return_value = proc.returncode = status
            with patch("builtins.print") as report:
                self.assertIsNone(measure.handle_count(proc, root))
                self.assertIn(status, report.call_args.args)
            self.assertEqual(proc.returncode, status)

    def test_exit_restarts_cannot_be_missing_or_confused_with_older_losses(self):
        config = dict(CONFIG, child_restart_limit=2)
        rows = [dict(elapsed_s=t, collect_ms=1, late_ms=0, child_exit_restarts=n)
                for t, n in enumerate((0, 2, 1))]
        data = cadence(rows, config)
        self.assertEqual((data["child_exit_restarts"], data["observations_restarted"]), (3, 2))
        self.assertNotIn("lost_snapshots", data)
        for bad in (-1, 3, "", None, "01"):
            with self.assertRaises(ValueError):
                cadence([dict(rows[0], child_exit_restarts=bad)], config)
        for invalid in (CONFIG, dict(config, child_restart_limit=3)):
            with self.assertRaises(ValueError):
                cadence(rows, invalid)
        with self.assertRaises(ValueError):
            cadence([dict(rows[0], lost_snapshots=0)], config)

    def test_observation_denial_survives_cleanup_without_error_text(self):
        def denied(_exe, folder, samples, interval, recovery, slots):
            (folder / "active").write_text("2", encoding="ascii")
            (folder / "results.jsonl").write_text('{"sequence":1}\n', encoding="utf-8")
            raise PermissionError("sensitive path")

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            fixture = root / "corpus.json"
            fixture.write_text("{}", encoding="utf-8")
            args = SimpleNamespace(suite="repeat", runs=2, warmup=False, interval=0,
                                   sessions=1, corpus=root, linux_context=False, out=root / "lab")
            with patch.object(measure, "compile_test", return_value=(fixture, fixture)), (
                    patch.object(measure.sp, "check_output", return_value="test build")), (
                    patch.object(measure, "drive", side_effect=denied)), self.assertRaises(PermissionError):
                measure.main(args)
            session = args.out / "session-1"
            result = json.loads((session / "failure.json").read_text(encoding="utf-8"))
            self.assertGreaterEqual(result.pop("free_bytes"), 0)
            self.assertEqual(result, dict(stage="Observe", error="PermissionError", sequence="2"))
            self.assertEqual(json.loads((session / "results.jsonl").read_text()), {"sequence": 1})

    def test_out_of_space_does_not_count_as_a_cancellation(self):
        from summarize import check_cancellation
        config = {"cancel_reply": True}
        row = dict(cancelled_before_part=2, saved=0, candidates=[], cancel_ms=0.25, prepare_ms=114)
        check_cancellation(row, {})  # Compatibility with the initial test format.
        ok = dict(row, cancel_code="CANCELLED", cancel_index=1)
        check_cancellation(ok, config)
        for bad in (row, dict(ok, cancel_code="NO_SPACE"), dict(ok, saved=1),
                    dict(ok, cancel_index=2), dict(ok, cancel_index=True), dict(ok, cancel_ms=130)):
            with self.assertRaises(ValueError):
                check_cancellation(bad, config)

    def test_preparation_error_survives_cleanup_with_its_original_code(self):
        failure = dict(stage="Validate", index=0, cancel_planned=True, cancel_requested=False,
                       result="NO_SPACE", published_entries=0)

        def stop_early(_exe, folder, samples, interval, recovery, slots):
            self.assertEqual((interval, recovery, slots), (600, 30, 48))
            (folder / "active").write_text("35", encoding="ascii")
            (folder / "failure.json").write_text(json.dumps(failure), encoding="utf-8")
            (folder / "results.jsonl").write_text('{"sequence":34}\n', encoding="utf-8")
            samples.write_text("elapsed_s,free_bytes\n21001.95,240000000\n", encoding="ascii")
            return 101

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            fixture = root / "corpus.json"
            fixture.write_text("{}", encoding="utf-8")
            args = SimpleNamespace(suite="endurance", runs=12, warmup=False, interval=600,
                                   sessions=1, corpus=root, linux_context=False, out=root / "lab")
            with patch.object(measure, "compile_test", return_value=(fixture, fixture)), (
                    patch.object(measure.sp, "check_output", return_value="test build")), (
                    patch.object(measure, "drive", side_effect=stop_early)), (
                    patch.object(measure.shutil, "disk_usage", return_value=SimpleNamespace(free=240000000))), (
                    self.assertRaisesRegex(RuntimeError, "status 101")):
                measure.main(args)
            session = args.out / "session-1"
            result = json.loads((session / "failure.json").read_text(encoding="utf-8"))
            self.assertEqual(result, dict(failure, status=101, sequence="35", free_bytes=240000000))
            self.assertEqual(list(session.glob("synthetic-*")), [])
            self.assertEqual(table(session / "samples.csv")[0]["free_bytes"], "240000000")
            self.assertEqual(json.loads((session / "results.jsonl").read_text()), {"sequence": 34})
            self.assertFalse((session / "checks.json").exists())

    @unittest.skipUnless(sys.platform.startswith("linux"), "Private-session adapter is Linux-only")
    def test_child_job_groups_and_unrelated_sessions(self):
        # Test a new process group inside the private session, as used by
        # the broker, and ensure the driver and the parent are excluded.
        child = "import sys; sys.stdin.readline()"
        root = ("import subprocess, sys\n"
                "with subprocess.Popen([sys.executable, '-c', sys.argv[1]], "
                "stdin=subprocess.PIPE, process_group=0) as process:\n"
                "    print(process.pid, flush=True)\n"
                "    sys.stdin.readline()\n"
                "    process.stdin.close()\n"
                "    process.wait(timeout=5)\n")
        with subprocess.Popen([sys.executable, "-c", root, child], start_new_session=True,
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as proc:
            try:
                wanted = int(proc.stdout.readline())
                owner = psutil.Process(proc.pid)
                self.assertEqual([p.pid for p in members(owner, True)], [wanted])
                self.assertEqual([p.pid for p in members(owner)], [wanted])
            finally:
                proc.stdin.close()
                proc.wait(timeout=10)
        self.assertEqual(proc.returncode, 0)

    @unittest.skipUnless(sys.platform.startswith("linux"), "Private-session adapter is Linux-only")
    def test_real_sampler_reports_duration_and_sequence(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "active").write_text("12", encoding="ascii")
            start = time.perf_counter()
            with subprocess.Popen([sys.executable, "-c", "import time; time.sleep(.5)"],
                                  start_new_session=True) as proc:
                result = observe(proc, start, root, root / "samples.csv", 0, True)
            self.assertEqual(result, 0)
            rows = table(root / "samples.csv")
            self.assertEqual({r["sequence"] for r in rows}, {"12"})
            self.assertTrue(all(int(r["children"]) == 0 for r in rows))
            self.assertTrue(all(int(r["free_bytes"]) >= 0 for r in rows))
            self.assertGreaterEqual(cadence(rows, dict(CONFIG, child_restart_limit=2))["samples"], 2)


if __name__ == "__main__":
    unittest.main()
