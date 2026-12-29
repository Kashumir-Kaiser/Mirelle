"""Adversarial evidence for the two-reader B06 stress cases."""
import csv
import json
from pathlib import Path
import tempfile
import unittest

import budgets
import replay


def reads():
    return [dict(begin_us=i*5000, end_us=i*5000+100, drawing=11+i%2, black=0, neither=0) for i in range(8)]


def submissions(name):
    return [dict(step=i, submit_us=1000+i*(100_000 if name == "paced" else 3000),
                 drawing=11 if name == "identical" or i % 2 else 12) for i in range(replay.SCENARIOS[name])]


def save(path, headings, rows):
    with path.open("x", encoding="utf-8", newline="") as stream:
        writer = csv.DictWriter(stream, headings.split(","))
        writer.writeheader()
        writer.writerows(rows)


class ColorComparison(unittest.TestCase):
    def test_both_processes_must_report_exact_matching(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            claim = {"rgb_tolerance": 0}
            line = ["rgb_tolerance=0"]
            self.assertEqual(replay.check_rgb(root, {}, []), 3)
            with self.assertRaisesRegex(ValueError, "RGB"):
                replay.check_rgb(root, claim, line)
            proof = root / "rgb-tolerance.txt"
            proof.write_bytes(b"0\n")
            self.assertEqual(replay.check_rgb(root, claim, line), 0)
            for config, logs in [({}, []), (claim, []), (claim, line * 2), (claim, ["rgb_tolerance=1"]),
                                 ({"rgb_tolerance": False}, line), ({"rgb_tolerance": 3}, line)]:
                with self.assertRaisesRegex(ValueError, "RGB"):
                    replay.check_rgb(root, config, logs)
            proof.write_bytes(b"3\n")
            with self.assertRaisesRegex(ValueError, "RGB"):
                replay.check_rgb(root, claim, line)


class LeadTimes(unittest.TestCase):
    def setUp(self):
        self.app = [
            dict(clip=1, trial=1, begin_us=4_000, ack_us=12_000),
            dict(clip=1, trial=2, begin_us=28_000, ack_us=33_000),
            dict(clip=2, trial=3, begin_us=100_000, ack_us=107_000),
        ]
        self.external = [dict(trial=i, read=i) for i in (1, 2, 3)]
        self.samples = [(5_000, 10_000, -1), (29_000, 31_000, 0), (101_000, 106_000, 0)]
        self.clips = [(40_000, 90_000), (116_000, 140_000)]

    def check(self):
        from x11_motion import lead_times
        return lead_times(self.app, self.external, self.samples, self.clips)

    def test_time_only_renewal_keeps_the_old_unknown(self):
        self.assertEqual(self.check(), dict(clips=2, acknowledgements=3, renewals=1, max_start_age_us=16_000))
        self.assertEqual(self.samples[0][2], -1)
        self.clips[1] = (116_001, 140_000)
        with self.assertRaisesRegex(ValueError, "Expired"):
            self.check()

    def test_no_missing_or_unrelated_acknowledgement(self):
        self.external[1]["read"] = 1
        with self.assertRaisesRegex(ValueError, "Unmatched"):
            self.check()
        self.external[1]["read"] = 2
        self.external.pop()
        with self.assertRaisesRegex(ValueError, "Missing"):
            self.check()

    def test_sequential_leads_account_for_expired_and_successful_attempts(self):
        from x11_motion import lead_markers
        config = dict(lead_protocol="sequential-v1")
        count = self.check()["acknowledgements"]
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            lead_markers(folder, {}, count)  # earlier captures use individual files
            with self.assertRaisesRegex(ValueError, "markers"):
                lead_markers(folder, config, count)
            streams = [(folder / "lead-requests.txt", b"???"), (folder / "lead-replies.txt", b"!!!")]
            for file, data in streams:
                file.write_bytes(data)
            lead_markers(folder, config, count)
            for wrong in ({}, dict(lead_protocol="other")):
                with self.assertRaisesRegex(ValueError, "protocol"):
                    lead_markers(folder, wrong, count)
            for file, data in streams:
                file.unlink()
                with self.assertRaisesRegex(ValueError, "markers"):
                    lead_markers(folder, config, count)
                for malformed in (data[1:], data + data[:1], data[1:] + b"X"):
                    file.write_bytes(malformed)
                    with self.assertRaisesRegex(ValueError, "markers"):
                        lead_markers(folder, config, count)
                file.write_bytes(data)

    def test_no_wait_during_playback_or_renewal_by_content(self):
        self.app[2]["begin_us"] = 89_000
        with self.assertRaisesRegex(ValueError, "during active"):
            self.check()
        self.app[2]["begin_us"] = 100_000
        self.app[1]["begin_us"] = 20_000
        with self.assertRaisesRegex(ValueError, "Renewed"):
            self.check()
        self.app[1]["begin_us"] = 28_000
        self.samples[1] = (21_000, 26_000, 0)
        with self.assertRaisesRegex(ValueError, "outside"):
            self.check()


class Replay(unittest.TestCase):
    def test_a_panic_or_unrelated_nonzero_exit_is_not_proof_of_detection(self):
        groups = {name: {who: dict(reads=20, unknown=0) for who in ("gdi", "x11")}
                  for name in replay.SCENARIOS}
        groups["identical"]["gdi"]["unknown"] = 2
        groups["burst"]["x11"]["unknown"] = 1
        report = dict(process_status=[101, 1], passed=False, scenarios=groups)
        rows = "".join(f"B06 {name} {n} updates 20 GDI reads {groups[name]['gdi']['unknown']} unidentified\n"
                       for name, n in replay.SCENARIOS.items())
        failure = ("thread panicked at replay.rs\nB06 unidentified GDI reads\n  left: 2\n right: 0\n"
                   "test result: FAILED. 0 passed; 1 failed;")
        log = rows + failure
        replay.check_rejection(report, log)
        for codes in ([0, 0], [101, 0], [1, 1], [101, 139], [0, 1]):
            with self.subTest(codes=codes), self.assertRaises(ValueError):
                replay.check_rejection(dict(report, process_status=codes), log)
        for bad in (log.replace("left: 2", "left: 1"), log.replace("20 GDI", "21 GDI"),
                    rows + rows + failure, rows, log + "panicked at shutdown"):
            with self.assertRaises(ValueError):
                replay.check_rejection(report, bad)
        groups["identical"]["gdi"]["unknown"] = 0
        report["process_status"] = [0, 1]
        success = rows.replace("reads 2 unidentified", "reads 0 unidentified") + "test result: ok. 1 passed; 0 failed;"
        replay.check_rejection(report, success)
        with self.assertRaises(ValueError):
            replay.check_rejection(report, success + "panicked at shutdown")

    def test_completed_gdi_failure_writes_a_failed_record_and_still_stops_the_run(self):
        from unittest.mock import patch
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "runner.log").write_text("B06 unidentified GDI reads\n")
            (root / "codes.txt").write_text("101 1\n")
            failure = dict(passed=False, scenarios=dict(identical=dict(gdi=dict(unknown=43))))
            with patch("replay.audit", return_value=failure) as audit:
                with self.assertRaisesRegex(ValueError, "Partial evidence"):
                    replay.check_driver(root, timed=True)
                audit.assert_not_called()
                with self.assertRaisesRegex(ValueError, "See replay.json"):
                    replay.check_driver(root, timed=False)
                audit.assert_called_once_with(root, native=False)
            self.assertEqual(json.loads((root / "replay.json").read_text()), failure)

    def test_reply_requires_the_real_driver_setting_and_cannot_be_disabled_for_timing(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            path = root / "x11-reply.txt"
            replay.check_reply(root, {})  # untouched legacy evidence
            with self.assertRaises(ValueError):
                replay.check_reply(root, {"x11_reply": True})
            for value in (False, True):
                config = {"x11_reply": value}
                path.write_text(str(value).lower(), encoding="ascii")
                replay.check_reply(root, config)
                for altered in ({}, {"x11_reply": not value}, {"x11_reply": int(value)}):
                    with self.assertRaises(ValueError):
                        replay.check_reply(root, altered)
                if value:
                    replay.check_reply(root, config, timed=True)
                else:
                    with self.assertRaises(ValueError):
                        replay.check_reply(root, config, timed=True)

    def test_unknowns_are_disjoint_and_fatal_including_boundaries(self):
        rows = reads()
        rows[0].update(drawing=-1, black=25, neither=28)
        rows[1].update(drawing=-1)
        rows[-1].update(drawing=-1, neither=30)
        result = replay.measurements(rows, "burst", 30)
        self.assertEqual([result[k] for k in ("unknown", "black", "mixed", "other_unmatched", "max_black_pixels")],
                         [3, 1, 1, 1, 25])
        self.assertTrue(result["expected_drawings_seen"])
        self.assertFalse(result["passed"])

    def test_disallow_fast_truncated_overlapping_or_contradictory_reads(self):
        for mutation in (dict(begin_us=1), dict(begin_us=5100), dict(drawing=13), dict(neither=1),
                         dict(black=2, neither=1, drawing=-1), dict(neither=31, drawing=-1), dict(black=-1)):
            rows = reads()
            rows[1].update(mutation)
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                replay.measurements(rows, "burst", 30)
        for name in ("paced", "rapid", "hold"):
            with self.subTest(name=name), self.assertRaises(ValueError):
                replay.measurements(reads(), name, 30)
        with self.assertRaises(ValueError):
            replay.measurements(reads()[:4], "burst", 30)

    def test_unrelated_observation_clocks_only_compare_durations(self):
        span = (100_000, 120_000)
        self.assertTrue(replay.measurements(reads(), "burst", 30, span)["passed"])
        with self.assertRaises(ValueError):
            replay.measurements(reads(), "burst", 30, span, True)
        with self.assertRaises(ValueError):
            replay.measurements(reads(), "burst", 30, (0, 55_000))

    def test_constant_image_in_changing_trial_and_other_way_round(self):
        rows = reads()
        self.assertFalse(replay.measurements(rows, "identical", 30)["passed"])
        for r in rows:
            r["drawing"] = 11
        self.assertTrue(replay.measurements(rows, "identical", 30)["passed"])
        self.assertFalse(replay.measurements(rows, "burst", 30)["passed"])

    def test_sequence_and_pacing(self):
        for name in replay.SCENARIOS:
            replay.updates(submissions(name), name)
        for mutation in (dict(step=0), dict(drawing=12), dict(submit_us=700)):
            rows = submissions("paced")
            rows[1].update(mutation)
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                replay.updates(rows, "paced")
        rows = submissions("rapid")
        with self.assertRaises(ValueError):
            replay.updates(rows[:-1], "rapid")
        for i, row in enumerate(rows):
            row["submit_us"] = i
        with self.assertRaises(ValueError):
            replay.updates(rows, "rapid")

    def test_empty_hold_needs_a_valid_header(self):
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "hold.csv"
            for raw in ("", "step,step,drawing\n", "step,submit_us,drawing\n0,0\n",
                        "step,submit_us,drawing\n0,1,11,11\n"):
                path.write_text(raw)
                with self.assertRaises(ValueError):
                    replay.read_log(path, "step,submit_us,drawing")

    def test_standalone_windows_replay_requires_exact_color_and_maps(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            for name in replay.SCENARIOS:
                folder = root / name
                folder.mkdir()
                save(folder / "submissions.csv", "step,submit_us,drawing", submissions(name))
                samples = reads()
                for i, r in enumerate(samples):
                    r.update(begin_us=i*1_500_000, end_us=i*1_500_000+50)
                    if name in ("identical", "hold"):
                        r.update(drawing=11)
                save(folder / "gdi.csv", "begin_us,end_us,drawing,black,neither", samples)
                (folder / "gdi-points.csv").write_bytes(b"begin_us,end_us,runs\n")
            pair = b"".join(bytes([n, 7, 7, 255]) * (384**2) for n in (0, 32))
            (root / "reference.bgra").write_bytes(pair)
            (root / "area.txt").write_text("0 0 384\n")
            (root / "gdi-source.txt").write_bytes(b"win32\n")
            (root / "point-format.txt").write_bytes(b"ABCKX-1\n")
            with self.assertRaisesRegex(ValueError, "exact RGB"):
                replay.audit(root, True)
            (root / "rgb-tolerance.txt").write_bytes(b"0\n")
            self.assertTrue(replay.audit(root, True)["passed"])
            self.assertFalse(budgets.collect("replay", root, native=True)["failed"])
            (root / "paced/gdi-points.csv").unlink()
            with self.assertRaisesRegex(ValueError, "Missing failure point"):
                replay.audit(root, True)

    def test_replays_require_both_observers_and_verified_transport(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            for name in replay.SCENARIOS:
                folder = root / name
                folder.mkdir()
                save(folder / "submissions.csv", "step,submit_us,drawing", submissions(name))
                samples = reads()
                for i, r in enumerate(samples):
                    r.update(begin_us=i*1_500_000, end_us=i*1_500_000+50)
                    if name in ("identical", "hold"):
                        r.update(drawing=11)
                for source in ("gdi", "x11"):
                    save(folder / (source + ".csv"), "begin_us,end_us,drawing,black,neither", samples)
            pair = b"".join(bytes([n, 7, 7, 255]) * (384**2) for n in (0, 32))
            (root / "reference.bgra").write_bytes(pair)
            (root / "area.txt").write_text("0 0 384\n")
            (root / "runner.sha256").write_text("f"*64)
            (root / "codes.txt").write_text("0 0")
            config = {"transport": "shared", "reader_sha256": "a"*64, "full_redraw": False}
            (root / "transport.json").write_text(json.dumps(config))
            log = "MIT-SHM=1\nopaque=147456\n" + "".join(f"{n} 8 X11 reads 0 unidentified\n" for n in replay.SCENARIOS)
            (root / "x11.log").write_text(log)
            self.assertTrue(replay.audit(root, False)["passed"])
            self.assertFalse(budgets.collect("replay", root)["failed"])
            with self.assertRaises(ValueError):
                replay.audit(root, True)
            (root / "codes.txt").write_text("0 1")
            self.assertFalse(replay.audit(root, False)["passed"])
            self.assertTrue(budgets.collect("replay", root)["failed"])
            for bad in (log.replace("SHM=1", "SHM=0"), log.replace("8 X11", "7 X11")):
                (root / "x11.log").write_text(bad)
                with self.assertRaises(ValueError):
                    replay.audit(root, False)
            (root / "reference.bgra").write_bytes(pair[:-1] + bytes([254]))
            with self.assertRaisesRegex(ValueError, "Alpha"):
                replay.audit(root, False)

    def test_screen_budget_will_not_ignore_a_missing_external_reader(self):
        # A cut-off transport directory cannot silently fall back to GDI.
        from unittest.mock import patch
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "x11.log").touch()
            with patch("presentation.audit", return_value={}):
                with self.assertRaises(FileNotFoundError):
                    budgets.collect("screen", root)

    def test_deliberate_faults_cannot_count_as_a_clean_screen_run(self):
        from unittest.mock import patch
        import saved
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "x11.log").touch()
            report = dict(negative_control=True, configuration={"overlay_sha256": "0"*64})
            with patch("x11_motion.audit", return_value=report), self.assertRaisesRegex(ValueError, "damage"):
                budgets.collect("screen", root)
            with self.assertRaisesRegex(ValueError, "damage"):
                saved.observation(root, "timed-shared", report, all_scales=False)


class ScreenClocks(unittest.TestCase):
    @staticmethod
    def anchors():
        return [dict(begin_us=zero+offset, end_us=zero+offset+width, unix_us=1_000_000+zero+offset+width//2)
                for zero in (200, 1_000_200, 2_000_200)
                for offset, width in ((0, 900), (1000, 12), (1030, 30))]

    def test_mapping_preserves_both_boundaries_and_uses_tight_brackets(self):
        from x11_motion import Calibration
        c = Calibration(self.anchors())
        self.assertEqual(c.max_span, 12)
        for t in (1206, 500_000, 1_000_206, 2_001_206):
            self.assertEqual(c.translate(t), t + 1_000_000)
            self.assertEqual(c.translate(c.translate(t), reverse=True), t)
        for t in (1205, 2_001_207):
            with self.assertRaisesRegex(ValueError, "outside clock"):
                c.translate(t)

    def test_partial_repeated_contradictory_and_jumping_clocks_fail(self):
        from x11_motion import Calibration
        rows = self.anchors()
        for damaged in (rows[:3], rows[:-1], rows[:3]*3,
                        [*rows[:3], *[dict(r, unix_us=r["unix_us"]+5000) for r in rows[3:]]],
                        [dict(rows[0], unix_us=2_000_000), *rows[1:]],
                        [dict(r, end_us=r["begin_us"]+600) for r in rows[::3] for _ in range(3)]):
            with self.assertRaises(ValueError):
                Calibration(damaged)

    def test_a_wide_calibration_triplet_cannot_establish_an_offset(self):
        from x11_motion import Calibration
        rows = [dict(begin_us=t, unix_us=t+1200, end_us=t+600) for t in range(0, 6000, 1000)]
        with self.assertRaisesRegex(ValueError, "uncertainty"):
            Calibration(rows)

