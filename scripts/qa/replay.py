"""B06 transport stress on a private display. Never run over a personal desktop.

The two compiled Saved drawings use the real Win32 renderer. Under Wine a
second process also reads the private X server directly. Their clocks and
sampling rates are independent. Count every unknown including boundary reads.
Run presentation.py separately for the real animation clock and timing limits.
"""
import argparse
import csv
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

import pair_points
from summarize import ensure

SCENARIOS = {"hold": 0, "identical": 600, "burst": 1800, "rapid": 1000, "paced": 100}
TRANSPORTS = ("copied", "shared", "synchronous")
TEST = "win::pet::tests::presentation::replay::b06_cover_replay"


def evidence(path, content):
    with path.open("x", encoding="utf-8") as stream:
        json.dump(content, stream, indent=2, allow_nan=False)
        stream.write("\n")


def read_log(path, fields):
    with path.open(encoding="utf-8-sig", newline="") as data:
        reader = csv.DictReader(data, strict=True)
        ensure(reader.fieldnames == fields.split(","), f"Unexpected columns in {path.name}")
        rows = list(reader)
    ensure(all(None not in r and None not in r.values() for r in rows), "Incomplete observation")
    return rows


def measurements(rows, name, opaque, submitted=None, shared_clock=False):
    ensure(name in SCENARIOS, "Unknown scenario")
    ensure(len(rows) >= 5, "Insufficient screen reads")
    last = -1
    first = int(rows[0]["begin_us"])
    counts = {11: 0, 12: 0, -1: 0}
    mixed = black = other = peak = 0
    for r in rows:
        start, end, tag, blank, neither = [int(r[key]) for key in
                                          ("begin_us", "end_us", "drawing", "black", "neither")]
        ensure(0 <= start < end and start >= last, "Invalid screen clock")
        ensure(tag in counts and 0 <= blank <= neither <= opaque, "Invalid drawing or pixel count")
        ensure(tag == -1 or neither == 0, "Known drawing contains mismatches")
        last = end
        counts[tag] += 1
        if tag == -1:
            peak = max(peak, blank)
            if blank:
                black += 1
            elif neither:
                other += 1
            else:
                mixed += 1
    needs_both = name not in ("hold", "identical")
    ensure(last - first >= {"hold": 800_000, "rapid": 2_000_000, "paced": 9_000_000}.get(name, 0),
           "Observation ended early")
    if submitted is not None:
        begin, end = submitted
        # Both readers acknowledge their first read before submission. The
        # X11 clock has its own origin, so only compare spans in that lane.
        ensure(last - first >= end - begin, "Readings do not span the submissions")
        if shared_clock:
            ensure(int(rows[0]["end_us"]) <= begin and end <= last,
                   "Windows readings do not cover the presentation interval")
    complete = counts[11] > 0 and (counts[12] > 0 if needs_both else counts[12] == 0)
    return dict(reads=len(rows), first=counts[11], second=counts[12], unknown=counts[-1],
                mixed=mixed, black=black, other_unmatched=other, max_black_pixels=peak,
                duration_us=last - first, expected_drawings_seen=complete,
                passed=counts[-1] == 0 and complete)


def updates(rows, name):
    ensure(len(rows) == SCENARIOS[name], "Wrong submission count for " + name)
    last = -1
    for i, row in enumerate(rows):
        step, t, tag = (int(row[k]) for k in ("step", "submit_us", "drawing"))
        expected = 11 if name == "identical" or i % 2 else 12
        ensure(step == i and t > last and tag == expected, "Missing or out-of-order submission")
        last = t
    if rows:
        first = int(rows[0]["submit_us"])
        # Everything after the first update has at least one configured wait.
        # Allow for timer granularity, but never accept an unpaced control.
        ensure(last - first >= {"rapid": 2_000_000, "paced": 9_000_000}.get(name, 0),
               "The recorded submissions were too fast for this scenario")
        return first, last
    return None


