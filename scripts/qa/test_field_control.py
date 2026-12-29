"""The field comparison must keep paired order, layout and every stall."""
from collections import Counter
import csv
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from field_control import TEST, HEADER, audit, compare, schedule


def trial(session=1):
    rows = []
    for i, row in enumerate(schedule(session)):
        t = 100_000 if row[-1] == "app" else 90_000
        start = 1_000_000 * (1 + i)
        rows.append(dict(zip(HEADER, (*row, str(t - 500), str(t), "10", "109", "4216",
                                     str(start), str(start + t + 10)), strict=True)))
    return rows


class MatchedFields(unittest.TestCase):
    def test_counterbalanced_warmups_and_outliers(self):
        rows = trial()
        counts = Counter((r["operation"], r["field"], r["rank"]) for r in rows if r["iteration"] != "0")
        self.assertEqual(8, len(counts))
        self.assertEqual({50}, set(counts.values()))
        rows[1]["settled_us"] = "150000"  # Warm-up
        rows[11]["settled_us"] = "100001"
        rows[20]["settled_us"] = "140000"
        output = compare(rows, 1)
        self.assertEqual([5, 10], [r["iteration"] for r in output["over_100_ms"]])
        for results in output["per_operation"].values():
            measured = results["settled_ms"]
            self.assertEqual(10, measured["median_pair_difference_ms"])
            self.assertEqual(100, measured["plain"]["n"])
            self.assertEqual(100, measured["app"]["n"])
            self.assertEqual(100, measured["app"]["p95"])
            self.assertLess(measured["app"]["max"], 150)

    def test_rejects_incomplete_pairs_clock_and_layout_mismatch(self):
        rows = trial()
        for damaged in (rows[1:], rows[:-1], rows + rows[:1], rows[:80] + rows[79:], trial(3)):
            with self.assertRaises(ValueError):
                compare(damaged, 1)
        for key, changed in (("iteration", "2"), ("operation", "paste"), ("rank", "0"),
                             ("lines", "110"), ("units", "3892"), ("control_us", "0"),
                             ("settled_us", "1"), ("thread_100ns", "-1"), ("end_unix_us", "3"),
                             ("begin_unix_us", "1"), ("control_us", "NaN"), ("extra", "1")):
            broken = rows.copy()
            broken[1] = dict(rows[1], **{key: changed})
            with self.subTest(key=key), self.assertRaises(ValueError):
                compare(broken, 1)

    def test_offline_audit_requires_same_binary_and_clean_exits(self):
        with tempfile.TemporaryDirectory() as folder, patch("field_control.inspect", return_value={}):
            root = Path(folder)
            for i in range(1, 4):
                sub = root / str(i)
                sub.mkdir()
                (sub / "runner.sha256").write_text("3" * 64)
                (sub / "runner-status.txt").write_bytes(b"started\nreturned 0\n")
                (sub / "runner.log").write_text(f"test {TEST} ... ok\ntest result: ok. 1 passed; 0 failed;")
                with (sub / "fields.csv").open("w", newline="") as file:
                    out = csv.DictWriter(file, fieldnames=HEADER)
                    out.writeheader()
                    out.writerows(trial(i))
            self.assertEqual(len(audit(root)["sessions"]), 3)
            for name, bad in (("runner-status.txt", b"started\n"), ("runner.log", b"ok"),
                              ("runner.log", b"wine: Unhandled page fault"), ("runner.sha256", b"f" * 64)):
                path = root / "1" / name
                original = path.read_bytes()
                path.write_bytes(bad)
                with self.assertRaises(ValueError):
                    audit(root)
                path.write_bytes(original)
