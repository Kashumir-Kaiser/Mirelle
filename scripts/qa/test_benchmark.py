"""Prove the lock serializes live jobs from separate workspaces, including failure paths."""
import os
from pathlib import Path
import select
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from benchmark import exclusive_trial


@unittest.skipUnless(sys.platform == "linux", "Linux measurements")
class BenchmarkLock(unittest.TestCase):
    def test_live_measurements_wait_even_across_source_trees(self):
        with TemporaryDirectory() as root, TemporaryDirectory() as checkout, \
                patch("benchmark.tempfile.gettempdir", return_value=root):
            done = Path(root) / "entered"
            script = ("from benchmark import exclusive_trial\n"
                      "from pathlib import Path\n"
                      "import sys\n"
                      "with exclusive_trial():\n"
                      "    Path(sys.argv[1]).touch(exist_ok=False)\n")
            env = dict(os.environ, TMPDIR=root, PYTHONPATH=str(Path(__file__).parent.resolve()))
            child = None
            try:
                with self.assertRaisesRegex(RuntimeError, "Aborted trial"):
                    with exclusive_trial():
                        child = subprocess.Popen([sys.executable, "-c", script, str(done)], cwd=checkout,
                                                 stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                                 env=env, text=True)
                        self.assertTrue(select.select([child.stdout], [], [], 10)[0])
                        self.assertIn("Waiting for another Mirelle benchmark", child.stdout.readline())
                        self.assertFalse(done.exists())
                        self.assertIsNone(child.poll())
                        raise RuntimeError("Aborted trial")
                output = child.communicate(timeout=10)[0]
                self.assertEqual(child.returncode, 0, output)
                self.assertTrue(done.exists())
            finally:
                if child is not None:
                    if child.poll() is None:
                        child.terminate()
                    child.communicate(timeout=10)

    def test_audit_does_not_own_the_lock(self):
        with patch("benchmark.tempfile.gettempdir", side_effect=AssertionError("Lock attempt")):
            with exclusive_trial(recording=False):
                pass
            with patch("benchmark.sys.platform", "win32"), exclusive_trial():
                pass

    def test_lock_directory_must_be_private_and_not_a_link(self):
        with TemporaryDirectory() as root, patch("benchmark.tempfile.gettempdir", return_value=root):
            path = Path(root) / f"mirelle-bench-{os.geteuid()}"
            path.mkdir()
            path.chmod(0o755)
            with self.assertRaises(PermissionError), exclusive_trial():
                self.fail("Permissive directory accepted")
        with TemporaryDirectory() as root, patch("benchmark.tempfile.gettempdir", return_value=root):
            (Path(root) / f"mirelle-bench-{os.geteuid()}").symlink_to(root, target_is_directory=True)
            with self.assertRaises(OSError), exclusive_trial():
                self.fail("Symlink accepted")

