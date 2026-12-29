"""Preserve B06's original failure record separately from later readings."""
import csv
from copy import deepcopy
from io import StringIO
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import incident


def samples():
    return [dict(begin_us=str(i), end_us=str(i + 2), dpi="192", drawing=str(tag))
            for i, tag in ((110, 11), (116, -1), (121, 12))]


def transition(ids):
    rows = [(t, t+1, tag) for t, tag in enumerate(ids, start=100)]
    return [end for _, end, _ in rows], rows


class Incident(unittest.TestCase):
    def test_native_reader_requires_each_affected_transition_including_warmup(self):
        with TemporaryDirectory() as tmp:
            folder = Path(tmp)
            submitted = ["dpi,clip,play,request_us,stop_us,drawing"]
            captures = ["dpi,begin_us,end_us,drawing"]
            for i, play in enumerate(incident.AFFECTED):
                start = i * 100
                submitted.append(f"192,Saved,{play},{start},{start+90},11")
                if play != 23:
                    submitted.append(f"192,Saved,{play},{start},{start+90},12")
                captures.append(f"192,{start+10},{start+11},11")
                if play not in (0, 23):
                    captures.append(f"192,{start+20},{start+21},12")
            (folder / "submissions.csv").write_text("\n".join(submitted), encoding="ascii")
            (folder / "samples.csv").write_text("\n".join(captures), encoding="ascii")
            states = incident.recorded_gdi_pairs(folder)
            self.assertEqual(states.count("observed"), 35)
            with self.assertRaisesRegex(ValueError, "play 0 missed-gdi, play 23 skipped-12"):
                incident.enforce_pairs(states)

    def test_additional_coverage_distinguishes_a_skip_from_a_broken_drawing(self):
        ok = [10, 11, 12, 13]
        readings = [10, 11, 11, 12, 12, 13]
        jumps = [10, 11, 13]
        normal = {"gdi": readings, "x11": readings}
        self.assertEqual(incident.pair_state(ok, normal), "observed")
        self.assertEqual(incident.pair_state(jumps, dict.fromkeys(normal, jumps)), "skipped-12")
        self.assertEqual(incident.pair_state(ok, dict(normal, x11=jumps)), "missed-x11")
        self.assertEqual(incident.pair_state(ok, dict.fromkeys(normal, jumps)), "missed-gdi-x11")
        for sequence in ([12, 11, 12], [11, 12, 11, 12], [11, 0, 12]):
            self.assertEqual(incident.pair_state(ok, dict(normal, gdi=sequence)), "missed-gdi")
        for invalid in ([12, 11], [11, 11, 12]):
            with self.assertRaises(ValueError):
                incident.pair_state(invalid, normal)
        for submitted in (ok, jumps):
            broken = dict(normal, gdi=[11, -1, 12])
            self.assertEqual(incident.pair_state(submitted, broken), "unknown")
        with self.assertRaises(ValueError):
            incident.pair_state(ok, {"gdi": ok})

    def test_two_retests_require_the_same_original_and_distinct_records(self):
        row = dict(csv_row=12, play=4, request_us=50, end_us=161,
                   retest_request_us=100, retest_frame12_submit_us=112,
                   gdi_last11_us=111, gdi_first12_us=113, x11_last11_us=110, x11_first12_us=114)
        shared = dict(transport="shared", initial_sha256="a", retest_sha256="b", x11_sha256="c", reads=[row])
        copied = dict(shared, transport="copied", retest_sha256="d", x11_sha256="e",
                      reads=[dict(row, gdi_first12_us=115)])
        joined = incident.join_retests(shared, copied)
        combined, = joined["reads"]
        self.assertEqual(combined["gdi_first12_us"], 113)
        self.assertEqual(combined["copy_gdi_first12_us"], 115)
        self.assertNotIn("copy_gdi_first12_us", row)
        for mismatch in (dict(transport="shared"), dict(initial_sha256="x"), dict(retest_sha256="b"),
                         dict(x11_sha256="c"), dict(reads=[]), dict(reads=[dict(row, play=0)]),
                         dict(reads=[dict(row, end_us=160)])):
            with self.assertRaises(ValueError):
                incident.join_retests(shared, dict(copied, **mismatch))

    def test_same_executable_control_and_actual_clean_repeats_required(self):
        point = dict(reads=400, unknown=0, black=0, expected_drawings_seen=True)
        run = dict(passed=True, pair_sha256="a", runner_sha256="b",
                   configuration=dict(transport="shared", full_redraw=False, x11_reply=True, reader_sha256="c"),
                   scenarios={k: dict(gdi=point.copy(), x11=point.copy()) for k in incident.replay.SCENARIOS})
        control = deepcopy(run)
        control["configuration"]["x11_reply"] = False
        control["passed"] = False
        for key in ("gdi", "x11"):
            control["scenarios"]["burst"][key].update(unknown=4, black=3)
        repeats = [deepcopy(run) for _ in range(3)]
        rows = incident.compare_transfers(control, repeats)
        self.assertEqual([r["gdi"]["unknown"] for r in rows], [4, 0, 0, 0])
        for mutation in (dict(runner_sha256="other"), dict(pair_sha256="other"), dict(passed=False),
                         dict(configuration=dict(run["configuration"], transport="copied"))):
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                incident.compare_transfers(control, [dict(run, **mutation), *repeats[1:]])
        with self.assertRaises(ValueError):
            incident.compare_transfers(control, repeats[:2])
        for name in ("unknown", "expected_drawings_seen"):
            bad = deepcopy(repeats)
            bad[1]["scenarios"]["rapid"]["x11"][name] = int(name == "unknown")
            with self.assertRaises(ValueError):
                incident.compare_transfers(control, bad)
        control["scenarios"]["burst"]["gdi"]["black"] = 0
        with self.assertRaises(ValueError):
            incident.compare_transfers(control, repeats)

    def test_copied_display_reproduces_mixing_on_the_same_build(self):
        point = dict(reads=100, unknown=0, mixed=0, expected_drawings_seen=True)
        run = dict(passed=True, pair_sha256="a", runner_sha256="b",
                   configuration=dict(transport="copied", full_redraw=False, x11_reply=True, reader_sha256="c"),
                   scenarios={k: dict(gdi=point.copy(), x11=point.copy()) for k in incident.replay.SCENARIOS})
        control = deepcopy(run)
        control["configuration"]["full_redraw"] = True
        control["passed"] = False
        control["scenarios"]["rapid"]["x11"].update(unknown=2, mixed=1)
        repeats = [deepcopy(run) for _ in range(3)]
        rows = incident.compare_redraws(control, repeats)
        self.assertEqual([r["x11"]["mixed"] for r in rows], [1, 0, 0, 0])
        self.assertEqual([r["full_redraw"] for r in rows], [True, False, False, False])
        for mutation in (dict(runner_sha256="x"), dict(pair_sha256="x"), dict(passed=False),
                         dict(configuration=dict(run["configuration"], reader_sha256="x")),
                         dict(configuration=dict(run["configuration"], x11_reply=False))):
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                incident.compare_redraws(control, [*repeats[:2], dict(run, **mutation)])
        for key in ("expected_drawings_seen", "unknown"):
            bad = deepcopy(repeats)
            bad[0]["scenarios"]["hold"]["gdi"][key] = int(key == "unknown")
            with self.assertRaises(ValueError):
                incident.compare_redraws(control, bad)
        with self.assertRaises(ValueError):
            incident.compare_redraws(control, repeats[:2])
        control["scenarios"]["rapid"]["x11"]["mixed"] = 0
        with self.assertRaises(ValueError):
            incident.compare_redraws(control, repeats)

    def test_original_has_a_header_and_does_not_relabel_the_unknown(self):
        for when in (115, 117, 120):
            reads = list(incident.original_rows(samples(), {8: (100, when, 130)}))
            self.assertEqual(reads, [dict(csv_row=3, play=8, request_us=100, previous_id=11,
                                          previous_end_us=112, begin_us=116, end_us=118, drawing=-1,
                                          next_id=12, next_end_us=123, frame12_submit_us=when,
                                          completion_in_play_us=18)])
            raw = incident.export(dict(reads=reads))
            rows = list(csv.DictReader(StringIO(raw.decode("utf-8-sig"))))
            self.assertEqual(rows, [{k: str(v) for k, v in reads[0].items()}])

    def test_malformed_record_cannot_be_matched(self):
        spans = {3: (100, 115, 130)}
        for i, change in ((0, dict(drawing="10")), (1, dict(dpi="96")), (1, dict(end_us="116")),
                          (1, dict(begin_us="111")), (2, dict(begin_us="117")), (2, dict(end_us="131"))):
            damaged = samples()
            damaged[i].update(change)
            with self.subTest(change=change), self.assertRaises(ValueError):
                list(incident.original_rows(damaged, spans))
        for partial in (samples()[1:], samples()[:-1]):
            with self.assertRaises(ValueError):
                list(incident.original_rows(partial, spans))
        for bad in ({}, {**spans, 4: (101, 113, 135)}):
            with self.assertRaises(ValueError):
                list(incident.original_rows(samples(), bad))

    def test_retest_requires_an_adjacent_ordered_pair_in_the_same_play(self):
        good = transition([-1, 11, 11, 12, 12, -1])
        self.assertEqual(incident.saved_pair(good, 102, 106), (103, 104))
        for ids in ([11, 11], [12, 11], [11, 0, 12], [11, -1, 12], [11, 12, -1], [11, 12, 11, 12]):
            with self.subTest(ids=ids), self.assertRaises(ValueError):
                incident.saved_pair(transition(ids), 100, 110)
        for start, stop in ((101, 106), (102, 104), (104, 106)):
            with self.assertRaises(ValueError):
                incident.saved_pair(good, start, stop)

    def test_only_saved_at_double_scale_has_a_window(self):
        with TemporaryDirectory() as name:
            directory = Path(name)
            path = directory / "submissions.csv"
            text = ("dpi,clip,play,drawing,request_us,submit_us,stop_us\n"
                    "96,Saved,1,12,80,81,82\n192,Turn,1,12,82,83,84\n"
                    "192,Saved,-1,12,88,89,90\n192,Saved,0,11,100,104,130\n"
                    "192,Saved,0,12,100,115,130\n")
            path.write_text(text, encoding="ascii")
            self.assertEqual(incident.windows(directory), {0: (100, 115, 130)})
            for tail in ("0,12,100,115,130", "1,12,140,160,160"):
                path.write_text(text + "192,Saved," + tail + "\n", encoding="ascii")
                with self.assertRaises(ValueError):
                    incident.windows(directory)


if __name__ == "__main__":
    unittest.main()
