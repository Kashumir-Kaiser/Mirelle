"""Missing measurement settings must never produce a passing no-op."""
from pathlib import Path
import re
import unittest

import selection


class MeasurementSelection(unittest.TestCase):
    def test_every_benchmark_requires_an_output_even_on_a_shared_test_binary(self):
        root = Path(__file__).resolve().parents[2] / "crates/desktop/src/win"
        cases = {}
        functions = []
        for path in root.rglob("*.rs"):
            text = path.read_text(encoding="utf-8")
            functions.extend(re.findall(r"\bfn (\w+)\(", text))
            for call in re.finditer(r'crate::win::measurement_output\("(MIRELLE_[A-Z_]+)"\)', text):
                before = text[:call.start()]
                name = re.findall(r"\bfn (\w+)\(", before)[-1]
                self.assertIn("#[ignore", before.rsplit("#[test]", 1)[-1])
                self.assertNotIn(call[1], cases)
                cases[call[1]] = name
        self.assertTrue(cases)
        self.assertEqual(cases, selection.OUTPUTS)
        for case in cases.values():
            self.assertEqual([fn for fn in functions if case in fn], [case])

    def test_only_configured_measurements_are_enabled(self):
        required = set(selection.OUTPUTS)
        blocked = {"--skip=" + case for case in selection.OUTPUTS.values()}
        self.assertEqual(set(selection.exclusions({})), blocked)
        self.assertEqual(set(selection.exclusions({key: "" for key in required})), blocked)
        self.assertEqual(selection.exclusions({key: "folder" for key in required}), [])
        for key in required:
            selected = {"MIRELLE_UI_CAPTURES": "pictures", key: "folder"}
            self.assertEqual(set(selection.exclusions(selected)), blocked - {"--skip=" + selection.OUTPUTS[key]})