def check_rgb(root, config, lines):
    """Both capture processes must attest the same exact 24-bit RGB comparison."""
    stamp = root / "rgb-tolerance.txt"
    logged = [v for v in lines if v.startswith("rgb_tolerance=")]
    if "rgb_tolerance" not in config and not stamp.exists() and not logged:
        return 3  # Historical recordings used a three-level channel allowance.
    value = config.get("rgb_tolerance")
    ensure(type(value) is int and value == 0 and logged == ["rgb_tolerance=0"] and
           stamp.is_file() and stamp.read_bytes() == b"0\n", "RGB comparison mode mismatch")
    return value


def check_reply(root, config, *, timed=False):
    path = root / "x11-reply.txt"
    if "x11_reply" not in config and not path.exists():
        return  # Earlier recordings predate the Wine workaround.
    value = config.get("x11_reply")
    ensure(type(value) is bool and (not timed or value) and path.is_file() and
           path.read_text(encoding="ascii") == str(value).lower(), "X11 reply control mismatch")


def check_rejection(result, log):
    """Count a reproduced fault only if the two exits match the actual reads."""
    groups = result["scenarios"]
    gdi, x11 = (sum(g[reader]["unknown"] for g in groups.values()) for reader in ("gdi", "x11"))
    ensure((gdi or x11) and not result["passed"] and
           result["process_status"] == [101 if gdi else 0, int(x11 > 0)],
           "Display exits do not match the rejected observations")
    for name, updates in SCENARIOS.items():
        r = groups[name]["gdi"]
        text = f"B06 {name} {updates} updates {r['reads']} GDI reads {r['unknown']} unidentified"
        ensure(log.count(text) == 1, "Win32 log disagrees with the GDI reads")
    if gdi:
        message = f"B06 unidentified GDI reads\n  left: {gdi}\n right: 0\n"
        ensure(log.count("panicked at") == 1 and message in log and
               "test result: FAILED. 0 passed; 1 failed;" in log, "Unexpected Win32 test failure")
    else:
        ensure("panicked at" not in log and "test result: ok. 1 passed; 0 failed;" in log,
               "Unexpected Win32 failure in the X11 control")


