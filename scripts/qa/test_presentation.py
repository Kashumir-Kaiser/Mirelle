"""Adversarial input checks for the independent B06 monitor."""
import csv
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import presentation as screen


def samples():
    # Times in us. Synthetic timestamps make both successful and rejected
    # traces reproducible without an actual screen, compositor or timer.
    updates = {}
    trace = []
    cursor = 0
    for name, play in screen.sessions(1):
        start = cursor + 60_000
        sequence = screen.FRAMES[name]
        base = 18 if play == -1 else 0
        final = start + len(sequence) * 100_000 + 45_000
        offsets = [n * 100_000 for n in range(len(sequence))]
        if play == -1:
            sequence, offsets = sequence[-1:], [0]
        elif play == -2:
            sequence, offsets = [3, 6, 7, 8], [0, 350_000, 400_000, 500_000]
        updates[name, play] = [(start, start + delay + 1000, final, drawing)
                               for delay, drawing in zip(offsets, sequence)]
        for t in range(cursor, final, 5_000):
            shown = [drawing for _, submitted, _, drawing in updates[name, play] if submitted < t]
            trace.append((t, t + 100, shown[-1] if shown else base))
        cursor = final
    trace.append((cursor + 1, cursor + 100, 0))
    return updates, trace


class Standalone(unittest.TestCase):
    def test_exact_rgb_cannot_be_assumed_from_a_clean_record(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "gdi-source.txt").write_bytes(b"win32\n")
            stamp = root / "rgb-tolerance.txt"
            for value in (None, b"3\n", b"0\n3\n", b"00\n", b"", b"0"):
                if value is not None:
                    stamp.write_bytes(value)
                with self.assertRaisesRegex(ValueError, "exact RGB"):
                    screen.require_gdi(root, native=True, timed=False)
            stamp.write_bytes(b"0\n")
            screen.require_gdi(root, native=True, timed=False)

    def test_no_missing_timed_protocol_can_qualify(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "gdi-source.txt").write_bytes(b"win32\n")
            (root / "rgb-tolerance.txt").write_bytes(b"0\n")
            files = ("scales.txt", "timed-format.txt", "probes.csv", "unknown.csv", "final-slot.txt",
                     "post-roll.txt", "pacing.txt")
            for name in files:
                (root / name).touch()
            screen.require_gdi(root, native=True, timed=True)
            for name in files:
                (root / name).unlink()
                with self.assertRaisesRegex(ValueError, name):
                    screen.require_gdi(root, native=True, timed=True)
                (root / name).touch()

    def test_source_and_reader_count_cannot_be_interchanged(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "rgb-tolerance.txt").write_bytes(b"0\n")
            source = root / "gdi-source.txt"
            for value in (None, b"wine-x11\n", b"windows\n"):
                if value is not None:
                    source.write_bytes(value)
                with self.assertRaisesRegex(ValueError, "display source"):
                    screen.require_gdi(root, native=True, timed=False)
            source.write_bytes(b"win32\n")
            (root / "192").mkdir()
            for name in ("transport.json", "192/x11.csv", "192/x11-masks.csv", "x11-reply.txt"):
                (root / name).touch()
                with self.assertRaisesRegex(ValueError, "two-reader"):
                    screen.require_gdi(root, native=True, timed=False)
                (root / name).unlink()

    def test_wine_rehearsal_needs_complete_successful_launch(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "rgb-tolerance.txt").write_bytes(b"0\n")
            (root / "gdi-source.txt").write_bytes(b"wine-x11\n")
            (root / "runner.sha256").write_text("a" * 64)
            (root / "runner.log").touch()
            status = root / "runner-status.txt"
            for stamp in (None, b"started\n", b"started\nreturned 1\n"):
                if stamp is not None:
                    status.write_bytes(stamp)
                with self.assertRaises(ValueError):
                    screen.require_gdi(root, native=False, timed=False)
            status.write_bytes(b"started\nreturned 0\n")
            screen.require_gdi(root, native=False, timed=False)
            (root / "gdi-source.txt").write_bytes(b"win32\n")
            with self.assertRaisesRegex(ValueError, "Wine recording"):
                screen.require_gdi(root, native=True, timed=False)


