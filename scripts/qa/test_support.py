"""The support walkthrough must reject private text, stale state and unsafe confirmations."""
from copy import deepcopy
import unittest

import support as qa


def report(saved=False, startup=()):
    steps = []
    base = list(startup)
    prefs = dict(code="PREFS", count=1)
    unreadable = [prefs, *base]
    failed = [*unreadable, prefs] if base else [dict(code="PREFS", count=2)]

    def log(step, focus, detail, codes, events=(), notice="none"):
        body = qa.serialize([dict(qa.HEADER, detailed=detail), *codes, *events])
        steps.append(dict(step=step, view="log", focus=focus, notice=notice, **qa.parse_snapshot(body, detail)))

    log("first launch", 148, False, base)
    log("unreadable preferences", 148, False, unreadable)
    log("opt in", 148, True, unreadable)
    for name, focus in [("failed preference save", 148), ("focus preview", 149), ("focus clear", 151)]:
        log(name, focus, True, failed, [qa.FAULT])
    steps.append(dict(step="safe default", view="confirm", focus=133))
    for name, focus in [("keep", 148), ("focus export", 150), ("cancel export", 150)]:
        log(name, focus, True, failed, [qa.FAULT])
    log("save attempt", 150, True, failed, [qa.FAULT], "saved" if saved else "unavailable")
    log("opt out", 148, False, failed)
    log("opt back in", 148, True, failed)
    steps.append(dict(step="clear again", view="confirm", focus=133))
    steps.append(dict(step="select clear", view="confirm", focus=105))
    log("confirmed clear", 151, True, [], notice="cleared")
    log("reopen", 148, True, [])
    log("relaunch", 148, False, base)
    return dict(steps=steps, export="exact" if saved else "refused", exe_sha256="a"*64,
                zip_sha256="b"*64, probe_sha256="c"*64)


class Diagnostics(unittest.TestCase):
    def test_preview_contains_only_exact_permitted_rows(self):
        off = qa.serialize([qa.HEADER])
        on = qa.serialize([dict(qa.HEADER, detailed=True)])
        event = qa.serialize([qa.FAULT])
        self.assertEqual(qa.parse_snapshot(off, False)["events"], [])
        self.assertEqual(qa.parse_snapshot(on + event, True)["events"], [qa.FAULT])
        for corrupt in (on[:-1], on + event + event, on.replace("true", "1"), on + "[]\n",
                        on.replace('"v":1', '"v":1,"v":1'), on + qa.serialize([dict(qa.FAULT, seq=True)]),
                        on + qa.serialize([dict(code="PREFS", count=True)]),
                        on + qa.serialize([dict(code="PREFS", count=1, filename="private.pdf")]),
                        on + qa.serialize([dict(code="ART", count=1)]),
                        on + qa.serialize([dict(qa.FAULT, op=qa.CANARY)])):
            with self.subTest(body=corrupt), self.assertRaises(ValueError):
                qa.parse_snapshot(corrupt, True)
        with self.assertRaises(ValueError):
            qa.parse_snapshot(off + event, False)

    def test_refusal_is_separate_from_a_completed_export(self):
        for saved in (False, True):
            for startup in ([], [dict(code="NOT_LOCAL", count=1)]):
                result = report(saved, startup)
                actual = qa.audit(result, result["steps"])
                self.assertEqual(actual["observations"], 18)
                self.assertEqual(actual["export"], "exact" if saved else "refused")
                with self.assertRaises(ValueError):
                    qa.audit(dict(result, export="refused" if saved else "exact"), result["steps"])

    def test_cancel_focus_opt_out_clear_and_relaunch_cannot_be_skipped(self):
        result = report()
        for index, change in [(6, dict(focus=105)), (7, dict(events=[])), (9, dict(codes=[])),
                              (11, dict(events=[qa.FAULT])), (12, dict(events=[qa.FAULT])),
                              (15, dict(detail=False)), (16, dict(codes=[dict(code="PREFS", count=1)])),
                              (17, dict(detail=True))]:
            bad = deepcopy(result)
            bad["steps"][index].update(change)
            with self.subTest(index=index), self.assertRaises(ValueError):
                qa.audit(bad, bad["steps"])
        with self.assertRaises(ValueError):
            qa.audit(result, result["steps"][:-1])
        with self.assertRaises(ValueError):
            qa.audit(dict(result, steps=result["steps"][:-1]), result["steps"][:-1])

    def test_unsupported_stream_checks_cannot_count_as_a_save(self):
        result = report()
        result["steps"][10]["notice"] = "streams"
        self.assertEqual(qa.audit(result, result["steps"])["export"], "refused")
        with self.assertRaises(ValueError):
            qa.audit(dict(result, export="exact"), result["steps"])


if __name__ == "__main__":
    unittest.main()
