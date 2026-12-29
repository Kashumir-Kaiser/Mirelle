"""Checks for incorrect blends of evidence in the offline review."""
from copy import deepcopy
import io
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import charts
import review


def timing(n, p95=14, maximum=19):
    return dict(n=n, median=12, p95=p95, max=maximum)


def build():
    return dict(system="Linux", worker_sha256="a", corpus_sha256="b", harness_sha256="c")


class Charts(unittest.TestCase):
    def test_embedded_drawings_must_match_the_real_premultiplied_surface_in_order(self):
        from PIL import Image
        def drawing(pixel):
            data = io.BytesIO()
            Image.new("RGBA", (384, 384), pixel).save(data, format="PNG")
            return review.data(data.getvalue())

        poses = [dict(name="saved", images=[drawing((255, 0, 2, 128)), drawing((1, 2, 3, 255))])]
        size = 384 * 384
        first = bytes([1, 0, 128, 128]) * size
        second = bytes([3, 2, 1, 255]) * size
        with TemporaryDirectory() as tmp:
            reference = Path(tmp) / "reference.bgra"
            reference.write_bytes(first + second)
            review.match_drawings(poses, reference)
            for broken in (first + second[:-1], first + second + b"X", second + first,
                           first + bytes([2]) + second[1:]):
                reference.write_bytes(broken)
                with self.assertRaises(ValueError):
                    review.match_drawings(poses, reference)

    def test_fault_counts_require_the_exact_retest_of_each_reader_on_each_display(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            traces = []
            for path in ("shared", "copied"):
                trial = root / ("timed-" + path)
                (trial / "192").mkdir(parents=True)
                for file in ("samples.csv", "192/x11.csv"):
                    (trial / file).write_bytes((path + file).encode())
                traces.append(dict(transport=path, retest_sha256=review.digest(trial / "samples.csv"),
                                   x11_sha256=review.digest(trial / "192/x11.csv")))
            detail = dict(traces[0], copied=traces[1])
            review.match_retests(root, detail)
            for index in (0, 1):
                for key in ("transport", "retest_sha256", "x11_sha256"):
                    changed = deepcopy(detail)
                    (changed if index == 0 else changed["copied"])[key] = traces[1-index][key]
                    with self.subTest(index=index, key=key), self.assertRaisesRegex(ValueError, "clean observations"):
                        review.match_retests(root, changed)

    def test_workloads_require_matching_hashes_and_sessions(self):
        cases = dict(merge={"job_ms": timing(30)}, split={"job_ms": timing(30)},
                     extract={"job_ms": timing(30)}, png2={"job_ms": timing(30)},
                     jpg12={"comparison_ms": timing(30), "crop_ms": timing(30, 279, 311)})
        sessions = [dict(cases=deepcopy(cases)) for _ in range(3)]
        data = {k: dict(build=build(), sessions=deepcopy(sessions)) for k in ("run-small", "run-images")}
        self.assertEqual(charts.files(data, "run")["rows"][-1], ["JPEG crop, 12 MP", 250, [279] * 3])
        for key in build():
            altered = deepcopy(data)
            altered["run-images"]["build"][key] = "unrelated"
            with self.assertRaises(ValueError):
                charts.files(altered, "run")
        data["run-images"]["sessions"][0]["cases"]["jpg12"]["crop_ms"]["n"] -= 1
        with self.assertRaises(ValueError):
            charts.files(data, "run")

    def test_worst_stall_includes_intermediate_sizes(self):
        test = {"ui": {"input_ms": {k: timing(100) for k in ("move", "valid", "invalid")}},
                "paste": {"total_ms": timing(100), "undo_ms": timing(100)},
                "keyboard": {k: {action: {"total_ms": timing(100)} for action in ("comma", "backspace")}
                             for k in ("1", "10", "100", "500", "1000")}}
        late = deepcopy(test)
        late["keyboard"]["500"]["backspace"]["total_ms"]["max"] = 121
        late["paste"]["total_ms"]["max"] = 100
        late["keyboard"]["10"]["comma"]["total_ms"] = timing(100, 51, 110)
        chart = charts.controls([test, late], None)
        self.assertEqual(chart["rows"][-1][1:], [100, [19, 121]])
        self.assertEqual(len(chart["rows"]), 16)
        self.assertIn(["Comma · 10 spans", 50, [14, 51]], chart["rows"])
        self.assertEqual(chart["overruns"], [[2, "Comma · 10 spans", 110], [2, "Backspace · 500 spans", 121]])
        late["paste"]["total_ms"]["max"] = float("inf")
        with self.assertRaisesRegex(ValueError, "maximum"):
            charts.controls([late], None)
        with self.assertRaisesRegex(ValueError, "Short"):
            charts.controls([test, {"ui": test["ui"]}], None)
        del late["keyboard"]["500"]
        with self.assertRaises(ValueError):
            charts.controls([test, late], None)

    def test_edit_summary_cannot_hide_a_stall_or_a_bad_exit(self):
        from pathlib import Path
        import json
        from tempfile import TemporaryDirectory
        from unittest.mock import patch
        import summarize
        with TemporaryDirectory() as tmp:
            folder = Path(tmp)
            path = folder / "summary.json"
            recorded = dict(ui=timing(100), keyboard=timing(100), paste=timing(100))
            path.write_text(json.dumps(recorded))
            self.assertEqual(charts.edit_record(path), recorded)
            (folder / "ui").mkdir()
            with patch.object(summarize, "table", return_value=[]), (
                    patch.object(summarize, "ui", return_value=recorded["ui"])), (
                    patch.object(summarize, "keyboard", return_value=recorded["keyboard"])), (
                    patch.object(summarize, "paste", return_value=timing(100, 14, 121))):
                with self.assertRaisesRegex(ValueError, "paste events"):
                    charts.edit_record(path)
                (folder / "runner.log").write_text("test result: ok\nUnhandled page fault\n")
                with self.assertRaisesRegex(ValueError, "Wine fault"):
                    charts.edit_record(path)

    def test_windows_comparison_and_zip_are_tied(self):
        session = {k: dict(window_ms=timing(50), picker_ms=timing(50))
                   for k in ("release", "still", "release-plain", "release-small")}
        profiles = dict(lane="Wine", builds={"release": {"zip_sha256": "digest"}}, sessions=[session] * 3)
        self.assertEqual(len(charts.startups(profiles, "digest")["rows"]), 5)
        with self.assertRaises(ValueError):
            charts.startups(profiles, "other")
        with self.assertRaises(ValueError):
            charts.startups(dict(profiles, lane="Windows"), "digest")

    def test_clip_counts_and_microseconds(self):
        data = {dpi: {"clips": {name: dict(plays=100, observed=count, submitted=count, required=count,
                                          display_abs_us=timing(count, 14900, 51000), unrecognized_samples=0)
                                for name, count in (("Look", 200), ("Turn", 600), ("Saved", 800))}}
                for dpi in ("96", "192")}
        chart = charts.display(data)
        self.assertEqual(chart["rows"][0][2], [14.9])
        self.assertIn("3,200 of 3,200", chart["note"])
        for row in data.values():
            row["pacing"] = dict(intervals=1316, minimum_us=35067, below_35000_us=0)
        self.assertIn("35.067 ms", charts.display(data)["note"])
        sweep = dict(data)
        for dpi in ("168", "120", "144"):
            sweep[dpi] = data["96"]
        expanded = charts.display(sweep)
        self.assertIn("8,000 of 8,000", expanded["note"])
        self.assertEqual(len(expanded["rows"]), 15)
        self.assertEqual([v[0] for v in expanded["rows"][::3]],
                         [f"Look up · {percent}%" for percent in (100, 125, 150, 175, 200)])
        del sweep["144"]
        with self.assertRaisesRegex(ValueError, "Incomplete animation scale"):
            charts.display(sweep)
        data["96"]["pacing"]["minimum_us"] = 788
        with self.assertRaisesRegex(ValueError, "Invalid submission"):
            charts.display(data)
        data["96"]["pacing"]["below_35000_us"] = 1
        self.assertIn("Failed pacing", charts.display(data)["note"])
        for row in data.values():
            del row["pacing"]
        data["192"]["clips"]["Saved"]["unrecognized_samples"] = 36
        self.assertIn("Failed with 36", charts.display(data)["note"])
        data["192"]["unknown_including_warmup"] = 37
        self.assertIn("Failed with 37", charts.display(data)["note"])
        data["192"]["unknown_including_warmup"] = 35
        with self.assertRaisesRegex(ValueError, "Missing unknown"):
            charts.display(data)
        data["192"]["unknown_including_warmup"] = 37
        data["192"]["clips"]["Saved"]["observed"] = 799
        with self.assertRaises(ValueError):
            charts.display(data)

    def test_paired_playback_keeps_both_transports_and_readers(self):
        first = {dpi: dict(screen_reads=8000, unknown_including_warmup=0, reference_sha256="art",
                           clips={name: dict(plays=100, observed=n, submitted=n, required=n,
                                              display_abs_us=timing(n, 9000, 60000),
                                              within_display_limits=True, unrecognized_samples=0)
                                  for name, n in (("Look", 200), ("Turn", 600), ("Saved", 800))})
                 for dpi in ("96", "192")}
        shared = dict(configuration=dict(transport="shared", scales=[96, 192], plays=100,
                                         full_redraw=False, x11_reply=True, reader_sha256="reader"),
                      full_run=True, passed=True, runner_sha256="app", gdi=first, x11=deepcopy(first))
        copied = deepcopy(shared)
        copied["configuration"]["transport"] = "copied"
        copied["x11"]["192"]["clips"]["Saved"]["display_abs_us"]["p95"] = 38001
        with self.assertRaisesRegex(ValueError, "contradicts"):
            charts.paired_playback(shared, copied)
        copied["passed"] = False
        left, right = charts.paired_playback(shared, copied)
        self.assertEqual([left["key"], right["key"]], ["display-gdi", "display-x11"])
        self.assertEqual(left["labels"], ["Shared", "Copied"])
        self.assertEqual(left["rows"][-1][2], [9.0, 9.0])
        self.assertEqual(right["rows"][-1][2], [9.0, 38.001])
        self.assertIn("Copied display failed", left["note"])
        short = deepcopy(copied)
        short["x11"]["192"]["screen_reads"] = 42
        with self.assertRaisesRegex(ValueError, "Impossible"):
            charts.paired_playback(shared, short)
        for key in ("runner_sha256", "full_run"):
            with self.assertRaises(ValueError):
                charts.paired_playback(shared, dict(copied, **{key: False}))
        copied["x11"]["96"]["reference_sha256"] = "wrong"
        with self.assertRaisesRegex(ValueError, "drawings"):
            charts.paired_playback(shared, copied)

    def test_history_keeps_failed_sessions_and_each_reader_separate(self):
        data = {str(dpi): dict(unknown_including_warmup=0, reference_sha256="same",
                clips={name: dict(plays=100, observed=n, submitted=n, required=n,
                                  display_abs_us=timing(n, 15000, 51000), unrecognized_samples=0)
                       for name, n in (("Look", 200), ("Turn", 600), ("Saved", 800))})
                for dpi in charts.ALL_SCALES}
        config = dict(scales=charts.ALL_SCALES, plays=100, transport="shared", x11_reply=True, full_redraw=False)
        after = dict(configuration=config, full_run=True, passed=True, gdi=data, x11=deepcopy(data))
        before = deepcopy(after)
        before["passed"] = False
        before["gdi"]["168"]["clips"]["Saved"]["display_abs_us"]["p95"] = 35044
        before["x11"]["192"]["clips"]["Turn"]["display_abs_us"]["p95"] = 39249
        trials = [("First", before), ("Revised", after)]
        chart = charts.display_history(trials)
        self.assertEqual(chart["labels"], ["First, shared", "Revised, shared"])
        self.assertIn("Session 1 missed", chart["note"])
        self.assertEqual(chart["rows"][6], ["175% · GDI", 35, [35.044, 15]])
        self.assertEqual(chart["rows"][-2], ["200% · GDI", 35, [15, 15]])
        self.assertEqual(chart["rows"][-1], ["200% · X11", 35, [39.249, 15]])
        all_seen = ["observed"] * 37
        missed = ["skipped-11"] + all_seen[1:]
        note = charts.display_history(trials, [all_seen, missed])["note"]
        self.assertIn("Session 1 missed", note)
        self.assertIn("Session 2 failed the separate check of all 37 Saved transitions", note)
        self.assertIn("Sessions 1, 2 failed", charts.display_history(trials, [missed, missed])["note"])
        self.assertIn("in every session", charts.display_history(trials, [all_seen, all_seen])["note"])
        # Use the tested executable, never the label, the order or whether a test passed.
        before["runner_sha256"] = "a" * 64
        after["runner_sha256"] = "f" * 64
        for order in (trials, trials[::-1]):
            chart = charts.display_history(order, [missed, all_seen], retest=before["runner_sha256"])
            self.assertEqual(chart["runners"], [trial["runner_sha256"] for name, trial in order])
            self.assertIn("First, shared · retest build", chart["labels"])
            self.assertIn("Revised, shared · other build", chart["labels"])
        for invalid_hash in ("", "f" * 63, "g" * 64, False, None):
            with self.assertRaisesRegex(ValueError, "executable hash"):
                charts.display_history([("A", before), ("B", dict(after, runner_sha256=invalid_hash))],
                                       [missed, all_seen], retest=before["runner_sha256"])
        for incomplete in ([all_seen], [all_seen, all_seen[1:]], []):
            with self.assertRaisesRegex(ValueError, "Missing Saved"):
                charts.display_history(trials, incomplete)
        for invalid in (trials[:1], [trials[0], trials[0]],
                        [("First", dict(before, passed=True)), trials[1]],
                        [trials[0], ("Revised", dict(after, full_run=False))]):
            with self.assertRaises(ValueError):
                charts.display_history(invalid)
        before["x11"]["144"]["reference_sha256"] = "changed"
        with self.assertRaises(ValueError):
            charts.display_history(trials)

    def test_history_separates_expired_drawings_from_reader_misses(self):
        data = {str(dpi): dict(unknown_including_warmup=0, reference_sha256="same",
                clips={name: dict(plays=100, observed=n, submitted=n, required=n,
                                  display_abs_us=timing(n, 15000, 51000), unrecognized_samples=0)
                       for name, n in (("Look", 200), ("Turn", 600), ("Saved", 800))})
                for dpi in charts.ALL_SCALES}
        config = dict(scales=charts.ALL_SCALES, plays=100, transport="copied", x11_reply=True, full_redraw=False)
        first = dict(configuration=config, full_run=True, passed=True, gdi=data, x11=deepcopy(data))
        second = deepcopy(first)
        cases = [("First", first), ("Repeat", second)]
        gdi, x11 = (second[k]["120"]["clips"]["Saved"] for k in ("gdi", "x11"))
        gdi.update(submitted=799, observed=799, display_abs_us=timing(799, 6000, 61000))
        with self.assertRaisesRegex(ValueError, "Readers disagree"):
            charts.display_history(cases)
        x11.update(submitted=799, observed=798, display_abs_us=timing(798, 7000, 59000))
        changes = charts.display_history(cases)["changes"]
        self.assertEqual(changes[2][0][-1], ["Saved", 800, 800, 800])
        self.assertEqual(changes[2][1][-1], ["Saved", 800, 799, 799])
        self.assertEqual(changes[3][1][-1], ["Saved", 800, 799, 798])
        x11.update(observed=791, display_abs_us=timing(791, 8000, 59000))
        with self.assertRaisesRegex(ValueError, "visibility target"):
            charts.display_history(cases)

    def test_rejects_bad_values(self):
        for value in (0, -1, float("nan"), float("inf"), 20):
            with self.assertRaises(ValueError):
                charts.series("bad", 30, [timing(30, value)], 30)


if __name__ == "__main__":
    unittest.main()
