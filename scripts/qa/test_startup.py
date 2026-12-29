"""Synthetic B01 records. These tests never start Explorer or modify a package."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from startup import audit

HASH = "af" * 32


def evidence(root):
    def row(i, time):
        return dict(iteration=i, route="reader" if i % 2 else "tray-event",
                    reader_us=2000, tray_us=3000, picker_us=time)

    for index in range(12):
        boot = f"202601{index + 1:02d}093001"
        if index == 0:
            phase, name, rows = "Fresh", "fresh", [row(1, 2000000)]
        elif index == 11:
            phase, name = "Warm", "warm"
            rows = [row(0, 19000000)] + [row(i, 500000 if i <= 48 else 500001) for i in range(1, 51)]
        else:
            phase, name, rows = "Reboot", "boot-" + boot, [row(index, index * 100000 + 950000)]
        entry = dict(sha256=HASH.upper(), phase=phase, boot=boot)
        (root / f"{name}.json.started").write_text(json.dumps(entry))
        (root / f"{name}.json").write_text(json.dumps(dict(entry, trials=rows)))


class Launches(unittest.TestCase):
    def test_first_both_routes_all_reboots_nearest_rank_boundary(self):
        with TemporaryDirectory() as folder:
            root = Path(folder)
            evidence(root)
            result = audit(root, HASH)
            m = result["milestones"]["picker"]
            self.assertEqual(m["first_ms"], 2000)
            self.assertEqual(m["reboot_median_ms"], 1500)
            self.assertEqual(m["warm_ms"]["reader"]["n"], 25)
            self.assertEqual(m["warm_ms"]["all"]["p95"], 500)
            self.assertTrue(all(result[k] for k in ("first_pass", "reboot_pass", "warm_pass")))
            path = root / "warm.json"
            data = json.loads(path.read_text())
            data["trials"][48]["picker_us"] += 1
            path.write_text(json.dumps(data))
            self.assertFalse(audit(root, HASH)["warm_pass"])

    def test_truncation_extra_trial_wrong_package_routes_and_clocks(self):
        with TemporaryDirectory() as folder:
            root = Path(folder)
            evidence(root)
            with self.assertRaises(ValueError):
                audit(root, "ba"*32)
            path = root / "warm.json"
            data = json.loads(path.read_text())
            row = data["trials"][1]
            for invalid in [dict(row, route="tray-event"), dict(row, reader_us=4100),
                            dict(row, picker_us=True), dict(row, iteration=2), dict(row, path="unexpected")]:
                data["trials"][1] = invalid
                path.write_text(json.dumps(data))
                with self.assertRaises(ValueError):
                    audit(root, HASH)
            evidence(root)
            (root / "lost.json.started").write_text("{}")
            with self.assertRaises(ValueError):
                audit(root, HASH)
            (root / "lost.json.started").unlink()
            path.unlink()
            with self.assertRaises(ValueError):
                audit(root, HASH)

    def test_boot_reuse_and_unmatched_marker(self):
        with TemporaryDirectory() as folder:
            root = Path(folder)
            evidence(root)
            path = root / "fresh.json"
            data = json.loads(path.read_text())
            data["boot"] = json.loads(next(root.glob("boot-*.json")).read_text())["boot"]
            path.write_text(json.dumps(data))
            with self.assertRaises(ValueError):
                audit(root, HASH)
            del data["trials"]
            (root / "fresh.json.started").write_text(json.dumps(data))
            with self.assertRaises(ValueError):
                audit(root, HASH)


if __name__ == "__main__":
    unittest.main()

