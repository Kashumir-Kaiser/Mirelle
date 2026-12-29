"""Verify that losing a server change can never pass the OLE audit."""
import csv
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from notice_records import event_times, updates


class Delivery(unittest.TestCase):
    def setUp(self):
        workspace = TemporaryDirectory()
        self.addCleanup(workspace.cleanup)
        self.folder = Path(workspace.name)
        self.actions = [dict(play="0", begin_us="100000", cancel_us="540000", settled_us="680000")]
        (self.folder / "notice-exit.txt").write_text("0")
        (self.folder / "event-errors.csv").write_text("begin_us,end_us,runs\n")
        self.rows = [[55000, 54, 148, 329, 15, 1, 301, 57000, 0, 0, 0],
                     [144647, 144, 152, 57, 48, 20, 1, 150531, 1, 0, 0],
                     [243647, 243, 144, 53, 56, 24, 1, 245327, 2, 0, 0],
                     [471647, 471, 144, 53, 56, 24, 1, 475047, 0, 0, 0]]

    def trace(self, rows, reduced=False):
        with (self.folder / "updates.csv").open("w", newline="") as f:
            out = csv.writer(f)
            out.writerow("received_us server_ms left top width height parts end_us frame black unmatched".split())
            out.writerows(rows)
        (self.folder / "notice.txt").write_text(f"MIT-SHM=0\n{len(rows)} damage groups\n")
        return updates(self.folder, self.actions, 168, "copied", reduced)

    def test_every_change(self):
        self.assertEqual(self.trace(self.rows), 3)
        reduced = [self.rows[i] for i in (0, 2, 3)]
        self.assertEqual(self.trace(reduced, True), 2)
        with self.assertRaises(ValueError):
            self.trace(reduced)

    def test_missing_restored_or_reordered(self):
        for indices in ([0, 1, 3], [0, 1, 2], [0, 1, 2, 3, 3], [0, 2, 1, 3]):
            with self.subTest(indices=indices), self.assertRaises(ValueError):
                self.trace([self.rows[i] for i in indices])

    def test_bad_region_wrong_clock_and_failed_capture(self):
        for index, value in [(0, 141000), (1, 245), (2, -1), (3, 430), (4, 0), (5, 500),
                             (6, 2), (7, 541000), (8, -1), (9, 1), (10, 1)]:
            trial = [list(r) for r in self.rows]
            trial[2][index] = value
            with self.subTest(column=index), self.assertRaises(ValueError):
                self.trace(trial)

    def test_server_millisecond_rollover(self):
        point = 2**32 * 1000
        row = dict(received_us=point + 2300, server_ms=2**32 - 1, end_us=point + 3800)
        self.assertEqual(event_times(row), (point - 1000, point + 2300, point + 3800))


if __name__ == "__main__":
    unittest.main()