def audit(root, native, *, single_wine=False):
    import numpy as np
    ensure(not (native and single_wine), "Ambiguous GDI source")
    single = native or single_wine
    if not native:
        from wine import check_trial
        check_trial(root)
    pair = (root / "reference.bgra").read_bytes()
    image = np.frombuffer(pair, np.uint8).reshape(2, 384, 384, 4)
    mask = image[0, :, :, 3] == 255
    ensure(np.array_equal(image[0, :, :, 3], image[1, :, :, 3]), "Alpha changed between drawings")
    ensure(np.array_equal(image[0, ~mask], image[1, ~mask]), "Outline changes in the drawing pair")
    ensure(np.any(np.abs(image[0, mask].astype(int) - image[1, mask]) > 6), "Indistinguishable drawings")
    opaque = int(mask.sum())
    x, y, side = map(int, (root / "area.txt").read_text().split())
    ensure(opaque > 0 and side == 384, "Missing drawing area")
    result = dict(opaque=opaque, pair_sha256=sha256(pair).hexdigest(), scenarios={}, passed=True)
    version = root / "point-format.txt"
    mapped = version.is_file()
    if mapped:
        ensure(version.read_text(encoding="ascii").strip() == pair_points.FORMAT,
               "Unknown failure point format")
        references = image[:, mask, :3]
        result["point_format"] = pair_points.FORMAT
    elif any(root.glob("*/*-points.csv")):
        raise ValueError("Missing failure point format")
    if single:
        from presentation import require_gdi
        require_gdi(root, native=native, timed=False)
        ensure(mapped, "Missing GDI failure point records")
        tolerance = 0
        result.update(rgb_tolerance=0, source="wine-x11" if single_wine else "win32")
    else:
        ensure(0 <= x <= 1280 - side and 0 <= y <= 720 - side, "Drawing beyond test desktop")
        config = json.loads((root / "transport.json").read_text())
        ensure(config.get("point_format") == result.get("point_format"), "Missing failure point records")
        check_reply(root, config)
        ensure(config["transport"] in TRANSPORTS, "Unknown X11 transport")
        ensure(type(config["full_redraw"]) is bool, "Invalid redraw mode")
        result["runner_sha256"] = (root / "runner.sha256").read_text(encoding="ascii").strip()
        for digest in (config["reader_sha256"], result["runner_sha256"]):
            ensure(len(digest) == 64 and all(c in "0123456789abcdef" for c in digest), "Missing tool hash")
        expected = int(config["transport"] != "copied")
        lines = (root / "x11.log").read_text().splitlines()
        ensure(lines[:2] == [f"MIT-SHM={expected}", f"opaque={opaque}"], "X server or reference mismatch")
        tolerance = check_rgb(root, config, lines)
        result["configuration"] = config
        codes = (root / "codes.txt").read_text().strip().split()
        ensure(len(codes) == 2, "Missing observer status")
        result["process_status"] = list(map(int, codes))
        result["passed"] = result["process_status"] == [0, 0]
    for name, total in SCENARIOS.items():
        directory = root / name
        submitted = updates(read_log(directory / "submissions.csv", "step,submit_us,drawing"), name)
        data = dict(submissions=total)
        for observer in (["gdi"] if single else ["gdi", "x11"]):
            rows = read_log(directory / (observer + ".csv"), "begin_us,end_us,drawing,black,neither")
            entry = measurements(rows, name, opaque, submitted, observer == "gdi")
            if mapped:
                points = directory / (observer + "-points.csv")
                ensure(points.is_file(), "Missing failure point file")
                entry["points"] = pair_points.audit(points, rows, references, tolerance)
                ensure(entry["points"]["maps"] == entry["unknown"], "Not every failure was mapped")
            data[observer] = entry
            result["passed"] &= entry["passed"]
        if not single:
            item = data["x11"]
            ensure(f'{name} {item["reads"]} X11 reads {item["unknown"]} unidentified' in lines,
                   "X11 log disagrees with raw readings")
        result["scenarios"][name] = data
    if not single and any(group[reader]["unknown"] for group in result["scenarios"].values()
                          for reader in ("gdi", "x11")):
        check_rejection(result, (root / "runner.log").read_text(encoding="utf-8", errors="replace"))
    return result


def wine_gdi(root):
    """Exercise the standalone Windows reader on a private Wine desktop."""
    from desktop import gui_test, wine_path
    ensure(sys.platform.startswith("linux"), "Use windows.ps1 for native observation")
    root.mkdir(parents=True)
    env = os.environ.copy()
    for name in ("MIRELLE_ART_DIR", "MIRELLE_X11_OBSERVER", "MIRELLE_PRESENTATION",
                 "MIRELLE_REPLAY_FULL_REDRAW", "MIRELLE_REPLAY_NO_REPLY"):
        env.pop(name, None)
    env.update(MIRELLE_DISPOSABLE_DESKTOP="1", MIRELLE_COVER_REPLAY=wine_path(root),
               MIRELLE_WINE_TIMEOUT="180s")
    gui_test(root, env, "--ignored", "--exact", TEST)


