"""Coverage of B05 selection and checks for accidentally omitted cases."""
import unittest

from editor import CASES, require_tests
import selection


class Editor(unittest.TestCase):
    def test_all_edit_workloads_selected(self):
        enabled = {"MIRELLE_UI_STRESS": "ui", "MIRELLE_UI_KEYS": "keyboard", "MIRELLE_PASTE_TEST": "paste"}
        skips = [rule.removeprefix("--skip=") for rule in selection.exclusions(enabled)]
        self.assertTrue(all(not any(k in name for k in skips) for name in CASES))
        self.assertIn("b05_standalone_field", skips)
        self.assertIn("b06_saved_result_window", skips)

    def test_missing_workload_or_wrong_button_state_fails(self):
        raw = "".join(f"test win::app::tests::ranges::{name} ... ok\n" for name in CASES)
        raw += "B05 seven updates, 7 action paints, 0 enabled-state mismatches\n"
        raw += "test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 51 filtered out; finished in 44.39s\n"
        require_tests(raw)
        for bad in (raw + raw, raw.replace(CASES[-1], CASES[-2]), raw.replace("0 enabled", "1 enabled"),
                    raw.replace("0 failed", "1 failed")):
            with self.assertRaises(ValueError):
                require_tests(bad)

