"""B06. The two observers must account for every failed timed observation."""
from ctypes.util import find_library
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest

import numpy as np

import timed_points as maps
from timed_control import account, expected, require_detection, triggers


class TimedPoints(unittest.TestCase):
    @unittest.skipUnless(sys.platform.startswith("linux") and shutil.which("cc") and find_library("X11"),
                         "C11 and the Linux X11 reader library required")
    def test_c_reader_matches_the_five_point_gdi_fixture(self):
        tests = Path(__file__).resolve().parent
        source = tests / "test_timed_points.c"
        if not source.exists():
            source = tests.parent / "readers" / source.name
        exe = self.dir / "fixture"
        subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-O2",
                        source, "-o", exe, "-l:libX11.so.6"], check=True)
        text = subprocess.check_output([exe])
        self.assertEqual(text, b"8,42,2:1000;1:1800;1:80000;1:0;\n")

    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.dir = Path(temp.name) / "1"
        self.dir.mkdir()
        # Four opaque points. Drawings 11 and 12 agree at the third one.
        self.art = np.full((19, 4, 4), 255, dtype=np.uint8)
        self.art[:, :, :3] = np.arange(10, 200, 10)[:, None, None]
        self.art[17] = self.art[0]
        self.art[12, 2] = self.art[11, 2]
        (self.dir / "reference.bgra").write_bytes(self.art.tobytes())
        self.a = b"5,8,1:800;1:1000;1:1800;1:80000;\n"
        self.b = b"9,12,1:0;1:1000;1:1800;1:800;\n"

    def run_check(self, reader, body, expected):
        (self.dir / f"{reader}-masks.csv").write_bytes(maps.HEADER + body)
        return maps.audit(self.dir, reader, 4, expected)

    def test_single_bit_overlay_must_be_visible_only_at_one_opaque_point(self):
        art = np.full((19, 384, 384, 4), 42, np.uint8)
        art[:, :142, :, 3] = 255
        art[:, 142, :146, 3] = 255
        art[:, 282, 196, 3] = 255
        data = art.tobytes()
        mask, = expected(data, "shared", tolerance=0, one_level=True)
        self.assertEqual(mask[:-1], (maps.ART,) * 54_674)
        self.assertEqual(mask[-1], 0)
        with self.assertRaisesRegex(ValueError, "stationary"):
            expected(data, "copied", tolerance=3, one_level=True)
        art[9, 282, 196, 2] ^= 1
        with self.assertRaisesRegex(ValueError, "stationary"):
            expected(art.tobytes(), "copied", tolerance=0, one_level=True)

    def test_one_level_difference_has_no_common_exact_mask(self):
        self.art[12, 2, 2] += 1
        (self.dir / "reference.bgra").write_bytes(self.art.tobytes())
        for reader, counts in [("gdi", (11, -1, 2, 2, 0, 0)), ("x11", (1, 1))]:
            stamp = self.dir.parent / "rgb-tolerance.txt"
            self.assertEqual(self.run_check(reader, self.a, [(5, 8, counts)])["maps"], 1)
            stamp.write_bytes(b"0\n")
            with self.assertRaisesRegex(ValueError, "incompatible"):
                self.run_check(reader, self.a, [(5, 8, counts)])
            stamp.unlink()

    def test_separate_consecutive_unknowns_use_real_neighbors(self):
        context = [(5, 8, (11, -1, 2, 2, 0, 0)), (9, 12, (-1, 12, 2, 0, 2, 0))]
        gdi = self.run_check("gdi", self.a + self.b, context)
        x11 = self.run_check("x11", self.a + self.b, [(5, 8, (1, 1)), (9, 12, (0, 1))])
        self.assertEqual(gdi, x11)
        self.assertEqual((gdi["maps"], gdi["black_points"], gdi["other_unmatched_points"]), (2, 1, 1))
        self.assertEqual(self.run_check("x11", b"", [])["maps"], 0)

    def test_triggers_confirm_the_read_on_each_selected_play(self):
        log = self.dir / "triggers.csv"
        header = "play,drawing,time_us\n"
        def check(body, eleven=101):
            log.write_text(header + body)
            triggers(self.dir, 1, [dict(play=0, ten_us=1, eleven_us=eleven)])
        check("0,10,1\n0,11,101\n1,10,500001\n")
        for body in ("0,10,1\n1,10,500001\n", "0,10,1\n0,11,103\n1,10,500001\n",
                     "0,10,1\n0,11,101\n", "0,10,1\n0,11,101\n0,11,103\n1,10,500001\n",
                     "0,10,1\n0,11,101\n1,10,100\n", "1,10,1\n0,11,101\n0,10,500001\n"):
            with self.subTest(body=body), self.assertRaises(ValueError):
                check(body)
        with self.assertRaisesRegex(ValueError, "late trigger"):
            check("0,10,1\n0,11,230001\n1,10,500001\n", 230001)

    def test_one_rejection_is_insufficient_if_a_second_broken_image_was_accepted(self):
        window = {0: (1, 2, 9, 10)}
        counts = {"0": {"found": 1, "inside": 1}}
        failed = dict(begin_us="2", end_us="4", drawing="-1")
        clean = dict(begin_us="5", end_us="9", drawing="12")
        require_detection([dict(clean, dpi="96"), failed, dict(clean, end_us="10")], window, counts)
        with self.assertRaisesRegex(ValueError, "Accepted a planted fault"):
            require_detection([failed, clean], window, counts)
        with self.assertRaisesRegex(ValueError, "Not all complete readings"):
            require_detection([failed, dict(clean, drawing="-1")], window, counts)

    def test_each_exposure_needs_its_own_complete_match(self):
        periods = {0: (1, 5, 10, 11), 3: (12, 13, 20, 22)}
        expected = {(1 << 11, 1 << 12)}
        ok = b"1:800;1:1000;"
        a, b, edge = (5, 8, ok), (13, 19, ok), (0, 3, ok)
        observed = account([edge, a, b], periods, expected, 2)
        self.assertEqual(observed, {"0": {"found": 2, "inside": 1}, "3": {"found": 1, "inside": 1}})
        for events in ([edge, b], [a, a], [a, b, (23, 25, ok)], [a, (14, 19, b"1:1000;1:800;")],
                       [a, b, (9, 14, ok)]):
            with self.assertRaises(ValueError):
                account(events, periods, expected, 2)

    def test_missing_extra_reordered_and_retimed_are_fatal(self):
        expected = [(5, 8, (1, 1)), (9, 12, (0, 1))]
        for rows in (b"", self.a, self.a + self.b * 2, self.b + self.a, self.a + self.a,
                     self.a.replace(b"5,8", b"6,8") + self.b, self.a + self.b.rstrip()):
            with self.subTest(rows=rows), self.assertRaises(ValueError):
                self.run_check("x11", rows, expected)
        with self.assertRaises(ValueError):
            maps.audit(self.dir, "gdi", 4, [])

    def test_counts_must_be_recovered_from_the_masks(self):
        for target in ((0, 1), (1, 2)):
            with self.assertRaises(ValueError):
                self.run_check("x11", self.a, [(5, 8, target)])
        with self.assertRaises(ValueError):
            self.run_check("gdi", self.a, [(5, 8, (11, 12, 1, 2, 1, 0))])

    def test_no_alias_invalid_run_or_recognizable_frame_allowed(self):
        for text in (b"4:20000;", b"4:80001;", b"4:fffff;", b"3:0;", b"3:0;1:0;",
                     b"04:0;", b"4:00;", b"3:800;1:1800;", b"4:0", b"999999:0;"):
            with self.subTest(text=text), self.assertRaises(ValueError):
                maps.decode(text, 4)
        self.assertEqual(maps.decode(b"4:80000;", 4), [maps.BLACK] * 4)

    def test_references_reject_impossible_masks(self):
        for body in (self.a.replace(b"1:800;", b"1:1800;"),
                     self.a.replace(b"1:1800;", b"1:1000;")):
            with self.assertRaises(ValueError):
                self.run_check("x11", body, [(5, 8, (1, 1))])
        self.art[18, 3, :3] = 0
        (self.dir / "reference.bgra").write_bytes(self.art.tobytes())
        with self.assertRaisesRegex(ValueError, "black"):
            self.run_check("x11", self.a, [(5, 8, (1, 1))])
