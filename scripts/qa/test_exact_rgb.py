"""One exported row must account for the same original play in every reader."""
from copy import deepcopy
import unittest

import exact_rgb
from incident import AFFECTED
from presentation import ALL_SCALES, FRAMES


def observations():
    records = [dict(csv_row=i + 2, play=n, completion_in_play_us=203_000)
               for i, n in enumerate(AFFECTED)]
    events = dict(passed=True, failed={}, runs={}, controls={}, one_level={})
    for path, prefix, base in (("shared", "", 100), ("copied", "copy_", 700)):
        events["runs"]["timed-" + path] = dict(plays={str(n): "observed" for n in AFFECTED})
        for r in records:
            r[prefix + "retest_request_us"] = base
            for who, begin in (("gdi", 12), ("x11", 11)):
                r[prefix + who + "_last11_us"] = base + begin
                r[prefix + who + "_first12_us"] = base + 22
        for key in ("controls", "one_level"):
            log = {"observers": {}}
            if key == "one_level":
                log["overlay_kind"] = "one-level"
            for reader in ("gdi", "x11"):
                log["observers"][reader] = dict(by_play={str(n): dict(inside=2, found=3) for n in AFFECTED})
            events[key][path] = log
    return records, events


class ExactColor(unittest.TestCase):
    def test_skipped_and_unobserved_changes_are_never_interchangeable(self):
        rows = []
        expected = {}
        for dpi in ALL_SCALES:
            clips = {}
            expected[str(dpi)] = {"clips": clips}
            for clip, frames in FRAMES.items():
                n = 100 * len(frames)
                done = n - int((dpi, clip) == (144, "Turn"))
                clips[clip] = dict(required=n, observed=done, submitted=done,
                                   within_display_limits=True, display_abs_us=dict(n=done, p95=12_345))
                for play in range(101):
                    for i, frame in enumerate(frames):
                        if (dpi, clip, play, frame) == (144, "Turn", 65, 5):
                            continue
                        record = dict(dpi=dpi, clip=clip, drawing=frame, play=play,
                                      request_us=0, render_us=i * 100_000)
                        if (dpi, clip, play, frame) == (144, "Turn", 65, 6):
                            resume = record
                        rows.append(record)
        report = {"gdi": expected, "x11": deepcopy(expected)}
        timing = report["x11"]["144"]["clips"]["Turn"]["display_abs_us"]
        timing["p95"] = 35_000
        summary = exact_rgb.schedule(rows, report)
        self.assertEqual(len(summary["scales"]), 15)
        self.assertIn(dict(dpi=144, clip="Turn", planned=600, observed=599,
                           gdi_p95_us=12_345, x11_p95_us=35_000), summary["scales"])
        timing["p95"] += 1
        with self.assertRaisesRegex(ValueError, "outside the limit"):
            exact_rgb.schedule(rows, report)
        timing["p95"] -= 1
        timing["n"] -= 1
        with self.assertRaisesRegex(ValueError, "Timing result"):
            exact_rgb.schedule(rows, report)
        timing["n"] += 1
        self.assertEqual(summary["observed"], 7999)
        self.assertEqual(summary["expired"], [dict(dpi=144, clip="Turn", play=65,
                                                  drawings=[5], resumed_us=300_000, resumed_with=6)])
        resume["render_us"] = 220_000
        with self.assertRaisesRegex(ValueError, "before it expired"):
            exact_rgb.schedule(rows, report)
        resume["render_us"] = 303_197
        report["x11"]["144"]["clips"]["Turn"]["observed"] -= 1
        with self.assertRaisesRegex(ValueError, "missed by a reader"):
            exact_rgb.schedule(rows, report)

    def test_timestamps_are_relative_to_the_correct_display(self):
        rows, result = observations()
        lines = exact_rgb.details(rows, result)
        self.assertEqual([entry["play"] for entry in lines], list(AFFECTED))
        for entry in lines:
            self.assertEqual(entry["copied_gdi_last11_us"], 12)
            self.assertEqual(entry["shared_x11_first12_us"], 22)
            self.assertEqual(entry["copied_x11_rejected_mixed"], 2)
            self.assertEqual(entry["shared_gdi_rejected_one_level"], 2)

    def test_cannot_drop_the_warmup_or_forgive_partial_observations(self):
        rows, result = observations()
        with self.assertRaisesRegex(ValueError, "Missing"):
            exact_rgb.details(rows[1:], result)
        for key in ("controls", "one_level"):
            for path in ("shared", "copied"):
                for who in ("gdi", "x11"):
                    for n in (0, 100):
                        invalid = deepcopy(result)
                        invalid[key][path]["observers"][who]["by_play"][str(n)]["inside"] = 0
                        with self.assertRaisesRegex(ValueError, "complete"):
                            exact_rgb.details(rows, invalid)

    def test_clock_reversal_skipped_frame_or_swapped_fault_must_fail(self):
        rows, result = observations()
        rows[-1]["copy_gdi_first12_us"] = rows[-1]["copy_gdi_last11_us"]
        with self.assertRaisesRegex(ValueError, "reversed"):
            exact_rgb.details(rows, result)
        rows, result = observations()
        result["runs"]["timed-shared"]["plays"]["88"] = "skipped-12"
        with self.assertRaisesRegex(ValueError, "Unobserved"):
            exact_rgb.details(rows, result)
        rows, result = observations()
        result["one_level"]["copied"] = result["controls"]["copied"]
        with self.assertRaisesRegex(ValueError, "type"):
            exact_rgb.details(rows, result)