class Observation(unittest.TestCase):
    def test_last_turn_read_finishing_late_never_counts_even_in_warmup(self):
        for play in (0, 1):
            submissions, original = samples()
            _, last, stop, drawing = submissions["Turn", play][-1]
            # Recreate a read of drawing 8 that straddles stop. Both readers
            # got the right image too late on Turn 7 in the two-scale pilot.
            self.assertEqual(drawing, 8)
            for late in (3_587, 28_351):
                trace = [v for v in original if v[1] < last or v[0] > stop + late]
                trace.append((last + 1, stop + late, drawing))
                trace.sort()
                data = screen.inspect_scale(submissions, trace, 1, track_submissions=True)
                self.assertEqual(data["missed_submissions"], [
                    dict(clip="Turn", play=play, drawings=[8], next_begin_us=last + 1 - stop,
                         next_end_us=late, next_drawing=8)
                ])
                self.assertEqual(data["clips"]["Turn"]["observed"], 6 - int(play == 1))
            self.assertEqual(screen.inspect_scale(submissions, original, 1, track_submissions=True)
                             ["missed_submissions"], [])

    def test_both_readers_need_a_whole_final_hold_after_stop(self):
        updates, trace = samples()
        stop = updates["Saved", 1][-1][2]
        self.assertEqual(screen.post_roll(updates, trace, 1),
                         dict(begin_after_stop_us=1, duration_us=99, drawing=0))
        for last in ((stop - 6_000, stop - 5_015, 0), (stop - 1, stop + 1, 0),
                     (stop, stop, 0), (stop, stop + 1, 16), (stop + 1, stop + 20, -1)):
            with self.assertRaisesRegex(ValueError, "final read"):
                screen.post_roll(updates, trace[:-1] + [last], 1)

    def test_final_hold_starts_after_transfer_and_covers_the_storyboard(self):
        rows = []
        for (clip, play), updates in samples()[0].items():
            for start, submitted, stop, drawing in updates:
                rows.append(dict(dpi="192", clip=clip, play=str(play), drawing=drawing,
                                 request_us=start, complete_us=submitted + 100, stop_us=stop))
        self.assertEqual(screen.final_slots(rows), {192: dict(plays=10, minimum_us=143900)})
        for clip, play in (("Look", 0), ("Look", 1), ("Turn", -2), ("Turn", 1), ("Saved", 1)):
            group = [row for row in rows if (row["clip"], int(row["play"])) == (clip, play)]
            last = group[-1]
            stop = last["complete_us"] + 100_000
            self.assertEqual(screen.final_slots([dict(last, stop_us=stop)])[192]["minimum_us"], 100_000)
            for duration in (50_000, 99_999):
                with self.assertRaisesRegex(ValueError, "Short"):
                    screen.final_slots([dict(last, stop_us=last["complete_us"] + duration)])
            with self.assertRaisesRegex(ValueError, "transfer time"):
                screen.final_slots([dict(last, complete_us="")])
        reduced = next(r for r in rows if r["clip"] == "Saved" and r["play"] == "-1")
        with self.assertRaisesRegex(ValueError, "Shortened"):
            screen.final_slots([dict(reduced, stop_us=reduced["request_us"] + 799_999)])

    def test_late_screen_read_cannot_be_credited_by_extending_a_recording(self):
        updates = [(100_000, 100_200, 300_300, 1), (100_000, 200_200, 300_300, 2)]
        # The last read returns the right pixels but finishes past the recorded boundary.
        trace = [(97_000, 98_000, 0), (101_000, 102_000, 1),
                 (196_000, 197_000, 1), (203_000, 300_301, 2), (303_000, 304_000, 0)]
        check = screen.validate_play("Look", 1, updates, trace, [r[1] for r in trace])
        self.assertEqual((check["seen"], check["submitted"]), (1, 2))

    def test_pacing_counts_short_submissions_even_during_warmup(self):
        groups = {
            ("Saved", 0): [(0, 705330, 850000, 16), (0, 706118, 850000, 0)],
            ("Look", 1): [(850001, 850010, 1000000, 1), (850001, 885010, 1000000, 2)],
            ("Turn", -1): [(1000001, 1000002, 1700000, 8)],
        }
        self.assertEqual(screen.pacing(groups), dict(intervals=2, minimum_us=788, below_35000_us=1))
        groups.pop(("Saved", 0))
        self.assertEqual(screen.pacing(groups), dict(intervals=1, minimum_us=35000, below_35000_us=0))
        groups["Look", 1].reverse()
        with self.assertRaises(ValueError):
            screen.pacing(groups)

    def test_hold_alias_warmup_stall_and_reduced(self):
        updates, trace = samples()
        result = screen.inspect_scale(updates, trace, 1)
        self.assertEqual(result["combined"]["required"], 16)
        self.assertEqual(result["combined"]["observed"], 16)
        self.assertEqual(result["combined"]["display_abs_us"]["max"], 5100)
        self.assertEqual(result["stall_us"], 351_000)
        self.assertIsNone(result["combined"]["within_display_limits"])
        self.assertEqual(result["clips"]["Saved"]["observed"], 8)
        self.assertEqual(result["reduced_holds"], 3)

    def test_missing_display_change_counts_against_budget(self):
        updates, trace = samples()
        trace = [(a, b, 10 if drawing == 11 else drawing) for a, b, drawing in trace]
        result = screen.inspect_scale(updates, trace, 1)
        self.assertEqual(result["combined"]["observed"], 15)
        self.assertEqual(result["combined"]["required"], 16)
        self.assertEqual(result["combined"]["submitted"], 16)

    def test_unknown_screen_values_are_not_excluded_as_warmups(self):
        updates, trace = samples()
        when = updates["Saved", 1][0][0] + 105_000
        trace = [(a, b, -1 if a == when else drawing) for a, b, drawing in trace]
        result = screen.inspect_scale(updates, trace, 1)
        self.assertEqual(result["combined"]["unrecognized_samples"], 1)

    def test_replay_unknown_id_overlap_and_lost_observer(self):
        updates, trace = samples()
        t = updates["Turn", 1][0][0]
        for sample in ([(a, b, 3 if a == t + 175_000 else n) for a, b, n in trace],
                       [(a, b, 19 if a == t else n) for a, b, n in trace],
                       trace[:2] + trace[1:], trace[:-1],
                       [(a, b, n) for a, b, n in trace if a < t - 45_000 or a > t]):
            with self.assertRaises(ValueError):
                screen.inspect_scale(updates, sample, 1)

    def test_missing_clip_or_extra_frame_blocks_report(self):
        updates, trace = samples()
        del updates["Look", 0]
        with self.assertRaises(ValueError):
            screen.inspect_scale(updates, trace, 1)
        updates, trace = samples()
        group = updates["Saved", 1]
        group.append(group[-1])
        with self.assertRaises(ValueError):
            screen.inspect_scale(updates, trace, 1)
        updates, trace = samples()
        group = updates["Turn", -2]
        start, submitted, stop, _ = group[1]
        group[1] = start, submitted, stop, 4
        with self.assertRaises(ValueError):
            screen.inspect_scale(updates, trace, 1)

    def test_budget_and_sample_quality(self):
        result = dict(expected=100, submitted=100, seen=99, unknown=0,
                      submission_us=[1200] * 100, display_us=[35_000] * 99, first_us=1000)
        self.assertTrue(screen.rollup([result], True)["within_display_limits"])
        self.assertFalse(screen.rollup([dict(result, seen=98)], True)["within_display_limits"])
        self.assertFalse(screen.rollup([dict(result, display_us=[35_001] * 99)], True)["within_display_limits"])
        self.assertFalse(screen.rollup([dict(result, unknown=1)], True)["within_display_limits"])
        self.assertIsNone(screen.rollup([result], False)["within_display_limits"])

    def test_unknown_fails_even_when_all_changes_were_seen(self):
        updates, trace = samples()
        when = updates["Saved", 1][0][0] + 200_000
        trace = [(a, b, -1 if a == when else drawing) for a, b, drawing in trace]
        measured = screen.inspect_scale(updates, trace, 1)
        self.assertFalse(measured["combined"]["within_display_limits"])
        self.assertEqual(measured["combined"]["observed"], 16)
        data = {192: trace}
        r = dict(dpi=192, previous=11, next=12, end_us=when + 100, neither=0,
                 previous_only=3, next_only=1, both=8)
        self.assertEqual(screen.diagnose([r], data)[192], {"mixed_probes": 1})
        self.assertEqual(screen.diagnose([r], data, {192: 12})[192], {"mixed_probes": 1})
        with self.assertRaises(ValueError):
            screen.diagnose([r], data, {192: 13})
        other = dict(r, neither=1)
        self.assertEqual(screen.diagnose([other], data)[192], {"other_pixels": 1})
        for invalid in ([], [r, r], [dict(r, previous=12)], [dict(r, next_only=0)], [dict(r, both=-1)]):
            with self.assertRaises(ValueError):
                screen.diagnose(invalid, data)

    def test_render_costs_include_skips_and_locate_first_late_phase(self):
        def update(play, start, ready, submit):
            # Drawing 5 is due 200 ms into Turn, even if 4 expired.
            origin = play * 500_000
            due = origin + 200_000
            return dict(dpi=192, clip="Turn", play=play, drawing=5, pixels=271,
                        request_us=origin, render_us=due+start, ready_us=due+ready,
                        submit_us=due+submit, complete_us=due+submit+11, stop_us=due+150_000)

        rows = [update(0, 40_000, 42_000, 44_000), update(1, 35_001, 35_100, 35_200),
                update(2, 35_000, 35_001, 35_002), update(3, 34_900, 35_000, 35_001),
                update(4, -400, 0, 35_000)]
        result = screen.rendering(rows)[192]["Turn"]
        self.assertEqual(result["late_before_drawing"], 1)
        self.assertEqual(result["late_while_drawing"], 1)
        self.assertEqual(result["late_in_update"], 1)
        self.assertEqual(result["begin_abs_us"]["observations"], [35_001, 35_000, 34_900, 400])
        self.assertEqual(result["render_us"]["observations"], [99, 1, 100, 400])
        self.assertEqual(result["update_us"]["observations"], [100, 1, 1, 35_000])
        self.assertEqual(result["reply_us"]["observations"], [11] * 4)
        self.assertEqual(result["pixels"]["max"], 271)
        self.assertEqual(result["full_updates"], 0)
        self.assertEqual(screen.rendering([{"submit_us": 12}]), {})
        for key, value in [("render_us", 0), ("ready_us", 0), ("complete_us", 900_000),
                           ("pixels", 384 * 384 + 1), ("pixels", 0), ("pixels", None)]:
            with self.assertRaises(ValueError):
                screen.rendering([rows[0], dict(rows[1], **{key: value})])
        with self.assertRaises(ValueError):
            screen.rendering(rows[::-1])

    def test_when_skipping_a_turn_frame_its_slot_must_have_expired(self):
        # Even with a good p95, jumping from 4 to 6 in the 200 ms slot
        # would throw away drawing 5 before the clock reached 300 ms.
        updates, observations = samples()
        for n in (0, 1):
            group = updates["Turn", n]
            origin = group[0][0]
            without_five = [r for r in group if r[3] != 5]
            bad = [(r, origin + 298_999 if frame == 6 else at, end, frame)
                   for r, at, end, frame in without_five]
            with self.assertRaisesRegex(ValueError, "submitted before"):
                screen.validate_play("Turn", n, bad, observations, [v[1] for v in observations])
            record = dict(dpi=144, clip="Turn", play=n, request_us=0, stop_us=600_000, drawing=6,
                          render_us=298_999, ready_us=301_010, submit_us=302_004,
                          complete_us=302_103, pixels=10)
            with self.assertRaisesRegex(ValueError, "started before"):
                screen.rendering([record])
            screen.rendering([dict(record, render_us=299_000)])
            screen.rendering([dict(record, render_us=303_197, ready_us=304_000,
                                   submit_us=304_502, complete_us=305_265)])

    def test_slow_windows_call_cannot_mask_early_drawing(self):
        first = dict(dpi=96, clip="Look", play=1, drawing=1, request_us=0,
                     render_us=1, ready_us=200, submit_us=80_000, complete_us=82_000,
                     stop_us=180_000, pixels=300)
        second = dict(first, drawing=2, render_us=117_000, ready_us=117_100,
                      submit_us=126_000, complete_us=126_400)
        # Both attempts have a 46 ms submission gap. Only the second
        # attempt starts drawing before the 35 ms hold has actually ended.
        self.assertEqual(screen.rendering([first, second])[96]["Look"]["pixels"]["n"], 2)
        with self.assertRaisesRegex(ValueError, "transfer hold"):
            screen.rendering([first, dict(second, render_us=116_999)])
        next_play = dict(second, play=2, drawing=1, request_us=101_000, render_us=101_000)
        self.assertEqual(screen.rendering([dict(first, stop_us=100_000), next_play])[96]["Look"]["pixels"]["n"], 2)

    def test_all_scales_require_complete_in_order_observations(self):
        updates, trace = samples()
        with TemporaryDirectory() as directory:
            root = Path(directory)
            manifest = root / "scales.txt"
            scale_rows = "96\n120\n144\n168\n192\n"
            manifest.write_text(scale_rows, encoding="ascii")
            with self.assertRaises(ValueError):
                screen.recorded_scales(root)
            (root / "pacing.txt").write_text("35000\n", encoding="ascii")
            (root / "unknown.csv").write_text(
                "dpi,end_us,previous,next,neither,previous_only,next_only,both\n", encoding="ascii")
            probes = root / "probes.csv"
            probes.write_text("dpi,probes\n" + "".join(f"{dpi},300\n" for dpi in screen.ALL_SCALES))
            for bad in ("", "96\n144\n192\n", "96\n120\n120\n168\n192\n", scale_rows + "192\n"):
                manifest.write_text(bad, encoding="ascii")
                with self.assertRaises(ValueError):
                    screen.recorded_scales(root)
            manifest.write_text(scale_rows, encoding="ascii")

            def record(scales, overlap=False):
                with (root / "submissions.csv").open("w", newline="") as log, (
                        root / "samples.csv").open("w", newline="") as observer:
                    source, video = csv.writer(log), csv.writer(observer)
                    source.writerow(("dpi", "clip", "play", "request_us", "submit_us", "stop_us", "drawing"))
                    video.writerow(("dpi", "begin_us", "end_us", "drawing"))
                    for index, dpi in enumerate(scales):
                        origin = (index - int(overlap and dpi == 144)) * (trace[-1][1] + 2000)
                        for (clip, play), rows in updates.items():
                            source.writerows((dpi, clip, play, r + origin, t + origin, s + origin, n)
                                             for r, t, s, n in rows)
                        video.writerows((dpi, a + origin, b + origin, n) for a, b, n in trace)

            for missing in screen.ALL_SCALES:
                record([dpi for dpi in screen.ALL_SCALES if dpi != missing])
                with self.assertRaises(ValueError):
                    screen.audit(root, 1)
            record(screen.ALL_SCALES, overlap=True)
            with self.assertRaises(ValueError):
                screen.audit(root, 1)
            record(screen.ALL_SCALES)
            self.assertEqual(list(screen.audit(root, 1)), scale_rows.splitlines())
            (root / "timed-format.txt").write_text(screen.timed_points.FORMAT)
            for dpi in screen.ALL_SCALES:
                with self.assertRaisesRegex(ValueError, "timed map file"):
                    screen.audit(root, 1)
                (root / str(dpi)).mkdir()
                (root / str(dpi) / "gdi-masks.csv").write_bytes(screen.timed_points.HEADER)
            self.assertEqual(screen.audit(root, 1)["192"]["point_maps"]["maps"], 0)
            (root / "timed-format.txt").write_text("invalid")
            with self.assertRaisesRegex(ValueError, "map version"):
                screen.audit(root, 1)
            (root / "timed-format.txt").write_text(screen.timed_points.FORMAT)
            probes.write_text(probes.read_text().replace("144,300\n", ""))
            with self.assertRaises(ValueError):
                screen.audit(root, 1)

    def test_audit_requires_both_scales_in_order(self):
        updates, trace = samples()
        with TemporaryDirectory() as directory:
            root = Path(directory)
            with (root / "submissions.csv").open("w", newline="") as log, (
                    root / "samples.csv").open("w", newline="") as observer:
                source = csv.writer(log)
                video = csv.writer(observer)
                source.writerow(("dpi", "clip", "play", "request_us", "submit_us", "stop_us", "drawing"))
                video.writerow(("dpi", "begin_us", "end_us", "drawing"))
                for dpi, origin in ((96, 0), (192, trace[-1][1] + 2000)):
                    for (clip, play), rows in updates.items():
                        source.writerows((dpi, clip, play, r + origin, t + origin, s + origin, n)
                                         for r, t, s, n in rows)
                    video.writerows((dpi, a + origin, b + origin, n) for a, b, n in trace)
                    log.flush()
                    observer.flush()
                    if dpi == 96:
                        with self.assertRaises(ValueError):
                            screen.audit(root, 1)
            self.assertEqual(list(screen.audit(root, 1)), ["96", "192"])
            slot = root / "final-slot.txt"
            slot.write_text("50000\n", encoding="ascii")
            with self.assertRaisesRegex(ValueError, "final drawing duration"):
                screen.audit(root, 1)
            slot.write_text("100000\n", encoding="ascii")
            with self.assertRaisesRegex(ValueError, "final transfer"):
                screen.audit(root, 1)
            slot.unlink()
            with self.assertRaises(ValueError):
                screen.audit(root, 100)
            guard = root / "pacing.txt"
            guard.write_text("35000\n", encoding="ascii")
            for section in screen.audit(root, 1).values():
                self.assertEqual(section["pacing"]["below_35000_us"], 0)
                self.assertEqual(section["pacing"]["minimum_us"], 50000)
            guard.write_text("12000\n", encoding="ascii")
            with self.assertRaisesRegex(ValueError, "pacing"):
                screen.audit(root, 1)


if __name__ == "__main__":
    unittest.main()
