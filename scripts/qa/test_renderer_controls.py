"""The paired transport experiment must reject incomplete or unrelated failures."""
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import renderer_controls as controls


class RendererControls(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.paths = list(controls.trials(self.root))
        for folder, lane, repeat in self.paths:
            folder.mkdir()
            config = dict(transport=lane, full_redraw=(lane == "copied" and not repeat),
                          x11_reply=(lane != "shared" or bool(repeat)), rgb_tolerance=0)
            (folder / "transport.json").write_text(json.dumps(config), encoding="utf-8")

    @staticmethod
    def counters(*cores):
        return {"per_cpu_percent": {str(i): {} for i in cores}}

    def test_eight_distinct_recordings_use_the_same_cpus(self):
        self.assertEqual(len({p for p, *_ in self.paths}), 8)
        with patch("linux_context.inspect", return_value=self.counters(1, 0)) as info:
            self.assertEqual(controls.verify_context(self.root), ["0", "1"])
            self.assertEqual(info.call_count, 8)
            info.return_value = self.counters(0)
            with self.assertRaisesRegex(ValueError, "two logical"):
                controls.verify_context(self.root)
            info.side_effect = [self.counters(0, 1), self.counters(0, 2)]
            with self.assertRaisesRegex(ValueError, "CPUs changed"):
                controls.verify_context(self.root)

    def test_no_missing_switch_or_channel_tolerance(self):
        with patch("linux_context.inspect", return_value=self.counters(0, 1)):
            for path, lane, repeat in self.paths:
                target = path / "transport.json"
                original = json.loads(target.read_text())
                for key, value in original.items():
                    for wrong in (None, not value):
                        target.write_text(json.dumps({**original, key: wrong}))
                        with self.subTest(lane=lane, repeat=repeat, key=key), self.assertRaises(ValueError):
                            controls.verify_context(self.root)
                target.write_text(json.dumps(original))

    def test_clean_control_or_failed_repeat_must_stop(self):
        for i, outcome in ((0, True), (1, False), (4, True), (5, False)):
            with (patch("replay.wine"), patch("replay.audit", return_value={"passed": outcome}),
                  patch("linux_context.recording"), self.assertRaises(ValueError)):
                controls.record(*self.paths[i])
            self.assertEqual(json.loads((self.paths[i][0] / "replay.json").read_text())["passed"], outcome)

    def test_unrelated_failure_does_not_become_a_control(self):
        path = self.paths[0][0] / "replay.json"
        fault = dict(passed=False, process_status=[101, 1])
        with (patch("replay.wine", side_effect=ValueError("driver failure")),
              patch("replay.audit", return_value=fault) as check,
              patch("linux_context.recording")):
            with self.assertRaisesRegex(ValueError, "driver failure"):
                controls.record(*self.paths[0])
            check.assert_not_called()
            for wrong in [dict(fault, passed=True), dict(fault, process_status=[0, 1]), dict(fault, extra=1)]:
                path.write_text(json.dumps(wrong))
                with self.assertRaisesRegex(ValueError, "driver failure"):
                    controls.record(*self.paths[0])
            path.write_text(json.dumps(fault))
            controls.record(*self.paths[0])
            with self.assertRaisesRegex(ValueError, "driver failure"):
                controls.record(*self.paths[1])

    def test_reader_verdicts_and_both_damage_types_are_preserved(self):
        for path, lane, repeat in self.paths:
            config = json.loads((path / "transport.json").read_text())
            wrong = int(repeat == 0)
            read = dict(reads=20, unknown=wrong, black=0, mixed=0, other_unmatched=0,
                        max_black_pixels=0)
            if lane == "shared":
                read.update(black=wrong, max_black_pixels=47*wrong)
            else:
                read.update(mixed=wrong)
            groups = dict(rapid=dict(gdi=read, x11=dict(read, reads=21)))
            report = dict(configuration=config, passed=not wrong, scenarios=groups)
            (path / "replay.json").write_text(json.dumps(report))
        rows = list(controls.observations(self.root))
        self.assertEqual(len(rows), 16)
        self.assertEqual(sum(row["screen_verdict"] == "Pass" for row in rows), 12)
        self.assertEqual([(row["path"], row["reader"], row["black"], row["mixed"]) for row in rows
                          if row["unknown"]], [("shared", "gdi", 1, 0), ("shared", "x11", 1, 0),
                                              ("copied", "gdi", 0, 1), ("copied", "x11", 0, 1)])
        self.assertEqual(sum(r["reads"] for r in rows), 8*41)
        groups["rapid"]["gdi"]["unknown"] = 1
        (path / "replay.json").write_text(json.dumps(report))
        with self.assertRaisesRegex(ValueError, "classification totals"):
            list(controls.observations(self.root))

    def test_rejects_unmapped_failure(self):
        broken = dict(gdi=dict(unknown=2), x11=dict(unknown=3))
        result = dict(groups=dict(shared=[broken], copied=[broken]), observations=[{}]*9)
        with (patch("linux_context.inspect", return_value=self.counters(0, 1)),
              patch("pair_points.compare", return_value=result), self.assertRaisesRegex(ValueError, "Unaccounted")):
            controls.audit(self.root)


if __name__ == "__main__":
    unittest.main()