def wine(root, transport, full, *, plays=None, no_reply=False, all_scales=False, overlays=None,
         one_level=False):
    """Run either the forced pair or all clips with two independent readers."""
    import desktop
    ensure(sys.platform.startswith("linux") and transport in TRANSPORTS, "Linux Xvfb required")
    ensure(plays is None or (not full and not no_reply and 1 <= plays <= 100), "Invalid playback configuration")
    ensure(not all_scales or plays is not None, "Scale sweep requires timed playback")
    ensure(not one_level or overlays is not None, "A one-level test needs a controlled exposure")
    if overlays is not None:
        ensure(plays and transport in ("shared", "copied") and not all_scales and
               overlays and tuple(sorted(set(overlays))) == overlays and 0 <= overlays[0] <= overlays[-1] <= plays,
               "Expected distinct Saved plays for an isolated negative control")
    root.mkdir(parents=True)
    env = os.environ.copy()
    for key in ("TMPDIR", "MIRELLE_ART_DIR", "MIRELLE_REPLAY_FULL_REDRAW", "MIRELLE_COVER_REPLAY",
                "MIRELLE_PRESENTATION", "MIRELLE_PRESENTATION_PLAYS", "MIRELLE_REPLAY_NO_REPLY",
                "MIRELLE_PRESENTATION_ALL_SCALES"):
        env.pop(key, None)
    env.update(WINEARCH="win64", WINEDLLOVERRIDES="mscoree,mshtml=", MIRELLE_DISPOSABLE_DESKTOP="1",
               MIRELLE_X11_OBSERVER="1",
               WINEDEBUG="-all,+synchronous" if transport == "synchronous" else "-all")
    if plays is None:
        env.update(MIRELLE_COVER_REPLAY=desktop.wine_path(root))
        source, test, last = "x11_reader.c", TEST, "paced/ended"
    else:
        env.update(MIRELLE_PRESENTATION=desktop.wine_path(root), MIRELLE_PRESENTATION_PLAYS=str(plays))
        source, test, last = "x11_motion.c", "win::pet::tests::presentation::b06_presented_frames", "192/ended"
    if full:
        env["MIRELLE_REPLAY_FULL_REDRAW"] = "1"
    if all_scales:
        env["MIRELLE_PRESENTATION_ALL_SCALES"] = "1"
    if no_reply:
        env["MIRELLE_REPLAY_NO_REPLY"] = "1"
    runner = desktop.gui_runner(root, env)
    shm = transport != "copied"
    options = "-screen 0 1280x720x24 -nolisten tcp " + ("+" if shm else "-") + "extension MIT-SHM"
    with tempfile.TemporaryDirectory(prefix="mirelle-replay-") as temp:
        work = Path(temp)
        env["WINEPREFIX"] = str(work / "prefix")
        viewer = work / "observer"
        def compile_reader(filename, binary, *options):
            subprocess.run(["cc", *options, "-std=c11", "-O2", "-Wall", "-Wextra", "-Werror",
                            Path(__file__).with_name(filename), "-o", binary, "-l:libX11.so.6"], check=True)

        compile_reader(source, viewer)
        config = dict(transport=transport, full_redraw=full, x11_reply=not no_reply, rgb_tolerance=0,
                      reader_sha256=sha256(viewer.read_bytes()).hexdigest())
        control = []
        if overlays is not None:
            helper = work / "control"
            if one_level:
                config["overlay_kind"] = "one-level"
                compile_reader("x11_control.c", helper, "-DMIRELLE_ONE_LEVEL")
            else:
                compile_reader("x11_control.c", helper)
            control.append(helper)
            config["overlay_sha256"] = sha256(helper.read_bytes()).hexdigest()
            config["overlay_triggers"] = 1
            (root / "injections.txt").write_text(
                "".join(f"{n}\n" for n in (plays + 1, *overlays)), encoding="ascii")
        if plays is not None:
            import presentation
            import timed_points
            config["timed_point_format"] = timed_points.FORMAT
            config["scales"] = list(presentation.ALL_SCALES if all_scales else presentation.SCALES)
            config["plays"] = plays
            if plays == 100 and overlays is None:
                config["saved_rule"] = "all-37"
            config["lead_limit_us"] = 16_000
            config["lead_protocol"] = "sequential-v1"
            config["minimum_gap_us"] = 35_000
            config["final_slot_us"] = presentation.SLOT_US
            config["post_roll"] = presentation.POST_ROLL
            config["submission_rule"] = presentation.SUBMISSION_RULE
        else:
            config["point_format"] = pair_points.FORMAT
        evidence(root / "transport.json", config)
        # Use one private desktop. Keep both logs on a failed run. Neither
        # observer drives the animation, retries a bad read or changes focus.
        body = r'''
            cleanup() {
                wineserver -k >/dev/null 2>&1 || true
                wineserver -w >/dev/null 2>&1 || true
            }
            trap cleanup EXIT
            "$1" "$2" > x11.log 2>&1 &
            readpid=$!
            if [ "$#" = 6 ]; then
                "$6" "$2" > control.log 2>&1 &
                overlaypid=$!
            fi
            wine "$3" --ignored --exact "$4" --nocapture --test-threads=1 > runner.log 2>&1
            driver=$?
            if [ ! -e "$5" ]; then
                kill "$readpid" 2>/dev/null || true
                if [ "$#" = 6 ]; then kill "$overlaypid" 2>/dev/null || true; fi
            fi
            wait "$readpid"
            viewer=$?
            printf '%s %s\n' "$driver" "$viewer" > codes.txt
            if [ "$#" = 6 ]; then
                wait "$overlaypid"
                printf '%s\n' "$?" > control-exit.txt
            fi
        '''
        subprocess.run(["timeout", "--kill-after=10s", "1980s" if all_scales else "900s",
                        "xvfb-run", "-a", "-s", options,
                        "bash", "-u", "-c", body, "replay", viewer, str(int(shm)), runner, test, last, *control],
                       env=env, cwd=root, check=True)
    check_driver(root, timed=plays is not None)


