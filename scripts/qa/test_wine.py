"""The compatibility test driver must not hide a failed startup."""
from contextlib import redirect_stderr
import csv
from io import StringIO
import os
from pathlib import Path
from shutil import which
import subprocess as sp
import sys
from tempfile import TemporaryDirectory
from threading import Event
import unittest
from unittest.mock import patch

import wine


class Residency(unittest.TestCase):
    def test_a_long_picker_and_slow_counter_write_do_not_skip_a_second(self):
        now = 0.0
        first = Event()
        running = Event()
        finished = Event()
        times = []
        number = 0

        def cycle():
            nonlocal number
            start = number * 4 + .02
            number += 1
            if number == 1:
                running.set()
                self.assertTrue(first.wait(3), "Counter blocked on picker")
                finished.set()
            return start, start + .5, start + 1.022

        def sleep(delay):
            nonlocal now
            now += delay

        def snapshot(zero):
            nonlocal now
            i = len(times)
            if i == 1:
                self.assertTrue(running.wait(3))
                self.assertFalse(finished.is_set())
                first.set()
            times.append(now - zero)
            # Baseline took 10.8 ms. A later long sample overlaps a
            # deadline by 41.6 ms, as in the old missed second 25,801.
            now += {0: .0108, 8: 1.0416}.get(i, 0)
            return dict(seconds=times[-1], children=0)

        events, samples = StringIO(), StringIO()
        with patch.object(wine, "monotonic", lambda: now), patch.object(wine, "sleep", sleep):
            wine.observe_shell(4, cycle, snapshot, events, samples)
        self.assertTrue(finished.is_set())
        self.assertEqual(len(list(csv.DictReader(StringIO(events.getvalue())))), 48)
        rows = list(csv.DictReader(StringIO(samples.getvalue())))
        self.assertEqual([int(r["scheduled_s"]) for r in rows], list(range(193)))
        self.assertEqual([int(t) for t in times], list(range(193)))
        self.assertAlmostEqual(times[9], 9.0524)
        self.assertAlmostEqual(times[10], 10.0108)
        self.assertAlmostEqual(times[-1], 192.0108)

    def test_a_whole_lost_slot_and_an_interaction_error_must_both_fail(self):
        def pause(_):
            pass
        def failure():
            raise RuntimeError("Dialog failed")
        for cycle, late, message in [(failure, False, "Dialog failed"),
                                     (lambda: (.1,.2,.3), True, "outside second 1")]:
            times = iter([0, 2 if late else 1, 2, 3, 4])
            def snapshot(_):
                return dict(seconds=next(times), children=0)
            with patch.object(wine, "monotonic", lambda: 0), patch.object(wine, "sleep", pause):
                with self.assertRaisesRegex(RuntimeError, message):
                    wine.observe_shell(4, cycle, snapshot, StringIO(), StringIO())


