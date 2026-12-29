"""Fail on missed, stale or corrupted images in a packaged drag session."""
import unittest

from hover_records import check_intervals


def read(start, pose):
    return dict(start_us=start, end_us=start + 10, frame=pose, unmatched=0, black=0)


def drag(index, start):
    return dict(play=index, begin_us=start, cancel_us=start + 400000, settled_us=start + 540000)


class HoverChecks(unittest.TestCase):
    def setUp(self):
        self.actions = [drag(0, 100000), drag(1, 700000)]
        self.reads = [read(5000, 0), read(100020, 1), read(200020, 2), read(505000, 0),
                      read(700050, 1), read(800050, 2), read(1150000, 0)]

    def test_complete_and_reduced(self):
        self.assertEqual(check_intervals(self.reads, self.actions, False)["changes"], 6)
        reduced = [r for r in self.reads if r["frame"] != 1]
        self.assertEqual(check_intervals(reduced, self.actions, True)["changes"], 4)
        with self.assertRaises(ValueError):
            check_intervals(reduced, self.actions, False)
        with self.assertRaises(ValueError):
            check_intervals(self.reads, self.actions, True)

    def test_right_order_wrong_drag(self):
        # The total sequence still matches, but the second Look begins early.
        self.reads[4] = read(650000, 1)
        with self.assertRaises(ValueError):
            check_intervals(self.reads, self.actions, False)

    def test_read_crossing_cancel_is_too_late(self):
        self.reads[2]["end_us"] = self.actions[0]["cancel_us"] + 1
        with self.assertRaises(ValueError):
            check_intervals(self.reads, self.actions, False)

    def test_missed_deadline(self):
        self.reads[-1] = read(self.actions[1]["settled_us"] + 3, 0)
        with self.assertRaises(ValueError):
            check_intervals(self.reads, self.actions, False)

    def test_unknown_or_stale_after_stop(self):
        for fault in (-1, 1, 2, 18):
            with self.subTest(fault=fault), self.assertRaises(ValueError):
                check_intervals(self.reads + [read(1300000, fault)], self.actions, False)

    def test_one_pixel_fails(self):
        for key in ("black", "unmatched"):
            bad = [dict(row) for row in self.reads]
            bad[2][key] = 1
            with self.subTest(key=key), self.assertRaises(ValueError):
                check_intervals(bad, self.actions, False)

    def test_ambiguous_first_read_and_missing_baseline(self):
        for clean in (self.reads[1:], [dict(self.reads[0], end_us=100001)] + self.reads[1:]):
            with self.assertRaises(ValueError):
                check_intervals(clean, self.actions, False)


if __name__ == "__main__":
    unittest.main()
