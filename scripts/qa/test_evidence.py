"""Exercises evidence handling independently of the product code."""
from io import BytesIO
import csv
import json
from pathlib import Path
import re
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest

import cases
import counters
import desktop
import energy
import idle_suite
import lab_trace
import line_coverage
import network
import paired
import summarize


class Qualification(unittest.TestCase):
    def test_matched_diagnostic_batches_check_every_mode_and_event(self):
        rows = []
        for session in range(1, 4):
            seed = 40 + session
            for pair in range(101):
                seed = (seed * 6364136223846793005 + 1) % (2 ** 64)
                for order in (0, 1):
                    detail = order ^ (seed >> 63)
                    rows.append(dict(session=session, pair=pair, order=order, detail=detail, events=detail * 42,
                                     begin_us=1200, progress_us=1000 + 10 * detail, cancel_us=900, restore_us=4000))
        result = summarize.diagnostics(rows)
        self.assertEqual(result["measured_pairs"], 300)
        self.assertEqual(result["sessions"][0]["timings"]["cancel_ms"]["on"]["p95"], .9)
        for broken in (rows[:-1], rows[::-1], [dict(rows[0], events=4)] + rows[1:],
                       [dict(rows[0], detail=1 - rows[0]["detail"])] + rows[1:],
                       [dict(rows[0], cancel_us=0)] + rows[1:]):
            with self.assertRaises(ValueError):
                summarize.diagnostics(broken)

    def test_five_build_sessions_reject_missing_windows_and_mixed_trials(self):
        rows = [dict(iteration=n, rank=rank, build=build,
                     route="none" if build == "bare" else ("reader" if n % 2 else "tray-event"),
                     window_us=220000, picker_us="" if build == "bare" else 410000,
                     tray="0" if build == "bare" else "1", modules=41, wic="0")
                for n, rank, build in summarize.build_order(2)]
        result = summarize.profile_session(rows, 2, True)
        self.assertNotIn("picker_ms", result["bare"])
        self.assertEqual(result["release"]["window_ms"]["n"], 50)
        self.assertEqual(result["release-small"]["picker_ms"]["p95"], 410.)
        self.assertEqual(result["still"]["after_visible_ms"]["median"], 190.)
        self.assertEqual(result["release-plain"]["picker_ms_vs_baseline"]["median_percent"], 0.)
        recorded = [dict(row, quit_us=1000 * i) for i, row in enumerate(rows)]
        details = [dict(r, spawn_us=50_000, activate_us="" if r["build"] == "bare" else 225000,
                        dismiss_us="" if r["build"] == "bare" else 12200) for r in recorded]
        phases = summarize.profile_session(details, 2, True)
        self.assertEqual(phases["bare"]["warm_phases"]["spawn_to_visible_ms"]["p95"], 170)
        self.assertNotIn("action_to_picker_ms", phases["bare"]["warm_phases"])
        self.assertEqual(phases["release"]["warm_phases"]["action_to_picker_ms"]["median"], 185)
        for key, value, build in [("spawn_us", 220001, "bare"), ("activate_us", 0, "bare"),
                                  ("activate_us", 219999, "still"), ("dismiss_us", "", "release")]:
            bad = [dict(r, **{key: value}) if r["build"] == build else r for r in details]
            with self.assertRaises(ValueError):
                summarize.profile_session(bad, 2, True)
        current = summarize.profile_session(recorded, 2, True)
        for name, entry in current.items():
            self.assertEqual(entry["quit_ms"]["max"], max(i for i, r in enumerate(rows) if r["build"] == name))
        self.assertIsNone(summarize.quit_times(rows))
        for value in ["", "-1", "10000000", "1.5", None]:
            with self.assertRaises(ValueError):
                summarize.quit_times([dict(recorded[0], quit_us=value)] + recorded[1:])
        with self.assertRaises(ValueError):
            summarize.quit_times(rows[:1] + recorded[1:])
        with self.assertRaisesRegex(ValueError, "Wrong order"):
            summarize.profile_session(rows, 3, True)
        for broken in [rows[1:], rows[:-1] + [rows[-2]], [dict(rows[0], modules=0)] + rows[1:],
                       [dict(r, tray="0") for r in rows], [dict(r, picker_us=1) for r in rows]]:
            with self.assertRaises(ValueError):
                summarize.profile_session(broken, 2, True)

    def test_paste_requires_complete_valid_timings(self):
        rows = [dict(iteration=i, spans=1000, paste_us=50, settled_us=120 if i else 6000, undo_us=110)
                for i in range(101)]
        result = summarize.paste(rows)
        self.assertEqual(result["total_ms"]["max"], 0.12)
        self.assertEqual(result["dispatch_ms"]["n"], 100)
        for bad in [rows[:-1], [rows[1]] + rows[1:], rows[:-1] + [dict(rows[-1], paste_us=121)],
                    rows[:-1] + [dict(rows[-1], undo_us=0)]]:
            with self.assertRaises(ValueError):
                summarize.paste(bad)

    def test_paste_undo_and_full_replacement_clocks_are_independent(self):
        steps = dict(thread_100ns=1234, pre_layout_us=3, layout_us=15,
                     widgets_us=20, paint_us=30, remaining_us=2)
        undo = {"undo_" + k: v for k, v in steps.items()}
        undo.update(undo_paint_us=10, undo_thread_100ns=5678)
        rows = [dict(iteration=i, spans=1000, paste_us=50, settled_us=120,
                     undo_us=110, undo_control_us=60, **steps, **undo) for i in range(101)]
        report = summarize.paste(rows)
        self.assertEqual(report["paint_ms"]["max"], .030)
        self.assertEqual(report["undo_paint_ms"]["max"], .010)
        self.assertEqual(report["thread_cpu_ms"]["median"], .1234)
        self.assertEqual(report["undo_thread_cpu_ms"]["median"], .5678)
        for change in (dict(undo_control_us=61), dict(undo_pre_layout_us=-1),
                       dict(thread_100ns=None), dict(undo_thread_100ns=""), dict(remaining_us=0)):
            with self.assertRaises(ValueError):
                summarize.paste(rows[:-1] + [dict(rows[-1], **change)])
        for key in ("thread_100ns", "undo_thread_100ns"):
            with self.assertRaises(ValueError):
                summarize.paste([rows[0]] + [dict(r, **{key: 0}) for r in rows[1:]])
        events = {"invalid": [dict(iteration="1", microseconds="120")]}
        row = dict(case="invalid", iteration="1", set_text_us=50, dispatch_us=70, **steps)
        self.assertEqual(summarize.edit_phases(events, [row])["invalid"]["widgets"]["max"], .020)
        for change in (dict(set_text_us=49), dict(layout_us=14), dict(thread_100ns=0),
                       dict(remaining_us=None), dict(widgets_us=-1, paint_us=51)):
            with self.assertRaises(ValueError):
                summarize.edit_phases(events, [dict(row, **change)])

    def test_queue_phases_subdivide_the_remainder_and_use_the_correct_action(self):
        # The old 110.588 ms replacement did not record the four tail fields.
        # Exercise that exact total with an artificial split of the 66.438 ms.
        recorded = dict(thread_100ns=300000, pre_layout_us=336, layout_us=2054,
                        widgets_us=712, paint_us=4947, remaining_us=66438)
        phases = dict(poll_us=134, message_us=500, event_us=65800, overhead_us=4)
        move = dict(case="move", iteration="1", control_us=36101, dispatch_us=74487, **recorded, **phases)
        action = {"move": [dict(iteration="1", microseconds="110588")]}
        report = summarize.edit_phases(action, [move])["move"]
        self.assertEqual(report["remaining"]["max"], 66.438)
        self.assertEqual(report["event"]["max"], 65.8)
        for change in (dict(poll_us=None), dict(event_us=-1), dict(overhead_us=5), dict(message_us="")):
            with self.assertRaises(ValueError):
                summarize.edit_phases(action, [dict(move, **change)])
        undo = {"undo_" + k: v for k, v in {**recorded, **phases}.items()}
        samples = [dict(iteration=i, spans=1000, paste_us=36101, settled_us=110588, undo_us=76000,
                        undo_control_us=1513, **recorded, **phases, **undo) for i in range(101)]
        self.assertEqual(summarize.paste(samples)["undo_message_ms"]["max"], .5)
        for key in ("undo_event_us", "message_us"):
            broken = [dict(row) for row in samples]
            del broken[0][key]
            with self.assertRaises(ValueError):
                summarize.paste(broken)

    def test_move_timings_must_match_the_specific_row_action(self):
        events = {"move": [dict(iteration="7", microseconds="150")],
                  "valid": [dict(iteration="7", microseconds="120")]}
        edit = dict(case="valid", iteration="7", control_us=50, dispatch_us=70,
                    thread_100ns=1234, pre_layout_us=3, layout_us=15,
                    widgets_us=20, paint_us=30, remaining_us=2)
        move = dict(edit, case="move", control_us=80)
        result = summarize.edit_phases(events, [move, edit])
        self.assertEqual(result["move"]["control"]["max"], .080)
        self.assertEqual(result["valid"]["set_text"]["max"], .050)
        for rows in ([edit], [move], [move, move, edit], [dict(move, control_us=50), edit],
                     [dict(move, iteration="8"), edit], [dict(move, paint_us=31), edit],
                     [dict(move, set_text_us=80), edit]):
            with self.assertRaises(ValueError):
                summarize.edit_phases(events, rows)

    def test_current_desktop_run_requires_all_queue_clocks(self):
        fields = dict.fromkeys(summarize.AFTER_PAINT, 1)
        clips = {k + "_ms": 1 for k in fields}
        edits = {action: fields.copy() for action in ("move", "valid", "invalid")}
        data = dict(ui=dict(edit_ms=edits), keyboard={"1": {"comma": clips.copy()}},
                    paste={**clips, **{"undo_" + k: v for k, v in clips.items()}})
        desktop.edit_clocks(data, False)
        for item, field in ((edits["move"], "poll"), (edits["invalid"], "event"),
                            (data["keyboard"]["1"]["comma"], "message_ms"),
                            (data["paste"], "undo_overhead_ms"), (data["paste"], "poll_ms")):
            value = item.pop(field)
            with self.assertRaises(ValueError):
                desktop.edit_clocks(data, False)
            item[field] = value
        del data["paste"]
        desktop.edit_clocks(data, True)

    def test_requested_screens_and_trials_are_required(self):
        from PIL import Image
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            first = root / "controls"
            first.mkdir()
            with self.assertRaises(FileNotFoundError):
                desktop.audit(root, False, False, False)
            screen = Image.new("RGB", (160, 100))
            screen.putpixel((13, 53), (240, 220, 185))
            for name in (*desktop.CAPTURES, "15-drop"):
                screen.save(first / f"{name}.png")
            self.assertEqual(len(desktop.audit(root, False, False, False)["captures"]), 20)
            with self.assertRaises(FileNotFoundError):
                desktop.audit(root, False, True, False)
            with self.assertRaises(FileNotFoundError):
                desktop.audit(root, False, False, True)
            Image.new("RGB", screen.size).save(first / "15-drop.png")
            with self.assertRaisesRegex(ValueError, "Blank"):
                desktop.audit(root, False, True, False)

    def test_drawing_comparison_requires_complete_pairs_at_every_scale(self):
        rows = [dict(side=side, iteration=i, frame=n, first=str((n + i) % 2),
                     full_ns=120 if i else 1, strips_ns=90 if i else 99)
                for side in [192, 240, 288, 336, 384] for i in range(31) for n in range(19)]
        result = summarize.renderer(rows)
        self.assertEqual(set(result), {"192", "240", "288", "336", "384"})
        for item in result.values():
            self.assertEqual(item["full_ns"]["n"], 570)
            self.assertEqual(item["strips_ns"]["max"], 90)
            self.assertEqual(item["paired"]["ci95_percent"], [-25., -25.])
        for bad in (rows[1:], rows[:-1] + [rows[-2]], [dict(rows[0], full_ns=0)] + rows[1:],
                    [dict(r, first="1") for r in rows]):
            with self.assertRaises(ValueError):
                summarize.renderer(bad)

    def test_location_percentiles_keep_the_slow_crop_and_exclude_warmup(self):
        rows = [dict(x=x, y=y, iteration=i, window_us=250000)
                for i, (_, x, y) in enumerate(paired.order(1, 180)) if i]
        slow = [r for r in rows if (r["x"], r["y"]) == (5, 3721)]
        for row in slow[:2]:
            row["window_us"] = 278123
        result = paired.by_position(rows)
        self.assertEqual(len(result), 6)
        self.assertEqual(result["5,3721"]["n"], 30)
        self.assertEqual(result["5,3721"]["p95"], 278.123)
        self.assertEqual(result["5,3721"]["over_250"], 2)
        self.assertEqual(result["0,0"]["over_250"], 0)
        for changed in (rows[:119], rows + slow[:2], [dict(rows[0], iteration=0), *rows[1:]]):
            with self.assertRaises(ValueError):
                paired.by_position(changed)

    def test_crop_positions_and_surface_bytes_are_checked_independently(self):
        sizes = {(1372, 1872): 371_712, (0, 0): 269_568, (2744, 3744): 248_832,
                 (1301, 1999): 371_712, (5, 3721): 299_520, (2719, 19): 307_200}
        with TemporaryDirectory() as directory:
            root = Path(directory)
            schedule = list(paired.order(1, 6))
            self.assertEqual(schedule[0], ("window", 1372, 1872))
            self.assertEqual(set(p[1:] for p in schedule[1:]), set(sizes))
            order = root / "order.txt"
            order.write_text("".join(f"{name} {x} {y}\n" for name, x, y in schedule))
            path = root / "paired.csv"
            header = "iteration,x,y,first,full_us,window_us,full_surface_bytes,window_surface_bytes,pair_bytes\n"
            rows = [f"{i},{x},{y},{name},4000,{1200 if i else 5000},36000000,{sizes[x,y]},524288\n"
                    for i, (name, x, y) in enumerate(schedule)]
            path.write_text(header + "".join(rows))
            result = paired.session_result(root, 1, 6)
            self.assertNotIn("by_position", result)
            self.assertEqual(result["window_ms"]["max"], 1.2)
            self.assertEqual(result["window_change"]["n"], 6)
            self.assertEqual(result["max_window_surface_bytes"], 371_712)
            self.assertNotIn("decoder_threads", result)
            new_header = header.strip() + ",window_threads\n"
            stamped = [row.strip() + f",{1 + i % 2}\n" for i, row in enumerate(rows)]
            path.write_text(new_header + "".join(stamped))
            measured = paired.session_result(root, 1, 6)
            self.assertEqual(measured.pop("decoder_threads"), {"warmup": 1, "single": 3, "two": 3})
            self.assertEqual(result, measured)
            for bad in ["", "0", "3", "2,1", "two"]:
                path.write_text(new_header + rows[0].strip() + f",{bad}\n" + "".join(stamped[1:]))
                with self.assertRaises(ValueError):
                    paired.session_result(root, 1, 6)
            path.write_text(header + "".join(stamped))
            with self.assertRaises(ValueError):
                paired.session_result(root, 1, 6)
            for bad in [rows[:-1], [rows[0]] + rows, rows[::-1],
                        [rows[0].replace("371712", "371711"), *rows[1:]],
                        [rows[0].replace("4000", "0"), *rows[1:]],
                        [rows[0].replace("524288", "262144"), *rows[1:]]]:
                with self.assertRaises(ValueError):
                    path.write_text(header + "".join(bad))
                    paired.session_result(root, 1, 6)
            path.write_text(header + "".join(rows))
            order.write_text(order.read_text().replace("window", "full", 1))
            with self.assertRaises(ValueError):
                paired.session_result(root, 1, 6)

    def test_retained_renderer_pairs_require_same_pixels_and_complete_paths(self):
        frames = (0, 1, 2, 0, *range(3, 17), 0)
        rows = [{"side": side, "iteration": i, "from": a, "to": b, "pixels": 20 + b,
                 "full_first": ("true", "false")[i % 2], "full_ns": 100, "region_ns": 10 if i else 300}
                for side in (192, 240, 288, 336, 384, 480) for i in range(31)
                for a, b in zip(frames, frames[1:])]
        result = summarize.retained_renderer(rows)
        self.assertEqual(len(result), 6)
        for item in result.values():
            self.assertEqual(item["paired"]["n"], 540)
            self.assertEqual(item["full_first"], 270)
            self.assertEqual(item["region_ns"]["max"], 10)
            self.assertEqual(item["paired"]["ci95_percent"], [-90., -90.])
            self.assertEqual(item["pixels"]["max"], 36)
        for bad in (rows[1:], rows[:-1] + [rows[-2]], [dict(rows[0], pixels=999_999)] + rows[1:],
                    [dict(rows[0], pixels=19)] + rows[1:], [dict(rows[0], region_ns=0)] + rows[1:],
                    [dict(r, full_first="false") for r in rows]):
            with self.assertRaises(ValueError):
                summarize.retained_renderer(bad)

    def test_local_pair_exemption_requires_verified_unix_family(self):
        raw = ("3 socketpair(AF_UNIX, SOCK_SEQPACKET|SOCK_CLOEXEC, 0, [...]) = 0\n"
               "3 recvfrom(8<UNIX:[123]>,  <unfinished ...>\n"
               "  calls    errors syscall\n--------- --------- ----------------\n"
               "      1           socketpair\n      1           recvfrom\n"
               "      1           execve\n--------- --------- ----------------\n      3 total\n")
        for text in [raw, raw.replace("UNIX:[", "UNIX-SEQPACKET:[")]:
            calls, local = network.classify(text)
            self.assertEqual(set(calls), {"execve"})
            self.assertEqual(local, {"socketpair": 1, "recvfrom": 1})
        for bad in (raw.replace("AF_UNIX", "AF_INET"), raw.replace("<UNIX", "<UDP"),
                    raw.replace("8<UNIX:[123]>", "8")):
            with self.assertRaisesRegex(ValueError, "handshake"):
                network.classify(bad)
        remote = raw.replace("AF_UNIX", "AF_INET6").replace("<UNIX", "<UDPv6")
        calls, local = network.classify(remote)
        self.assertFalse(local)
        self.assertIn("recvfrom", calls)

    def test_network_counters_require_complete_trace_and_descendants(self):
        raw = ("    calls    errors syscall\n--------- --------- ----------------\n"
               "        1         1 socket\n       21           execve\n"
               "--------- --------- ----------------\n       22         1 total\n")
        self.assertEqual(network.counts(raw), {"execve": {"calls": 21, "errors": 0},
                                                "socket": {"calls": 1, "errors": 1}})
        for modified in ["", raw.replace("22 ", "21 "), raw.split("total")[0],
                         raw.replace("execve", "other"), raw + "1 socket\n",
                         raw.replace("1 socket", "2 socket")]:
            with self.assertRaises(ValueError):
                network.counts(modified)

    def test_portable_coverage_preserves_the_denominator(self):
        rows = [{"filename": f"crates/{name}/src/{file}",
                 "summary": {"lines": {"count": 100, "covered": 95}}}
                for name, required in line_coverage.REQUIRED.items() for file in required]
        export = {"type": "llvm.coverage.json.export", "data": [{"files": rows}]}
        self.assertTrue(line_coverage.coverage(export)["core"]["meets_floor"])
        for source in rows:
            missing = dict(export, data=[{"files": [row for row in rows if row is not source]}])
            with self.subTest(missing=source["filename"]), self.assertRaisesRegex(ValueError, "Incomplete"):
                line_coverage.coverage(missing)
        rows[0]["summary"]["lines"] = {"count": 2000, "covered": 1899}
        self.assertFalse(line_coverage.coverage(export)["core"]["meets_floor"])
        baseline = line_coverage.coverage(export)
        # The result must not be boosted by assertions or helper code,
        # regardless of whether the LLVM version includes those files.
        for file in ("core/src/tests.rs", "wire/src/tests.rs", "broker/src/testing.rs",
                     "desktop/src/palette_tests.rs", "worker/src/image/raster/sampling.rs"):
            rows.append({"filename": "crates/" + file, "summary": {"lines": {"count": 5000, "covered": 5000}}})
            self.assertEqual(line_coverage.coverage(export), baseline)
            rows.pop()
        rows.append(rows[0])
        with self.assertRaises(ValueError):
            line_coverage.coverage(export)
        rows.pop()
        rows.pop()
        with self.assertRaises(ValueError):
            line_coverage.coverage(export)

    def test_cases_correspond_to_the_plan(self):
        records = cases.records()
        self.assertEqual(len(records), 117)
        self.assertEqual(len({row["id"] for row in records}), 117)
        for row in records:
            self.assertIn(row["status"], cases.STATES)
            self.assertGreater(len(row["observation"]), 25)
            self.assertTrue((cases.ROOT / row["plan"]).is_file())
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            cases.index([("I01", 0), ("I01", 1)])

    def test_installed_automation_uses_the_same_ids_and_dialog_titles(self):
        src = cases.ROOT / "crates" / "desktop" / "src"
        panel = (src / "panel.rs").read_text(encoding="utf-8").split("pub enum Id {", 1)[1].split("}", 1)[0]
        expected = {}
        value = 0
        for field in panel.split(","):
            if field.strip():
                name, _, start = field.strip().partition(" = ")
                value = int(start) if start else value + 1
                expected[name] = value
        harness = cases.ROOT / "scripts" / "qa"
        script = "\n".join((harness / name).read_text(encoding="utf-8")
                           for name in ("packet.ps1", "resident.ps1"))
        block = script.split("$ids = @{", 1)[1].split("}", 1)[0]
        ids = [(k, int(v)) for k, v in re.findall(r"(\w+) = (\d+)", block)]
        references = set(re.findall(
            r"(?:Get-Mirelle(?:Field|Rows|Value)|Set-MirelleField|Invoke-MirelleButton) '(\w+)'", script))
        self.assertGreater(len(references), 16)
        self.assertFalse(references - dict(ids).keys())
        self.assertEqual(len({value for _, value in ids}), len(ids))
        self.assertEqual(len(dict(ids)), len(ids))
        for key, number in ids:
            self.assertEqual(expected[key], number, f"Update the installed test for {key}")
        dialogs = (src / "win" / "dialogs.rs").read_text(encoding="utf-8")
        titles = re.findall(r"\$(?:picker|save|folder) = '([^']+)'", script)
        self.assertEqual(len(titles), 3)
        for title in titles:
            self.assertIn(f'SetTitle(w!("{title}"))', dialogs)
        classes = (src / "win" / "mod.rs").read_text(encoding="utf-8")
        for target in ["Mirelle.Paper.v1", "Mirelle.Archivist.v1"]:
            self.assertIn(target, classes)
            self.assertIn(target, script)
        screens = (src / "win" / "app" / "screens.rs").read_text(encoding="utf-8")
        confirmations = re.findall(r"Confirm-MirelleLabChoice '([^']+)'", script)
        self.assertEqual(len(confirmations), 2)
        for caption in confirmations:
            self.assertIn(f'"{caption}"', screens)


