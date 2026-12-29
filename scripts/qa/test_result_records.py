"""A damaged read, a missed play or a changed command must fail the result-window test."""
import unittest
import numpy as np
from notice_records import regions
from result_records import CASE, FRAMES, completions, observed, runner_exit


def fixture():
    poses = [0] + [9, *FRAMES]
    readings = []
    events = []
    for i, frame in enumerate(poses, start=1):
        t = i * 100000
        events.append(dict(frame=frame, received_us=t+200, end_us=t+400, server_ms=t//1000,
                           parts=12 if i == 1 else 1, black=0, unmatched=0))
        readings.append(dict(frame=frame, start_us=t+1500, end_us=t+2000, black=0, unmatched=0))
    return readings, events


class RecordedResult(unittest.TestCase):
    def test_result_window_test_must_finish_once(self):
        start = b"running 1 test\r\n"
        ran = b"test " + CASE.encode() + b" ... ok\r\n"
        end = (b"test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 59 filtered out; "
               b"finished in 104.48s\r\n")
        good = start + ran + end
        runner_exit(good, ".", "shared")
        warning = b'Xlib:  extension "MIT-SHM" missing on display ":100".\n'
        interleaved = good.replace(b" ... ok", b" ... " + warning * 3 + b"ok")
        runner_exit(interleaved, ".", "copied")
        with self.assertRaises(ValueError):
            runner_exit(interleaved, ".", "shared")
        with self.assertRaises(ValueError):
            runner_exit(interleaved.replace(warning, b"unexpected diagnostic\n"), ".", "copied")
        for bad in (start + end, start + ran, good * 2, start + end + ran, good + b"Unhandled page fault",
                    good.replace(b"saved_result_window", b"submissions"), good.replace(b"0 failed", b"1 failed")):
            with self.assertRaises(ValueError):
                runner_exit(bad, ".", "shared")

    def test_affected_warmup_is_required_by_both_sources(self):
        polls, damage = fixture()
        status = observed(polls, damage, 1)
        self.assertEqual(status["changes"], 9)
        self.assertEqual(status["affected"][0]["play"], 0)
        for records in (polls, damage):
            for key, value in (("frame", -1), ("frame", 10), ("black", 1), ("unmatched", 1)):
                with self.subTest(key=key, value=value):
                    old = records[3][key]
                    records[3][key] = value
                    with self.assertRaises(ValueError):
                        observed(polls, damage, 1)
                    records[3][key] = old
        with self.assertRaises(ValueError):
            observed(polls[:3] + polls[4:], damage, 1)
        with self.assertRaises(ValueError):
            observed(polls, damage[:3] + damage[4:], 1)

    def test_disordered_or_shifted_screen_clock(self):
        for key, value in (("start_us", 0), ("end_us", 0), ("start_us", 580000)):
            polls, damage = fixture()
            polls[3][key] = value
            with self.assertRaises(ValueError):
                observed(polls, damage, 1)
        polls, damage = fixture()
        damage[4]["server_ms"] = 300
        with self.assertRaises(ValueError):
            observed(polls, damage, 1)

    def test_job_and_keyboard_focus_checks(self):
        rows = [dict(dpi=192, play=play, job=2+play, revision=2*(play+1),
                     frame=value, elapsed_us=i*100000+10000, focus_checks=i+1)
                for play in range(2) for i, value in enumerate(FRAMES)]
        completions(rows, 192, 2)
        for key, value in (("revision", 2), ("play", 0), ("dpi", 96), ("frame", 12),
                           ("focus_checks", 1), ("elapsed_us", 0), ("job", 2)):
            with self.subTest(key=key):
                saved = rows[9]
                rows[9] = dict(saved, **{key: value})
                with self.assertRaises(ValueError):
                    completions(rows, 192, 2)
                rows[9] = saved
        with self.assertRaises(ValueError):
            completions(rows[:-1], 192, 2)

    def test_interior_hole_in_correct_bounds_is_rejected(self):
        # The top and bottom of a composite update can be right while a
        # single changing point in its interior has never been redrawn.
        image = np.full((19, 3, 3), 0xff000000, dtype=np.uint32)
        image[1, 1, 1] += 1
        parts = [dict(update=0, part=1, more=0, server_ms=100, left=0, top=0, width=3, height=3)]
        for i in range(3):
            parts.append(dict(update=1, part=i+1, more=int(i<2), server_ms=200,
                              left=0, top=i, width=3, height=1))
        events = [dict(parts[0], frame=0, parts=1), dict(parts[-1], frame=1, parts=3)]
        regions(events, parts, image)
        for key, value in (("width", 1), ("top", 2), ("more", 0), ("part", 3), ("server_ms", 201)):
            original = parts[2]
            parts[2] = dict(original, **{key: value})
            with self.assertRaises(ValueError):
                regions(events, parts, image)
            parts[2] = original
        with self.assertRaises(ValueError):
            regions(events, parts + [parts[-1]], image)
        with self.assertRaises(ValueError):
            regions(events, parts[:-1], image)
