"""Require each drawing in the play itself, including the first and last."""
import unittest

from complete_plays import spans


class CompletePlays(unittest.TestCase):
    def collect(self, samples, expected=(10, 11, 12, 0)):
        return spans(samples, 100, 160, list(expected), "Saved 0")

    def test_neutral_hold_is_distinct_from_the_return_to_reading(self):
        samples = [(100, 102, 0), (103, 104, 10), (105, 106, 10), (107, 111, 11),
                   (112, 115, 12), (120, 124, 0), (130, 141, 0)]
        self.assertEqual(self.collect(samples), [(2, 4, 6), (1, 11, 11), (1, 15, 15), (2, 24, 41)])

    def test_no_credit_for_a_read_crossing_either_boundary(self):
        for first, end in ((99, 152), (100, 160), (100, 161)):
            with self.subTest(begin=first, end=end), self.assertRaisesRegex(ValueError, "Saved 0"):
                self.collect([(first, 101, 10), (102, 112, 11), (113, 125, 12), (126, end, 0)])

    def test_crossing_samples_cannot_replace_an_expired_first_or_last_drawing(self):
        middle = [(106, 111, 10), (112, 116, 11), (118, 124, 12), (130, 133, 0)]
        self.assertEqual(self.collect([(92, 104, 10)] + middle + [(156, 164, 0)]),
                         [(1, 11, 11), (1, 16, 16), (1, 24, 24), (1, 33, 33)])

    def test_unknown_or_skipped_steps_are_failures(self):
        for ids in ((10, 12, 0), (10, 11, -1, 12, 0), (10, 11, 0), (10, 11, 12), ()):
            with self.subTest(drawings=ids), self.assertRaisesRegex(ValueError, "expected"):
                self.collect([(100 + 2*i, 101 + 2*i, n) for i, n in enumerate(ids)])

    def test_later_replay_or_reordered_drawing_fails(self):
        for ids in ((10, 12, 11, 0), (10, 11, 12, 11, 12, 0), (10, 11, 12, 0, 10)):
            with self.subTest(drawings=ids), self.assertRaisesRegex(ValueError, "expected"):
                self.collect([(100 + 2*i, 101 + 2*i, n) for i, n in enumerate(ids)])

