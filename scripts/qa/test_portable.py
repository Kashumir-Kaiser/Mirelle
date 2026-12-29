"""Review the portable launch evidence without executing the test package."""
import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import portable


class FreshLaunch(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.base = Path(temp.name)
        self.kit = self.base / "test.zip"

    def bundle(self, extra=None, bad=False):
        with ZipFile(self.kit, "w") as file:
            sums = []
            for name in sorted(portable.REQUIRED - {"SHA256SUMS.txt"}):
                file.writestr("test/" + name, name.encode())
                sums.append(hashlib.sha256(name.encode()).hexdigest() + "  " + name)
            file.writestr("test/SHA256SUMS.txt", "\n".join(sums) + ("X" if bad else ""))
            if extra:
                file.writestr(extra, b"extra")

    def evidence(self):
        self.bundle()
        kit = portable.package(self.kit)
        portable.save(self.base / "package.json", kit)
        for key, subdir in portable.CASES.items():
            trial = self.base / key
            trial.mkdir()
            prefix = hashlib.sha256(key.encode()).hexdigest()
            portable.save(trial / "status.json", dict(exit_code=0, folder=subdir, prefix=prefix))
            (trial / "launcher.log").write_text(f"wine: created the configuration directory '{prefix}'\n")
            files = {name: dict(sha256=s, mode=0o400 if key == "readonly" else 0o600, modified_ns=50)
                     for name, s in kit["files"].items()}
            for version in ("before", "after"):
                portable.save(trial / (version + ".json"), files)
            for name, title in portable.TITLES.items():
                tree = f'"{title}": ("mirelle.exe" "mirelle.exe")'
                if name == "menu":
                    tree += '\n  0x21 (has no name): ("mirelle.exe" "mirelle.exe")  100x120+123+680  +123+680\n'
                (trial / (name + ".txt")).write_text(tree, encoding="utf-8")
        capture = patch("portable.capture_digest", side_effect=lambda path: path.stem)
        self.addCleanup(capture.stop)
        return capture.start()

    def test_ambiguous_members_or_damaged_manifest(self):
        for name in ("test/../wrong", "test/mirelle.EXE", "wrong/payload", "test//disk", "test/drive:c"):
            self.bundle(name)
            with self.subTest(name=name), self.assertRaises(ValueError):
                portable.package(self.kit)
        self.bundle(bad=True)
        with self.assertRaisesRegex(ValueError, "digests differ"):
            portable.package(self.kit)

    def test_changed_file_or_time_is_not_an_unchanged_installation(self):
        self.evidence()
        self.assertEqual(portable.audit(self.base, self.kit)["prefixes"], 3)
        path = self.base / "unicode/after.json"
        before = json.loads(path.read_text())
        for change in ("sha256", "modified_ns", "mode"):
            after = json.loads(json.dumps(before))
            after["Mirelle.exe"][change] = 0
            path.write_text(json.dumps(after))
            with self.subTest(change=change), self.assertRaisesRegex(ValueError, "folder changed"):
                portable.audit(self.base, self.kit)

    def test_reused_prefix_and_late_fault(self):
        self.evidence()
        trial = self.base / "readonly"
        log = trial / "launcher.log"
        log.write_text(log.read_text() + "Unhandled page fault\n")
        with self.assertRaisesRegex(ValueError, "Wine fault"):
            portable.audit(self.base)
        log.write_bytes((self.base / "spaces/launcher.log").read_bytes())
        record = json.loads((self.base / "spaces/status.json").read_text())
        record["folder"] = portable.CASES["readonly"]
        (trial / "status.json").write_text(json.dumps(record))
        with self.assertRaisesRegex(ValueError, "prefix"):
            portable.audit(self.base)

    def test_stale_screen_or_wrong_window(self):
        picture = self.evidence()
        picture.side_effect = None
        picture.return_value = "same"
        with self.assertRaisesRegex(ValueError, "window did not change"):
            portable.audit(self.base)
        picture.side_effect = lambda path: path.stem
        (self.base / "unicode/choose.txt").write_text("No selection window.")
        with self.assertRaisesRegex(ValueError, "Missing choose"):
            portable.audit(self.base)

    def test_menu_must_appear_at_the_click_and_picker_must_close(self):
        self.evidence()
        path = self.base / "unicode/menu.txt"
        original = path.read_text(encoding="utf-8")
        path.write_text(original.replace("+123+", "+460+"), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "Menu did not open"):
            portable.audit(self.base)
        path.write_text(original, encoding="utf-8")
        with (self.base / "spaces/diagnostics.txt").open("a", encoding="utf-8") as log:
            log.write(portable.TITLES["choose"])
        with self.assertRaisesRegex(ValueError, "Picker did not close"):
            portable.audit(self.base)

    def test_first_launch_requires_complete_ordered_finite_clocks(self):
        self.evidence()
        data = dict(setup_ms=12345, reader_ms=151, picker_ms=315)
        paths = [self.base / key / "first-launch.json" for key in portable.CASES]
        paths[0].write_text(json.dumps(data))
        with self.assertRaisesRegex(ValueError, "Incomplete launch"):
            portable.audit(self.base)
        for path in paths:
            path.write_text(json.dumps(data))
        self.assertEqual(len(portable.audit(self.base)["first_launch"]), 3)
        for bad in (0, -1, 150, True, float("inf"), float("nan")):
            paths[-1].write_text(json.dumps(dict(data, picker_ms=bad)))
            with self.assertRaisesRegex(ValueError, "Invalid launch"):
                portable.audit(self.base)

    def test_must_really_test_a_read_only_tree(self):
        self.evidence()
        a, b = self.base / "readonly", self.base / "spaces"
        for name in ("before.json", "after.json"):
            (a / name).write_bytes((b / name).read_bytes())
        with self.assertRaisesRegex(ValueError, "read-only state"):
            portable.audit(self.base)


if __name__ == "__main__":
    unittest.main()