class Startup(unittest.TestCase):
    def test_changed_launcher_invalidates_success_and_keeps_the_starting_hash(self):
        from hashlib import sha256
        import desktop
        for change in (True, False):
            with self.subTest(change=change), TemporaryDirectory() as tmp:
                root = Path(tmp)
                script = root / "scripts/cloud/wine.sh"
                script.parent.mkdir(parents=True)
                script.write_bytes(b"initial")
                def run(command, **opts):
                    opts["stdout"].write(b"test result: ok. 1 passed\n")
                    if change:
                        script.write_bytes(b"changed")
                    return sp.CompletedProcess(command, 0)
                with patch.object(desktop, "ROOT", root), patch.object(desktop, "gui_runner", return_value="fake"), \
                        patch.object(desktop.subprocess, "run", side_effect=run):
                    if change:
                        with self.assertRaisesRegex(ValueError, "launcher changed"):
                            desktop.gui_test(root, {})
                        with self.assertRaisesRegex(ValueError, "launcher exit"):
                            wine.check_trial(root)
                    else:
                        desktop.gui_test(root, {})
                        wine.check_trial(root)
                self.assertEqual((root / "launcher.sha256").read_text(), sha256(b"initial").hexdigest() + "\n")

    def test_complete_idle_data_cannot_hide_a_failed_or_missing_launcher_exit(self):
        import budgets
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            log = root / "runner.log"
            status = root / "runner-status.txt"
            ok = "test result: ok. 50 passed\n"
            log.write_text(ok)
            # Historical evidence predates the status record.
            wine.check_trial(root)
            for data in (b"started\n", b"started\nreturned 19\n", b"started\nreturned 0\nreturned 0\n"):
                status.write_bytes(data)
                with self.assertRaisesRegex(ValueError, "launcher exit"):
                    budgets.collect("settled", root / "settled")
            status.write_bytes(b"started\nreturned 0\n")
            wine.check_trial(root)
            log.write_text(ok + "scripts/cloud/wine.sh: line 70: DISPLAY: unbound variable\n")
            for kind in ("edits", "controls", "settled"):
                with self.assertRaisesRegex(ValueError, "Launcher error"):
                    budgets.collect(kind, root / "settled" if kind == "settled" else root)
            log.unlink()
            with self.assertRaisesRegex(ValueError, "launcher exit"):
                wine.check_trial(root)

    def test_service_fault_after_a_successful_test_is_a_failure(self):
        ok = b"test result: ok. 5 passed; 0 failed\n"
        wine.check_exit(ok, "test")
        with self.assertRaisesRegex(ValueError, "Launcher error"):
            wine.check_exit(ok + b"scripts/cloud/wine.sh: line 70: DISPLAY: unbound variable", "test")
        for message in [b"wine: Unhandled page fault on write access", b"Unhandled exception",
                        b"wine: Call from a service to unimplemented function"]:
            with self.subTest(message=message), self.assertRaisesRegex(ValueError, "Wine fault in test"):
                wine.check_exit(ok + message, "test")

    @unittest.skipUnless(sys.platform.startswith("linux") and which("timeout"), "Linux Wine launcher")
    def test_cloud_launcher_returns_failure_for_a_fault_after_normal_exit(self):
        # A fake private display isolates launcher plumbing from Wine. It
        # writes the same diagnostic that followed our 5 passing UI tests.
        script = Path(__file__).resolve().parents[1] / "cloud" / "wine.sh"
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            client = root / "probe.exe"
            client.touch()
            fake = root / "bin" / "xvfb-run"
            fake.parent.mkdir()
            fake.write_text('#!/bin/sh\necho "client ok"\necho "$DIAGNOSTIC" >&2\nexit "$STATUS"\n')
            fake.chmod(0o700)
            for diagnostic, code, expected in (
                    ("completed", 0, 0), ("wine: Unhandled page fault on write access", 0, 1),
                    ("Unhandled exception", 0, 1), ("wine: Unhandled page fault", 19, 19),
                    ("client failed", 23, 23)):
                with self.subTest(diagnostic=diagnostic, code=code):
                    env = dict(os.environ, MIRELLE_HOME=tmp, DIAGNOSTIC=diagnostic, STATUS=str(code))
                    result = sp.run(["bash", script, client], env=env, capture_output=True,
                                    text=True, timeout=15)
                    self.assertEqual(result.returncode, expected, result.stderr)
                    self.assertEqual(result.stdout, "client ok\n")
                    self.assertIn(diagnostic, result.stderr)
                    self.assertEqual(list(root.glob("wine.*")), [])

    @unittest.skipUnless(sys.platform.startswith("linux") and which("timeout"), "Linux Wine launcher")
    def test_running_launcher_cannot_read_appended_commands(self):
        # A long command can outlive an edit to the checkout. Make the
        # fake display extend a disposable copy while Bash is waiting.
        cloud = Path(__file__).resolve().parents[1] / "cloud"
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "env.sh").write_bytes((cloud / "env.sh").read_bytes())
            client = root / "empty.exe"
            client.touch()
            fake = root / "bin" / "xvfb-run"
            fake.parent.mkdir()
            fake.write_text('#!/bin/sh\necho "exit 41" >> "$SCRIPT"\necho "$DIAGNOSTIC" >&2\n')
            fake.chmod(0o700)
            for diagnostic, expected in (("completed", 0), ("wine: Unhandled page fault", 1)):
                script = root / "runner.sh"
                script.write_bytes((cloud / "wine.sh").read_bytes())
                env = dict(os.environ, MIRELLE_HOME=tmp, SCRIPT=str(script), DIAGNOSTIC=diagnostic)
                result = sp.run(["bash", script, client], env=env, text=True, capture_output=True, timeout=15)
                self.assertTrue(script.read_text().endswith("exit 41\n"))
                self.assertIn(diagnostic, result.stderr)
                self.assertEqual(result.returncode, expected)
                self.assertEqual(list(root.glob("wine.*")), [])

    def test_search_handles_badwindow_but_never_retries_a_click(self):
        args = (*wine.VISIBLE_SEARCH, "^Mirelle .*Choose files$")
        error = sp.CompletedProcess(args, 1, "", "BadWindow (invalid Window parameter) X_QueryTree")
        ok = sp.CompletedProcess(args, 0, "123", "")
        log = StringIO()
        with redirect_stderr(log), patch.object(wine, "sleep"), patch.object(
            wine.sp, "run", side_effect=[error, ok, error]
        ) as probe:
            self.assertEqual(wine.get(*args), "123")
            with self.assertRaises(sp.CalledProcessError):
                wine.get(*args, "click", "1")
            self.assertEqual(probe.call_count, 3)
        self.assertEqual(log.getvalue().count("BadWindow"), 2)

    def test_disappearing_window_rechecks_only_the_passive_listing(self):
        args = ("xwininfo", "-root", "-tree")
        error = sp.CompletedProcess(args, 1, "", "Bad Window")
        ok = sp.CompletedProcess(args, 0, "new tree", "")
        log = StringIO()
        with redirect_stderr(log), patch.object(wine, "sleep"), patch.object(
            wine.sp, "run", side_effect=[error, ok]
        ) as probe:
            self.assertEqual(wine.get(*args), "new tree")
            self.assertEqual([call.args[0] for call in probe.call_args_list], [args, args])
        self.assertIn("Bad Window", log.getvalue())

    def test_missing_display_fails_immediately_with_reason(self):
        args = ("xwininfo", "-root", "-tree")
        error = sp.CompletedProcess(args, 1, "", "unable to open display")
        log = StringIO()
        with redirect_stderr(log), patch.object(wine.sp, "run", return_value=error) as probe:
            with self.assertRaises(sp.CalledProcessError) as raised:
                wine.get(*args)
            probe.assert_called_once()
        self.assertEqual(raised.exception.stderr, error.stderr)
        self.assertIn(error.stderr, log.getvalue())

    @unittest.skipUnless(sys.platform.startswith("linux") and all(
        which(cmd) for cmd in ("xvfb-run", "Xvfb", "xauth", "xwininfo", "xsetroot")
    ), "requires a private virtual display")
    def test_display_persists_between_connections(self):
        # The server drops its root properties on reset. Keep a marker to
        # detect even a fast reset that happens to let the next client in.
        script = """
import subprocess as sp
for i in range(12):
    name = f"Mirelle test {i}"
    sp.run(["xsetroot", "-name", name], check=True)
    tree = sp.check_output(["xwininfo", "-root", "-tree"], text=True)
    if name not in tree:
        raise RuntimeError("X11 display reset between clients")
"""
        sp.run(["xvfb-run", "-a", "-s", wine.SERVER_ARGS, sys.executable, "-c", script],
               check=True, timeout=30, cwd=Path(__file__).parent)


if __name__ == "__main__":
    unittest.main()
