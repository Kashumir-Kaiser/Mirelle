"""B06 must detect a regression that would pass an aggregate timing gate."""
from copy import deepcopy
import unittest

from incident import AFFECTED
import saved
import x11_motion


def series():
    base = dict(runner="same", pair="same", passed=True, reads=6000, unidentified=0)
    rapid = dict(base, reader="rapid", scales=[192])
    timed = dict(base, reader="timed", scales=[96, 192], plays=dict.fromkeys(map(str, AFFECTED), "observed"))
    return {name + "-" + path: deepcopy(source)
            for name, source in [("rapid", rapid), ("timed", timed)] for path in saved.PATHS}


class Saved(unittest.TestCase):
    def test_an_unseen_submission_fails_even_when_all_37_pairs_and_timing_pass(self):
        for path in saved.PATHS:
            name = "timed-" + path
            for reader in ("gdi", "x11"):
                for play in (0, 7):
                    runs = series()
                    runs[name]["missed_submissions"] = [
                        dict(reader=reader, dpi=192, clip="Turn", play=play, drawings=[8])
                    ]
                    result = saved.verdict(runs, timed=True)
                    self.assertFalse(result["passed"])
                    self.assertEqual(result["failed"][name],
                                     [f"{reader} 192 DPI Turn play {play} missed submitted drawings [8]"])

    def test_unknown_skipped_and_missed_play_also_fail_the_underlying_screen_verdict(self):
        for missed in AFFECTED:
            for reason in ("unknown", "missed-x11", "missed-gdi", "skipped-11", "skipped-12"):
                recorded = dict(configuration={}, passed=True)
                current = deepcopy(recorded)
                x11_motion.apply_saved_rule(current, [reason if n == missed else "observed" for n in AFFECTED])
                self.assertFalse(current["passed"])
                self.assertTrue(current["aggregate_passed"])
                self.assertTrue(x11_motion.matches_record(current, recorded))
                self.assertFalse(current["passed"])
                self.assertEqual(current["saved_pairs"][str(missed)], reason)
                current["configuration"]["saved_rule"] = "all-37"
                self.assertFalse(x11_motion.matches_record(current, dict(recorded, configuration=current["configuration"])))
                self.assertTrue(x11_motion.matches_record(current, deepcopy(current)))
                self.assertFalse(x11_motion.matches_record(current, dict(current, passed=True)))
        for aggregate in (True, False):
            current = dict(configuration={}, passed=aggregate)
            x11_motion.apply_saved_rule(current, ["observed"] * 37)
            self.assertEqual(current["passed"], aggregate)
        with self.assertRaises(ValueError):
            x11_motion.apply_saved_rule(dict(passed=True), ["observed"] * 36)

    def test_rapid_and_timed_verify_both_paths(self):
        runs = series()
        self.assertTrue(saved.verdict(runs, timed=True)["passed"])
        rapid = {k: v for k, v in runs.items() if k.startswith("rapid-")}
        self.assertTrue(saved.verdict(rapid, timed=False)["passed"])
        for incomplete, timed in [(rapid, True), (runs, False), ({"rapid-shared": runs["rapid-shared"]}, False)]:
            with self.assertRaises(ValueError):
                saved.verdict(incomplete, timed=timed)

    def test_each_affected_play_is_mandatory_even_if_the_rest_passed(self):
        self.assertEqual((len(AFFECTED), len(set(AFFECTED)), min(AFFECTED), max(AFFECTED)), (37, 37, 0, 100))
        for path in saved.PATHS:
            name = "timed-" + path
            for play in AFFECTED:
                for reason in ("unknown", "skipped-11", "skipped-12", "missed-gdi", "missed-x11"):
                    runs = series()
                    runs[name]["plays"][str(play)] = reason
                    result = saved.verdict(runs, timed=True)
                    self.assertFalse(result["passed"])
                    self.assertEqual(result["failed"], {name: [f"Saved play {play} {reason}"]})
            # An equally long selection of different plays must fail too.
            runs = series()
            rows = runs[name]["plays"]
            rows["1"] = rows.pop("0")
            with self.assertRaises(ValueError):
                saved.verdict(runs, timed=True)

    def test_one_bad_read_or_a_failed_measurement_rejects_the_run(self):
        for name in series():
            for key, value in (("unidentified", 1), ("passed", False)):
                runs = series()
                runs[name][key] = value
                result = saved.verdict(runs, timed=True)
                self.assertFalse(result["passed"])
                self.assertEqual(list(result["failed"]), [name])

    def test_changed_build_art_observer_or_scales_fail(self):
        for name in series():
            for key in ("pair", "runner", "reader", "scales"):
                runs = series()
                runs[name][key] = "different"
                with self.assertRaises(ValueError):
                    saved.verdict(runs, timed=True)

    def test_overlay_must_not_change_renderer_or_reader_settings(self):
        clean = dict(plays=100, scales=[96, 120, 144, 168, 192], saved_rule="all-37", x11_reply=True,
                     full_redraw=False, lead_protocol="sequential-v1", minimum_gap_us=35000, final_slot_us=100000)
        for plays in (4, 100):
            control = dict(clean, scales=[96, 192], plays=plays, overlay_sha256="test", overlay_triggers=1)
            del control["saved_rule"]
            saved.match_settings(clean, control, "test", plays)
            for key, value in dict(plays=50, scales=[192], overlay_sha256="another", x11_reply=False,
                                   full_redraw=True, lead_protocol="earlier", minimum_gap_us=0,
                                   final_slot_us=0, extra_delay=1).items():
                with self.subTest(key=key, plays=plays), self.assertRaisesRegex(ValueError, "settings"):
                    saved.match_settings(clean, dict(control, **{key: value}), "test", plays)
            for key in control:
                changed = control.copy()
                del changed[key]
                with self.subTest(missing=key, plays=plays), self.assertRaisesRegex(ValueError, "settings"):
                    saved.match_settings(clean, changed, "test", plays)

    def test_one_level_control_needs_an_exact_clean_run_and_distinct_mode(self):
        clean = dict(plays=100, scales=[96, 192], rgb_tolerance=0)
        injected = dict(clean, overlay_sha256="blue", overlay_triggers=1, overlay_kind="one-level")
        saved.match_settings(clean, injected, "blue", 100, one_level=True)
        with self.assertRaisesRegex(ValueError, "settings"):
            saved.match_settings(clean, injected, "blue", 100)
        with self.assertRaisesRegex(ValueError, "settings"):
            saved.match_settings(clean, dict(injected, overlay_kind="mixed"), "blue", 100, one_level=True)
        with self.assertRaisesRegex(ValueError, "exact"):
            saved.match_settings(dict(clean, rgb_tolerance=3), injected, "blue", 100, one_level=True)

    def test_negative_controls_must_be_comparable_and_must_fail(self):
        clean = series()
        for plays, affected in ((4, [0, 3, 4]), (100, list(AFFECTED))):
            controls = {path: dict(runner="same", reader="timed", overlay="same", screen_passed=False,
                                   transport=path, plays=plays, covered=affected) for path in saved.PATHS}
            saved.compare_controls(clean, controls, plays)
            for key, value in dict(runner="changed", reader="different", overlay="changed", screen_passed=True,
                                   transport="copied", plays=2, covered=affected[:-1]).items():
                altered = deepcopy(controls)
                altered["shared"][key] = value
                with self.subTest(key=key, plays=plays), self.assertRaises(ValueError):
                    saved.compare_controls(clean, altered, plays)
            with self.assertRaises(ValueError):
                saved.compare_controls(clean, {"shared": controls["shared"]}, plays)


if __name__ == "__main__":
    unittest.main()

