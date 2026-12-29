"""Check lossless capture while a classifier is delayed."""
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from read_queue import audit, check, stall


def capture(i):
    return dict(start_us=100+i*4000, end_us=2100+i*4000, frame=1 if i<24 else 2)


def timestamps(items):
    return [dict(read=i, start_us=r["start_us"], end_us=r["end_us"],
                 checking_us=r["end_us"] if not i else 163000+i, checked_us=163001+i)
            for i, r in enumerate(items)]


class ScreenQueue(unittest.TestCase):
    def test_one_record_per_observation(self):
        reads = [capture(i) for i in range(40)]
        queue = timestamps(reads)
        self.assertEqual(check(reads, queue),
                         dict(checked=40, max_read_us=2000, max_gap_us=2000, max_check_us=160901, peak_pending=40))
        for bad in [queue[:-1], queue[1:]+queue[:1], queue[:2]+queue[1:]]:
            with self.assertRaises(ValueError):
                check(reads, bad)
        for key, value in (("read", 7), ("start_us", 2), ("end_us", 42), ("checking_us", 0),
                           ("checked_us", 500000)):
            bad = queue.copy()
            bad[1] = dict(bad[1], **{key: value})
            with self.assertRaises(ValueError):
                check(reads, bad)

    def test_cannot_overwrite_a_pending_image(self):
        samples = [capture(i) for i in range(65)]
        marks = [dict(row, checking_us=270000+i, checked_us=270001+i)
                 for i, row in enumerate(timestamps(samples))]
        self.assertEqual(check(samples[:64], marks[:64])["peak_pending"], 64)
        with self.assertRaisesRegex(ValueError, "Overwrote"):
            check(samples, marks)

    def test_control_requires_the_next_pose_during_the_stall(self):
        samples = [capture(i) for i in range(40)]
        marks = timestamps(samples)
        with TemporaryDirectory() as directory:
            folder = Path(directory)
            info = dict(capture="bounded-64")
            with self.assertRaises(ValueError):
                audit(folder, info, samples)
            csv = folder / "processing.csv"
            csv.write_text(",".join(marks[0]) + "\n" +
                           "".join(",".join(map(str, mark.values()))+"\n" for mark in marks))
            self.assertEqual(audit(folder, info, samples)["processing"]["checked"], 40)
            with self.assertRaises(ValueError):
                audit(folder, {}, samples)
            stall(folder, samples, 160)
            with self.assertRaises(ValueError):
                stall(folder, samples, 164)
            with self.assertRaises(ValueError):
                stall(folder, [dict(row, frame=1) for row in samples], 160)
