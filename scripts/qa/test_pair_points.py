"""The observer must account for every failed read at its original timestamp."""
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import numpy as np

import pair_points


class PairPoints(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.path = Path(tmp.name) / "gdi-points.csv"
        self.images = np.array([[[40]*3, [40]*3, [10]*3, [10]*3],
                                [[40]*3, [40]*3, [20]*3, [20]*3]], dtype=np.uint8)
        self.rows = [
            dict(begin_us=1, end_us=2, drawing=11, black=0, neither=0),
            dict(begin_us=3, end_us=4, drawing=-1, black=1, neither=2),
            dict(begin_us=5, end_us=6, drawing=-1, black=0, neither=0),
            dict(begin_us=7, end_us=8, drawing=12, black=0, neither=0)]
        self.first = "3,4,C2K1X1\n"
        self.second = "5,6,C2A1B1\n"

    def maps(self, body):
        self.path.write_text("begin_us,end_us,runs\n" + body, encoding="ascii")
        return list(pair_points.failures(self.path, self.rows, self.images))

    def test_exact_points_cannot_mark_a_one_level_difference_as_shared(self):
        self.images[1, 0, 1] += 1
        self.assertEqual(len(self.maps(self.first + self.second)), 2)
        with self.assertRaisesRegex(ValueError, "contradicts"):
            pair_points.audit(self.path, self.rows, self.images, tolerance=0)

    def test_same_order_same_clock_including_other_unmatched_points(self):
        result = self.maps(self.first + self.second)
        self.assertEqual(result, [(self.rows[1], b"CCKX"), (self.rows[2], b"CCAB")])
        info = pair_points.audit(self.path, self.rows, self.images)
        self.assertEqual(info["maps"], 2)
        self.rows = [self.rows[0], self.rows[-1]]
        self.assertEqual(self.maps(""), [])
        with self.assertRaisesRegex(ValueError, "extra"):
            self.maps(self.second)

    def test_requires_every_event_and_preserves_its_interval(self):
        for body in (self.second, self.first, self.second + self.first,
                     self.first * 2 + self.second, self.first + self.second * 2,
                     self.first + self.second.replace("5,6", "5,7")):
            with self.subTest(body=body), self.assertRaises(ValueError):
                self.maps(body)

    def test_rejects_counts_and_matches_incompatible_with_the_art(self):
        for row in ("C2K2", "C1A1K1X1", "C2X2", "C2A1B1"):
            with self.subTest(row=row), self.assertRaises(ValueError):
                self.maps(f"3,4,{row}\n" + self.second)
        for row in ("C2A2", "C2B2", "C3A1", "A1C1A1B1"):
            with self.subTest(row=row), self.assertRaises(ValueError):
                self.maps(self.first + f"5,6,{row}\n")

    def test_untrusted_map_cannot_exceed_the_bounded_opaque_region(self):
        for text in ("", "C1", "A2B1A2", "C0A4", "A1A3", "A-4", "W4", "X999999", "A4!", "A04"):
            with self.subTest(text=text), self.assertRaises(ValueError):
                pair_points.decode(text, 4)

    def test_split_uses_only_distinguishable_points_and_preserves_direction(self):
        y = np.array([0, 164, 169, 170, 208, 242, 373])
        self.assertEqual(pair_points.split_rows(b"CBBACAC", y), [[164, 169, 12, 2], [170, 242, 11, 2]])
        self.assertEqual(pair_points.split_rows(b"CAABCBC", y), [[164, 169, 11, 2], [170, 242, 12, 2]])
        for other in (b"CBAABBC", b"CKBABCC", b"CXBABCC"):
            self.assertIsNone(pair_points.split_rows(other, y))
        with self.assertRaisesRegex(ValueError, "two parts"):
            pair_points.split_rows(b"CAACCCC", y)


if __name__ == "__main__":
    unittest.main()