def check_driver(root, *, timed):
    """Keep a complete failed stress record even when the GDI test asserts."""
    from wine import check_exit
    log = (root / "runner.log").read_bytes()
    check_exit(log, "runner.log")
    driver, _ = map(int, (root / "codes.txt").read_text().split())
    if not timed and driver == 101 and b"B06 unidentified GDI reads" in log:
        record = audit(root, native=False)
        ensure(any(group["gdi"]["unknown"] for group in record["scenarios"].values()),
               "Win32 reported a failure without a rejected GDI observation")
        evidence(root / "replay.json", record)
        raise ValueError("Win32 display test failed with unidentified GDI reads. See replay.json and the raw logs.")
    if driver:
        detail = next((s for s in log.decode("utf-8", "replace").splitlines()
                       if s.startswith("No fresh pre-roll")), "Inspect runner.log")
        raise ValueError(f"Win32 display test failed with status {driver}. {detail}. Partial evidence retained.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--wine", action="store_true", help="Run on a fresh private display, then audit")
    mode.add_argument("--wine-gdi", action="store_true", help="Run the standalone reader on a private display")
    mode.add_argument("--native", action="store_true", help="Audit an existing Windows replay")
    parser.add_argument("--transport", choices=TRANSPORTS, help="Required for Wine. Always retain failed controls.")
    parser.add_argument("--full-redraw", action="store_true", help="Wine test control using full-window updates")
    parser.add_argument("--no-reply", action="store_true", help="Negative control without the Wine display reply")
    args = parser.parse_args()
    if bool(args.transport) != args.wine or (args.full_redraw or args.no_reply) and not args.wine:
        parser.error("Specify --transport and optional --full-redraw or --no-reply only with --wine")
    home = args.folder.resolve()
    if args.wine:
        wine(home, args.transport, args.full_redraw, no_reply=args.no_reply)
    if args.wine_gdi:
        wine_gdi(home)
    record = audit(home, args.native, single_wine=args.wine_gdi)
    evidence(home / "replay.json", record)
    for name, group in record["scenarios"].items():
        for reader, summary in group.items():
            if reader != "submissions":
                print(name, reader, summary["reads"], "reads,", summary["unknown"], "unidentified,",
                      summary["black"], "black,", summary["mixed"], "mixed")
    ensure(record["passed"], "Replay failed. Retain the raw readings and both process results.")

