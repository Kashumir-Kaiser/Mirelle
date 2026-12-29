"""Use synthetic clocks so the Linux scheduling evidence is auditable on Windows."""
from copy import deepcopy
import json
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from linux_context import between, inspect, read_cpus, recording


def sample(t):
    return dict(cpus={"0": dict(busy=4*t, idle=5*t, iowait=0, steal=t),
                      "3": dict(busy=t, idle=6*t, iowait=t, steal=2*t)},
                quota_us=150000, period_us=100000, cgroup=dict(nr_periods=t*100, nr_throttled=t*5,
                                                              throttled_usec=t*2000),
                observer_cpu_s=t / 8, monotonic_s=t * 10)


class ContextTest(unittest.TestCase):
    def test_keeps_failed_trial_and_does_not_overwrite_it(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "context.json"
            with patch("linux_context.snapshot", side_effect=[sample(3), sample(4)]):
                with self.assertRaisesRegex(RuntimeError, "Test failure"):
                    with recording(path):
                        raise RuntimeError("Test failure")
            self.assertEqual(inspect(path), between(sample(3), sample(4)))
            self.assertEqual(json.loads(path.read_text())["start"]["monotonic_s"], 0)
            with self.assertRaises(FileExistsError):
                with recording(path):
                    self.fail("Cannot overwrite")
            path.write_text('{"end": 0}')
            with self.assertRaises(ValueError):
                inspect(path)
        with patch("linux_context.snapshot", side_effect=AssertionError("Unexpected sampling")):
            with recording(None):
                pass

    def test_display_context_excludes_audit_and_preserves_launcher_failure(self):
        import saved
        with tempfile.TemporaryDirectory() as root:
            base = Path(root)
            record = base / "timed-shared-context.json"
            with patch("linux_context.snapshot", side_effect=[sample(2), sample(5)]) as points, \
                    patch("saved.replay.wine", side_effect=RuntimeError("Screen launcher failed")):
                with self.assertRaisesRegex(RuntimeError, "Screen launcher failed"):
                    saved.inspect(base, "timed-shared", run=True, all_scales=True, context=True)
                self.assertEqual(points.call_count, 2)
            self.assertEqual(inspect(record), between(sample(2), sample(5)))
            with patch("linux_context.snapshot", side_effect=AssertionError("Unexpected sampling")):
                record.write_text("{}")
                with self.assertRaisesRegex(ValueError, "Missing start or end"):
                    saved.inspect(base, "timed-shared", run=False, all_scales=True, context=True)

    def test_only_selected_cpus_and_no_double_counting(self):
        times = SimpleNamespace(user=41, system=20, nice=1, irq=2, softirq=6, idle=22,
                                iowait=3, steal=5, guest=20, guest_nice=1)
        self.assertEqual(read_cpus({1}, [None, times]),
                         {"1": dict(busy=70, idle=22, iowait=3, steal=5)})

    def test_difference_and_shares(self):
        data = between(sample(4), sample(5))
        self.assertEqual(data["elapsed_s"], 10)
        self.assertEqual(data["observer_cpu_s"], .125)
        self.assertEqual(data["selected_percent"], dict(busy=25, idle=55, iowait=5, steal=15))
        self.assertEqual(data["per_cpu_percent"]["3"]["steal"], 20)
        self.assertEqual(data["cgroup"]["nr_throttled"], 5)
        self.assertEqual(data["quota_cores"], 1.5)
        self.assertIsNone(between(dict(sample(1), quota_us=None), dict(sample(2), quota_us=None))["quota_cores"])

    def test_reject_regressions_missing_fields_or_incomparable_intervals(self):
        a = sample(4)
        b = sample(5)
        for bad in [dict(b, observer_cpu_s=.1), dict(b, period_us=True), dict(b, quota_us=100000),
                    dict(b, cgroup={}), dict(b, cpus={}), dict(b, cpus={"0": b["cpus"]["0"]}),
                    dict(b, extra="invalid"), a]:
            with self.assertRaises(ValueError):
                between(a, bad)
        for bad in [3, -2, float("inf"), float("nan"), None, False]:
            end = deepcopy(b)
            end["cpus"]["3"]["iowait"] = bad
            with self.assertRaises(ValueError):
                between(a, end)
