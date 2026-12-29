"""Synthetic regression cases for the portable Windows startup verifier."""
import csv
import io
import unittest

from verify_portable_windows import startup


class PortableTimings(unittest.TestCase):
    def setUp(self):
        self.rows = [[i, "tray-event" if i % 2 else "reader", 100, 200, 500000] for i in range(51)]
        self.rows[0][-1] = 2000000

    def read(self):
        stream = io.StringIO()
        writer = csv.writer(stream, quoting=csv.QUOTE_ALL)
        writer.writerow(["iteration", "route", "reader_us", "tray_us", "picker_us"])
        writer.writerows(self.rows)
        return startup(stream.getvalue().encode("utf-8-sig"))

    def test_nearest_rank(self):
        for row in self.rows[-2:]:
            row[-1] += 1
        self.assertEqual(self.read()["picker"], {"first_us": 2000000, "warm_p95_us": 500000})
        self.rows[-3][-1] += 1
        self.assertRaises(ValueError, self.read)

    def test_first_launch_checked_separately(self):
        self.rows[0][-1] += 1
        self.assertRaises(ValueError, self.read)

    def test_missing_restart(self):
        self.rows.pop()
        self.assertRaises(ValueError, self.read)

    def test_wrong_route_or_iteration(self):
        self.rows[1][1] = "reader"
        self.assertRaises(ValueError, self.read)
        self.rows[1] = self.rows[3]
        self.assertRaises(ValueError, self.read)

    def test_unordered_clocks(self):
        self.rows[4][2] = 250
        self.assertRaises(ValueError, self.read)
