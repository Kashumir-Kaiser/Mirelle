"""Receiver evidence for the disposable click-through test."""
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import hit_test as clicks


def line(kind, x, y):
    return (f"Button{kind} event, serial 1, synthetic NO, window 0x5, root 0x1, subw 0x0, "
            f"time 2, ({x},{y}), root:({x},{y}), state 0x0, button 1, same_screen YES\n")


def fixture():
    drawing = bytearray(384 * 384 * 4)
    for px, py in [(222, 218), (112, 342)]:
        for y in range(py-4, py+5):
            for x in range(px-4, px+5):
                drawing[(y*384+x)*4+3] = 255
    return drawing


class Clicks(unittest.TestCase):
    def test_probe_alpha_and_placement(self):
        art = fixture()
        for dpi in clicks.SCALES:
            (x, y, edge), probes = clicks.points(dpi, art)
            self.assertEqual(x, 800-y-edge)
            self.assertEqual(edge, 2*dpi)
            self.assertEqual(len(set(probes)), 8)
            self.assertEqual(probes[-2][1:], (111*dpi//96, 109*dpi//96))
        art[3] = 1
        with self.assertRaises(ValueError):
            clicks.points(96, art)
        with self.assertRaises(ValueError):
            clicks.points(96, fixture()[:-1])
        with self.assertRaises(ValueError):
            clicks.points(192, bytes(len(art)))

    def test_independent_target_receives_both_halves_of_each_click(self):
        message = line("Press", 12, 596) + line("Release", 12, 596)
        self.assertEqual(clicks.received(message), clicks.button_pair(12, 596))
        for bad in ("button 3", "synthetic YES", "root:unknown"):
            key = {"button 3": "button 1", "synthetic YES": "synthetic NO", "root:unknown": "root:(12,596)"}[bad]
            with self.assertRaises(ValueError):
                clicks.received(message.replace(key, bad))

    def test_missing_extra_and_misdirected_events_fail(self):
        with TemporaryDirectory() as tmp:
            path = Path(tmp)
            (path / "wine.log").touch()
            data = "stage,point,root_x,root_y,receiver_events,picker\n"
            log = ""
            books = [("book", 123, 705), ("stack", 68, 767)]
            gaps = [("upper-left", 12, 596), ("upper-right", 203, 596),
                    ("lower-left", 12, 787), ("lower-right", 203, 787),
                    ("left-gap", 60, 675), ("right-gap", 162, 675)]
            for stage, probes in [("before", books), ("visible", gaps + books), ("after", books)]:
                for name, x, y in probes:
                    picker = stage == "visible" and name in ("book", "stack")
                    data += f"{stage},{name},{x},{y},{0 if picker else 2},{int(picker)}\n"
                    if not picker:
                        log += line("Press", x, y) + line("Release", x, y)
            (path / "clicks.csv").write_text(data)
            receiver = path / "receiver.log"
            receiver.write_text(log)
            art = fixture()
            clicks.audit(path, 96, art)
            for bad in [log.split("\n", 1)[1], log + line("Press", 12, 596), log.replace("12,596", "13,596")]:
                receiver.write_text(bad)
                with self.assertRaises(ValueError):
                    clicks.audit(path, 96, art)
            receiver.write_text(log)
            (path / "clicks.csv").write_text(data.replace("0,1\n", "2,0\n"))
            with self.assertRaises(ValueError):
                clicks.audit(path, 96, art)