class Measurement(unittest.TestCase):
    def test_key_range_order_and_totals(self):
        rows = [dict(spans=spans, characters=n + extra, key=key, iteration=i,
                     control_us=101, dispatch_us=241, total_us=342)
                for spans, n in zip([1, 10, 100, 500, 1000], [1, 20, 291, 1891, 3892])
                for i in range(1, 101) for key, extra in [("comma", 1), ("backspace", 0)]]
        result = summarize.keyboard(rows)
        self.assertEqual(result["1000"]["comma"]["total_ms"]["p95"], .342)
        timed = [dict(row, thread_100ns=1000) for row in rows]
        breakdown = [dict(row, pre_layout_us=100, layout_us=61, widgets_us=54, paint_us=22, remaining_us=4)
                     for row in timed]
        self.assertEqual(summarize.keyboard(breakdown)["10"]["backspace"]["layout_ms"]["p95"], .061)
        queue = [dict(row, poll_us=1, message_us=0, event_us=2, overhead_us=1) for row in breakdown]
        self.assertEqual(summarize.keyboard(queue)["10"]["backspace"]["event_ms"]["p95"], .002)
        for bad in (dict(poll_us=None), dict(overhead_us=-1, message_us=2), dict(event_us=3)):
            with self.assertRaises(ValueError):
                summarize.keyboard(queue[:-1] + [dict(queue[-1], **bad)])
        with self.assertRaises(ValueError):
            summarize.keyboard(queue[:-1] + breakdown[-1:])
        for bad in (dict(remaining_us=-1, layout_us=66), dict(paint_us=23), dict(widgets_us=None)):
            with self.assertRaises(ValueError):
                summarize.keyboard(breakdown[:-1] + [dict(breakdown[-1], **bad)])
        with self.assertRaises(ValueError):
            summarize.keyboard(breakdown[0:1] + timed[1:])
        timed[198].update(total_us=137949, dispatch_us=137848, thread_100ns=35500)
        report = summarize.keyboard(timed)["1"]["comma"]
        self.assertEqual(report["thread_cpu_ms"]["max"], 3.55)
        self.assertEqual(report["stalls"][0]["total_ms"], 137.949)
        self.assertEqual(report["stalls"][0]["iteration"], 100)
        for broken in [timed[:-1] + rows[-1:], [dict(r, thread_100ns=0) for r in rows],
                       [dict(timed[0], thread_100ns=-1)] + timed[1:]]:
            with self.assertRaises(ValueError):
                summarize.keyboard(broken)
        for changes in (dict(characters=3888), dict(iteration=99), dict(key="comma"),
                        dict(spans=100), dict(total_us=343), dict(control_us=-1)):
            with self.assertRaises(ValueError):
                summarize.keyboard(rows[:-1] + [{**rows[-1], **changes}])

    def test_installed_endurance_requires_exact_schedule_and_settled_process(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            end = root / "end.json"
            trace = root / "resident.csv"
            header = ("slot,interval_s,operation,start_ms,finish_ms,sampled_ms,cpu_ticks,handles,"
                      "threads,working_set,private_bytes,qpdf_loaded,system_wic_loaded,files\n")
            for seconds in [30, 600]:
                lines = []
                for n in range(48):
                    due = n * seconds * 1000
                    name, files = [("merge", 1), ("images", 2), ("split", 3), ("cancel", 0)][n % 4]
                    lines.append(f"{n},{seconds},{name},{due},{due+500},{due+seconds*1000-1300},"
                                 f"{n*10},20,2,50000,40000,0,1,{files}\n")
                trace.write_text(header + "".join(lines))
                data = dict(complete=True, slots=48, interval_s=seconds, elapsed_ms=48000*seconds)
                end.write_text(json.dumps(data), encoding="utf-8-sig")
                result = summarize.report(root)
                self.assertEqual(result["eight_hour_schedule"], seconds == 600)
                self.assertEqual(result["settled"]["threads"]["n"], 48)
                self.assertEqual(result["delta"]["handles"], 0)
                self.assertTrue(result["system_wic_observed"])
                end.write_text(json.dumps({**data, "elapsed_ms": data["elapsed_ms"] - 5000}))
                with self.assertRaisesRegex(ValueError, "hold"):
                    summarize.report(root)
                end.write_text(json.dumps(data))
                for bad in ["", lines[1], lines[0].replace("merge", "split"),
                            lines[0].replace(",0,500,", ",3050,500,"),
                            lines[0].replace("40000,0,1", "40000,1,1"),
                            lines[0].replace(",20,2,", ",20,0,")]:
                    trace.write_text(header + bad + "".join(lines[1:]))
                    with self.assertRaises(ValueError):
                        summarize.report(root)

    def power_rows(self):
        with TemporaryDirectory() as directory:
            path = Path(directory) / "power.csv"
            energy.template(path)
            with self.assertRaises(FileExistsError):
                energy.template(path)
            with path.open(newline="") as source:
                rows = list(csv.DictReader(source))
            with self.assertRaises(ValueError):
                energy.analyze(rows)
        for i, row in enumerate(rows):
            extra = row["condition"] == "reading"
            row.update(reading_id=f"R{i}", conditions_id="lab1", meter_id="lab-meter",
                       matched="yes", on_battery="yes", seconds="1800", discharged_wh="4.2" if extra else "4",
                       resolution_wh=".001", error_bound_wh=".002", drift_bound_w=".01", system_cpu_s="15",
                       system_wakeups="1234", app_cpu_s=".04" if extra else "0", app_wakeups="0",
                       periodic_app_events="0", workers="0")
        return rows

    def test_paired_power_respects_treatment_order_drift_and_resolution(self):
        rows = self.power_rows()
        results = energy.analyze(rows)
        resident = results["resident"]
        self.assertAlmostEqual(resident["mean_delta_w"], .4)
        self.assertAlmostEqual(resident["with_meter_and_drift_w"][0], .382)
        self.assertEqual(resident["power_screen"], "investigate added drain")
        self.assertAlmostEqual(results["motion"]["mean_delta_w"], 0)
        self.assertTrue(results["motion"]["power_screen"].startswith("upper estimate"))
        next(row for row in rows if row["condition"] == "reading")["discharged_wh"] = "4"
        self.assertEqual(energy.analyze(rows)["resident"]["power_screen"], "inconclusive drain")
        rows[-1].update(resolution_wh=".12", error_bound_wh=".12")
        self.assertEqual(energy.analyze(rows)["motion"]["power_screen"], "inconclusive meter resolution")
        rows[-1]["periodic_app_events"] = "1"
        self.assertEqual(energy.analyze(rows)["motion"]["power_screen"], "investigate persistent activity")

    def test_incomplete_or_mismatched_power_data_cannot_qualify(self):
        rows = self.power_rows()
        for bad in [rows[:-1], rows[1:] + [rows[0]]]:
            with self.assertRaises(ValueError):
                energy.analyze(bad)
        for changes in [dict(reading_id="R0"), dict(seconds="1900"), dict(seconds="1799"),
                        dict(on_battery="no"), dict(matched="no"), dict(meter_id="other"),
                        dict(system_cpu_s="nan"), dict(discharged_wh="0"), dict(resolution_wh="3")]:
            with self.assertRaises(ValueError):
                energy.analyze(rows[:2] + [{**rows[2], **changes}] + rows[3:])

    def test_idle_duration_begins_with_the_first_counter_read_and_does_not_drift(self):
        from unittest.mock import patch
        now = 0.0
        delays = iter([.01080, .025, .010, .00057])

        def advance(seconds):
            nonlocal now
            now += seconds

        def snapshot(process, start):
            advance(next(delays))
            return dict(threads=2, rss=5000, handles_or_fds=4, children=0, reads=3, writes=4,
                        cpu_s=.3, seconds=round(now - start, 5))

        with TemporaryDirectory() as directory, patch.object(counters, "WIN", None), (
                patch.object(counters.psutil, "Process")), patch.object(counters, "snapshot", snapshot), (
                patch.object(counters, "monotonic", lambda: now)), patch.object(counters, "sleep", advance), (
                patch("builtins.print")):
            folder = Path(directory) / "idle"
            counters.idle(1, folder, duration=3, warm=60)
            rows = summarize.table(folder / "idle.csv")
            self.assertEqual([float(r["seconds"]) for r in rows], [.0108, 1.0358, 2.0208, 3.01137])
            self.assertAlmostEqual(summarize.idle(folder)["duration_s"], 3.00057)
            self.assertAlmostEqual(now, 63.01137)
            self.assertEqual([r["scheduled_s"] for r in rows], ["0", "1", "2", "3"])
            for index, delta in ((1, dict(scheduled_s="2")), (2, dict(seconds=1.99)),
                                 (3, dict(seconds=3.01079))):
                changed = rows.copy()
                changed[index] = dict(changed[index], **delta)
                with self.assertRaises(ValueError):
                    counters.idle_record(changed, lane="Wine/Linux", os_build="synthetic",
                                         mode="visible", scale=100, warm_s=60)

    def test_idle_budgets_require_complete_native_evidence(self):
        row = dict(threads=2, rss=50 * counters.MIB, handles_or_fds=22, children=0, reads=5, writes=2,
                   cpu_s=0, private_ws=16 * counters.MIB, private_commit=32 * counters.MIB, gdi=8, user=2)
        rows = [dict(row, seconds=i) for i in range(601)]
        meta = dict(lane="Windows", os_build="synthetic", mode="visible", scale=100, warm_s=60)

        def record(**changes):
            return counters.idle_record(rows, **{**meta, **changes})

        self.assertIs(counters.idle_gate(record()), True)
        # A plausible first/last pair and 601 readings previously qualified
        # this native trial even though the span was 780 microseconds short.
        rows[0]["seconds"] = .00126
        rows[-1]["seconds"] = 600.00048
        with self.assertRaisesRegex(ValueError, "Invalid sample interval"):
            counters.idle_gate(record())
        rows[0]["seconds"], rows[-1]["seconds"] = 0, 600
        rows[300]["seconds"] = 299.99
        with self.assertRaisesRegex(ValueError, "misplaced idle"):
            counters.idle_gate(record())
        rows[300]["seconds"] = 300
        for delta in [dict(scale=200), dict(mode="locked"), dict(mode="hidden"),
                      dict(warm_s=59), dict(lane="Wine/Linux")]:
            self.assertIsNone(counters.idle_gate(record(**delta)))
        for delta in [dict(cpu_s=.6), dict(children=1), dict(private_commit=row["private_commit"] + 1)]:
            rows[-1] = dict(row, seconds=600, **delta)
            self.assertIs(counters.idle_gate(record()), False)
        rows[-1] = dict(row, seconds=600)
        for delta in [dict(cpu_s=float("nan")), dict(writes=1), dict(user=0),
                      dict(seconds=300.9), dict(seconds=299)]:
            rows[300] = {**row, "seconds": 300, **delta}
            with self.assertRaises(ValueError):
                counters.idle_gate(record())
        for s in rows:
            s["private_ws"] += 1
        rows[300]["seconds"] = 300
        self.assertIs(counters.idle_gate(record()), False)
        rows.pop()
        self.assertIsNone(counters.idle_gate(record()))

    def test_resource_provenance_and_exclusive_window_ownership(self):
        modules = ["Mirelle.exe", "C:/temp/private/some.dll", "C:/temp/qpdf30.dll"]
        proc = SimpleNamespace(memory_maps=lambda: [SimpleNamespace(path=m) for m in modules])
        summary = idle_suite.modules(proc)
        self.assertTrue(summary["qpdf"])
        self.assertNotIn("private", str(summary))
        self.assertNotIn("some", str(summary))
        child = SimpleNamespace(pid=5, poll=lambda: None, wait=lambda timeout: 0)
        sent = []
        desktop = idle_suite.Desktop.__new__(idle_suite.Desktop)
        desktop.lookup = lambda *_: 7
        desktop.owner = lambda h, p: setattr(p._obj, "value", 6) or 1
        desktop.post = lambda *args: sent.append(args) or 1
        desktop.finish(child)
        self.assertEqual(sent, [])
        child.pid = 6
        desktop.finish(child)
        self.assertEqual(sent, [(7, 16, 0, 0)])

    def test_idle_report_matches_raw_trace(self):
        rows = [dict(threads=2, rss=5000, handles_or_fds=4, children=0, reads=3, writes=4,
                     cpu_s=.3, seconds=i) for i in range(3)]
        record = counters.idle_record(rows, lane="Wine/Linux", os_build="test",
                                      mode="visible", scale=100, warm_s=0)
        with TemporaryDirectory() as directory:
            folder = Path(directory)
            raw = ",".join(rows[0]) + "\n" + "".join(",".join(map(str, r.values())) + "\n" for r in rows)
            (folder / "idle.csv").write_text(raw)
            (folder / "idle.json").write_text(json.dumps(record))
            self.assertIsNone(summarize.report(folder)["b02_session_meets_budget"])
            (folder / "idle.json").write_text(json.dumps({**record, "samples": 601}))
            with self.assertRaisesRegex(ValueError, "raw"):
                summarize.report(folder)

    def test_shell_requires_each_dismissal_and_full_residency(self):
        with TemporaryDirectory() as directory:
            folder = Path(directory)
            events = folder / "shell-events.csv"
            samples = folder / "shell-samples.csv"
            timing = "step,interval_s,started_s,picker_s,dismissed_s\n" + "".join(
                f"{i},4,{4*i+.02},{4*i+.2},{4*i+.7}\n" for i in range(48))
            sampling = "seconds,cpu_s,rss,handles_or_fds,threads,reads,writes,children\n" + "".join(
                f"{i},0.1,10000,20,2,5,9,0\n" for i in range(193))
            events.write_text(timing)
            samples.write_text(sampling)
            modules = folder / "shell-modules.json"
            with self.assertRaisesRegex(ValueError, "module inventory"):
                summarize.shell(folder)
            for bad in ([], ["kernel32.dll"], ["Mirelle.exe", "qpdf30.dll"],
                        ["Mirelle.exe", "LIBQPDF.DLL"], ["Mirelle.exe", "Mirelle-Worker.exe"],
                        ["Mirelle.exe", "C:\\private\\other.dll"], ["Mirelle.exe", None]):
                modules.write_text(json.dumps(dict(source="Wine/Linux process maps", observed_pe_modules=bad)))
                with self.assertRaises(ValueError):
                    summarize.shell(folder)
            modules.write_text(json.dumps(dict(source="Wine/Linux process maps",
                                               observed_pe_modules=["Mirelle.exe", "KERNEL32.DLL"])))
            record = summarize.report(folder)
            self.assertFalse(record["eight_hour_schedule"])
            self.assertEqual(record["cycle_ms"]["n"], 48)
            self.assertEqual(record["settled_samples"], 96)
            combined = json.loads(modules.read_text())
            checkpoints = dict(before=["Mirelle.exe"], warmed=combined["observed_pe_modules"], end=["Mirelle.exe"])
            for invalid in (dict(before=checkpoints["before"]), dict(checkpoints, end=[]),
                            dict(checkpoints, end=["Mirelle.exe", "qpdf.exe"]),
                            dict(checkpoints, warmed=["Mirelle.exe"])):
                modules.write_text(json.dumps(dict(combined, checkpoints=invalid)))
                with self.assertRaises(ValueError):
                    summarize.shell(folder)
            modules.write_text(json.dumps(dict(combined, checkpoints=checkpoints)))
            self.assertEqual(summarize.shell(folder), record)
            for bad in [timing.replace(",4,", ",600,"), timing.replace(",0.7", ",4.1"),
                        timing.rsplit("47,4,", 1)[0]]:
                events.write_text(bad)
                with self.assertRaises(ValueError):
                    summarize.shell(folder)
            events.write_text(timing)
            # An omitted sample inside a slot leaves every 4 s boundary
            # intact. Neither that gap nor a substitute in the wrong slot
            # can pass the replay. The raw action record is still readable.
            samples.write_text(sampling.replace("\n9,0.1,10000,20,2,5,9,0\n", "\n"))
            record, gaps = summarize.shell_observations(folder)
            self.assertEqual((record["samples"], gaps), (192, [9]))
            with self.assertRaisesRegex(ValueError, "Incomplete one-second"):
                summarize.shell(folder)
            stamped = "scheduled_s," + sampling.splitlines()[0] + "\n" + "".join(
                f"{n},{row}\n" for n, row in enumerate(sampling.splitlines()[1:]))
            samples.write_text(stamped)
            self.assertEqual(summarize.shell(folder)["samples"], 193)
            for bad in [stamped.replace("\n9,9,", "\n9,8.9,"),
                        stamped.replace("\n9,9,", "\n8,9,"),
                        stamped.replace("\n0,0,", "\n0,0.01,")]:
                samples.write_text(bad)
                with self.assertRaises(ValueError):
                    summarize.shell(folder)
            for bad in [sampling.replace(",9,0", ",9,1", 1), sampling.rsplit("192,", 1)[0],
                        sampling.replace("8,0.1,10000,20,2,5,9,0\n", "", 1)]:
                samples.write_text(bad)
                with self.assertRaises(ValueError):
                    summarize.shell(folder)

    def test_drop_counts_need_real_inspections_and_distinct_sessions(self):
        with TemporaryDirectory() as directory:
            folder = Path(directory)
            path = folder / "drops.csv"
            header = "session,iteration,mode,cancel_button_us,counts_us\n"
            rows = [f"{s},{i},awaiting-storage,{s*1000+i},\n"
                    for s in (1, 2, 3) for i in range(1, 101)]
            text = header + "".join(rows)
            path.write_text(text)
            result = summarize.report(folder)
            self.assertEqual(result["sessions"][2]["cancel_button_ms"]["p95"], 3.095)
            self.assertIsNone(result["sessions"][0]["counts_ms"])
            successful = text.replace("awaiting-storage", "native").replace(",\n", ",60000\n")
            path.write_text(successful)
            self.assertEqual(summarize.drops(folder)["sessions"][1]["counts_ms"]["p95"], 60)
            for bad in [text[:-len(rows[-1])], text + rows[0], text.replace(",\n", ",1\n", 1),
                        successful.replace("60000", "5", 1), successful.replace("native", "other", 1)]:
                path.write_text(bad)
                with self.assertRaises(ValueError):
                    summarize.drops(folder)

    def test_settled_intervals_must_cover_both_modes_and_durations(self):
        with TemporaryDirectory() as folder:
            path = Path(folder) / "settled.csv"
            with path.open("x", encoding="utf-8") as out:
                out.write("dpi,mode,detail,warm_s,requested_s,elapsed_ms,cpu_100ns,frames,paper,tasks,ticks,geometry\n")
                for dpi in [96, 192]:
                    for mode in ["visible", "hidden", "locked"]:
                        for detail in [0, 1]:
                            out.write(f"{dpi},{mode},{detail},1,1,1000,1000,0,0,0,{detail},0\n")
            summary = summarize.settled(path.parent)
            self.assertFalse(summary["192-locked-1"]["full_duration"])
            self.assertFalse(summary["192-locked-1"]["quiet"])
            self.assertTrue(summary["96-visible-0"]["quiet"])
            self.assertAlmostEqual(summary["96-visible-0"]["cpu_percent_including_observer"], .01)
            text = path.read_text()
            for broken in [text.replace(",1000,1000,", ",750,1000,"), text.replace("hidden", "visible"),
                           text[:text.rfind("192,")]]:
                path.write_text(broken)
                with self.assertRaises(ValueError):
                    summarize.settled(path.parent)

    def test_edits_are_paired_with_the_original_event(self):
        events = {"valid": [dict(iteration="1", microseconds="73011")]}
        stage = dict(case="valid", iteration="1", set_text_us="48010", dispatch_us="25000")
        result = summarize.edit_phases(events, [stage])
        self.assertEqual(result["valid"]["set_text"]["max"], 48.01)
        for invalid in [[], [stage, stage], [dict(stage, dispatch_us="101")]]:
            with self.assertRaises(ValueError):
                summarize.edit_phases(events, invalid)

    def test_activation_keeps_the_second_instance_out_of_warm_p95(self):
        with TemporaryDirectory() as directory:
            folder = Path(directory)
            path = folder / "launches.csv"
            with path.open("x", encoding="utf-8") as out:
                out.write("iteration,route,reader_us,picker_us,tray_rect\n")
                out.write("0,second-instance,80,999999,0\n")
                for i in range(1, 51):
                    out.write(f"{i},{'reader' if i % 2 else 'tray-event'},80,{1000*i},1\n")
            result = summarize.launches(folder)
            self.assertEqual(result["warm_to_picker_ms"]["all"]["p95"], 48)
            self.assertEqual(result["warm_tray_rectangles"], 50)
            self.assertEqual(result["warm_to_picker_ms"]["reader"]["n"], 25)
            self.assertIsNone(result["warm_quit_ms"])
            with_exit = [r + (",quit_us" if not i else ",7500") for i, r in enumerate(path.read_text().splitlines())]
            path.write_text("\n".join(with_exit))
            self.assertEqual(summarize.launches(folder)["warm_quit_ms"]["median"], 7.5)
            marked = [r + (",spawn_us,activate_us,dismiss_us" if not i else ",46,90,123")
                      for i, r in enumerate(with_exit)]
            path.write_text("\n".join(marked))
            metrics = summarize.launches(folder)["warm_phases"]
            self.assertEqual(metrics["action_to_picker_ms"]["p95"], 47.91)
            self.assertEqual(metrics["dismiss_ms"]["median"], .123)
            path.write_text(path.read_text().replace("1,reader,80,1000", "1,reader,80,79"))
            with self.assertRaises(ValueError):
                summarize.launches(folder)

    def test_endurance_cannot_relabel_a_short_run_or_miss_a_worker(self):
        rows = [dict(start_ms=k * 5000 + 5, elapsed_ms=200, scheduled_ms=k * 5000)
                for k in range(48)]
        samples = [dict(elapsed_s=k / 10, root_rss=43008, children=0, sequence="", handles_or_fds=4)
                   for k in range(2400)]
        config = {"interval_s": 5}
        report = summarize.residency(rows, samples, config)
        self.assertEqual(report["intervals_checked"], 48)
        self.assertFalse(report["eight_hour_schedule"])
        for short in [samples[:20], samples[:-50]]:
            with self.assertRaises(ValueError):
                summarize.residency(rows, short, config)
        with self.assertRaises(ValueError):
            summarize.residency(rows, samples, {"interval_s": 600})
        samples[41]["children"] = 1
        with self.assertRaises(ValueError):
            summarize.residency(rows, samples, config)

    def test_nearest_rank_and_short_samples(self):
        self.assertEqual(summarize.stats(range(1, 21)), {"n": 20, "median": 10.5, "p95": 19, "max": 20})
        self.assertEqual(summarize.stats([4, 2, 1]), {"n": 3, "observations": [4, 2, 1], "max": 4})

    def test_invalid_inputs_rejected(self):
        for observations in ([], [float("nan")], [float("inf")], [-1, 2]):
            with self.assertRaises(ValueError):
                summarize.stats(observations)
        with self.assertRaises(ValueError):
            summarize.paired([0], [1])

    def test_paired_baseline_and_seed(self):
        a, b = list(range(1, 31)), list(range(2, 62, 2))
        self.assertEqual(summarize.paired(a, b)["ci95_percent"], [100., 100.])
        self.assertEqual(summarize.paired(a, b[1:] + b[:1]), summarize.paired(a, b[1:] + b[:1]))

    def test_missing_frames_are_counted(self):
        with TemporaryDirectory() as directory:
            folder = Path(directory)
            path = folder / "clips.csv"
            with path.open("x", encoding="utf-8") as out:
                out.write("dpi,clip,play,frame,elapsed_us,submitted\n")
                for dpi in (96, 192):
                    for name, count in [("Look", 2), ("Turn", 6), ("Saved", 8)]:
                        for play in range(101):
                            for frame in range(count):
                                success = frame != 1 or play != 10
                                us = frame*100000 + 1500 if success else 0
                                out.write(f"{dpi},{name},{play},{frame},{us},{int(success)}\n")
            stats = summarize.motion(folder)
            self.assertEqual(stats["96-Look"]["submitted"], 199)
            self.assertEqual(stats["192-Saved"]["absolute_error_ms"]["p95"], 1.5)
            self.assertEqual(stats["192-Saved"]["minimum_gap_us"], 100000)
            record = path.read_text()
            path.write_text(record.replace("192,Saved,0,1,101500,1", "192,Saved,0,1,2288,1"))
            warmup = summarize.motion(folder)["192-Saved"]
            self.assertEqual((warmup["minimum_gap_us"], warmup["below_35000_us"]), (788, 1))
            self.assertEqual(warmup["absolute_error_ms"]["p95"], 1.5)
            for before, after in [("96,Look,1,0,1500,1", "96,Look,1,0,0,0"),
                                  ("96,Look,10,1,0,0", "96,Look,10,1,100000,0"),
                                  ("96,Turn,2,1,101500,1", "96,Turn,2,1,109,1")]:
                path.write_text(record.replace(before, after))
                with self.assertRaises(ValueError):
                    summarize.motion(folder)
            path.write_text(record)
            with path.open("a", encoding="utf-8") as stream:
                stream.write("192,Saved,1,7,700000,1\n")
            with self.assertRaises(ValueError):
                summarize.motion(folder)

    def test_counter_unavailable_is_not_zero_usage(self):
        with TemporaryDirectory() as directory:
            folder = Path(directory)
            with (folder / "resources.csv").open("x", encoding="utf-8") as f:
                f.write("cycles,gdi,user,handles,commit_bytes,private_ws\n")
                for n in range(0, 1001, 50):
                    f.write(f"{n},0,20,21,{500+n},300\n")
            values = summarize.resources(folder)
            self.assertFalse(values["gdi"]["available"])
            self.assertEqual(values["commit_bytes"]["slope_per_cycle"], 1)


def trace(data):
    lines = ['<Events xmlns="http://schemas.microsoft.com/win/2004/08/events/event">']
    for index, value in enumerate(data, 1):
        lines.append(f'<Event><System><Provider Guid="{{{lab_trace.GUID}}}"/>'
                     f'<TimeCreated SystemTime="2026-01-01T00:00:{index:02d}.0000000Z"/>'
                     '<Execution ProcessID="42"/></System>'
                     f'<EventData><Data>MIRELLE,1,{value}</Data></EventData></Event>')
    lines.append("</Events>")
    return lab_trace.parse(BytesIO("".join(lines).encode("utf-16")))


class Trace(unittest.TestCase):
    basic = ["1,1,0,0", "2,2,0,0", "3,5,1,0", "4,6,1,0", "5,7,1,1", "6,10,0,0"]

    def test_complete(self):
        data = lab_trace.audit(trace(self.basic))
        self.assertEqual(data["events"]["inspect"], 1)
        self.assertEqual(data["jobs"]["intake"], [{"ms": 2000, "ok": True}])

    def test_drop_latency_includes_repaint_and_detects_missing_counts(self):
        data = lab_trace.audit(trace(self.basic[:2] + ["3,3,0,0", "4,4,0,0", "5,5,1,0", "6,7,1,1",
                                                     "7,4,0,0", "8,10,0,0"]))
        self.assertEqual(data["drops"], [{"paper_ms": 1000., "counts_ms": 4000.}])
        data["drops"] *= 100
        data["jobs"]["intake"] *= 100
        self.assertFalse(lab_trace.packet_drops(data, 100)["within_time_budget"])
        data["drops"][-1] = {}
        with self.assertRaises(ValueError):
            lab_trace.packet_drops(data, 100)

    def test_accepted_cancel_uses_first_ack_and_finish(self):
        data = lab_trace.audit(trace(self.basic[:3] + ["4,9,1,0", "5,4,0,0", "6,4,0,0", "7,7,1,0",
                                                     "8,10,0,0"]))
        self.assertEqual(data["accepted_cancels"], [{"paper_ms": 1000., "finish_ms": 3000.}])

    def test_bad_sequence_payload_and_terminator(self):
        for bad in ([], self.basic[:-1], self.basic[1:], self.basic[:3] + self.basic[4:],
                    self.basic[:3] + ["4,6,1,0,private"] + self.basic[4:],
                    self.basic[:3] + ["4,6,9,0"] + self.basic[4:],
                    self.basic[:4] + ["5,7,3,1"] + self.basic[5:]):
            with self.assertRaises(ValueError):
                lab_trace.audit(trace(bad))


if __name__ == "__main__":
    unittest.main()
