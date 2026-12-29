"""B06. A drawing observed on a different play cannot repair a failed pair."""
import unittest

from result_pairs import measurements


class ResultPair(unittest.TestCase):
    def setUp(self):
        self.events = [dict(server_ms=i*100, received_us=i*100000+1, end_us=i*100000+2)
                       for i in range(10)]
        self.timings = [dict(focus_checks=i+2) for i in range(8)]
        self.item = dict(play=0, reads_11=21, reads_12=24, last_11_us=397000, first_12_us=401000,
                         server_11_us=300000, server_12_us=400000)

    def test_interval_starts_at_saved_and_keeps_actual_screen_counts(self):
        data = measurements(0, self.item, self.events, self.timings)
        self.assertEqual(data, dict(server11_ms=100, server12_ms=200, drawing11_ms=100, screen11=21,
                                    screen12=24, last11_to_first12_us=4000, done_checks=9))

    def test_rejects_wrong_play_missing_observation_or_impossible_sequence(self):
        for key, value in (("play", 1), ("reads_11", 0), ("reads_12", 0), ("last_11_us", 401000),
                           ("first_12_us", 395000), ("server_11_us", 200000), ("server_12_us", 900000),
                           ("server_11_us", 400000), ("server_12_us", 299000)):
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                measurements(0, dict(self.item, **{key: value}), self.events, self.timings)

