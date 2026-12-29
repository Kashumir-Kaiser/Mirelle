"""B06 ordinary playback on a disposable Xvfb display, with two screen readers.

The app and both observers use monotonic clocks. Bracketed wall-clock
observations only relate their time bases. A discontinuity, absent sample,
unidentified drawing or failed reader cannot be turned into a passing run.
"""
import argparse
from bisect import bisect_left
from collections import defaultdict
from hashlib import sha256
from pathlib import Path

import presentation
import replay
import timed_points
from summarize import ensure, table, load


class Calibration:
    """Map a monotonic interval to/from the shared wall clock with no extrapolation."""
    def __init__(self, rows):
        ensure(len(rows) >= 6 and len(rows) % 3 == 0, "Incomplete clock anchors")
        self.local = []
        self.shared = []
        widths = []
        previous = -1
        for i in range(0, len(rows), 3):
            group = []
            for r in rows[i:i+3]:
                a, t, b = [int(r[k]) for k in ("begin_us", "unix_us", "end_us")]
                ensure(previous <= a <= b and a >= 0 and t > 0, "Invalid calibration order")
                previous = b
                group.append((b-a, (a+b)//2, t))
            width, mono, wall = min(group)
            ensure(width <= 500, "Clock uncertainty above 500 us")
            # A preemption can widen any bracket. Its uncertainty remains
            # bounded by the raw times, never by adjusting a screen read.
            ensure(all(abs((w-m)-(wall-mono)) <= 100 + (span+width+1)//2 for span, m, w in group),
                   "Contradictory clock triplet")
            if self.local:
                delta = mono - self.local[-1]
                diff = wall - self.shared[-1]
                ensure(0 < delta <= 4_000_000 and diff > 0 and abs(delta-diff) <= 2_000,
                       "Clock discontinuity or missing calibration")
            widths.append(width)
            self.local.append(mono)
            self.shared.append(wall)
        self.max_span = max(widths)

    def translate(self, stamp, reverse=False):
        times, targets = (self.shared, self.local) if reverse else (self.local, self.shared)
        ensure(times[0] <= stamp <= times[-1], "Screen read outside clock anchors")
        i = max(1, bisect_left(times, stamp))
        span = times[i] - times[i-1]
        offset = (stamp - times[i-1]) * (targets[i] - targets[i-1])
        return targets[i-1] + (offset + span//2)//span


def reference(folder, dpi, opaque):
    import numpy as np
    x, y, side = map(int, (folder / "area.txt").read_text().split())
    ensure(side == 2*dpi and 0 <= x <= 1280-side and 0 <= y <= 720-side, "Invalid private display area")
    data = (folder / "reference.bgra").read_bytes()
    art = np.frombuffer(data, np.uint8).reshape(19, side*side, 4)
    mask = art[0, :, 3] == 255
    ensure(int(mask.sum()) == opaque and np.all(art[:, :, 3] == art[0, :, 3]) and
           np.all(art[:, ~mask] == art[0, ~mask]) and np.array_equal(art[17], art[0]),
           "Opaque probes, outline or closing hold disagree")
    points = art[:, mask, :3].astype(np.int16)
    for f in sorted(presentation.DRAWINGS):
        for g in sorted(presentation.DRAWINGS):
            if f < g:
                ensure(np.any(np.abs(points[f] - points[g]) > 6), "Ambiguous reference drawings")
    return sha256(data).hexdigest()


def samples(folder, opaque, plays):
    def clock(name):
        return Calibration(replay.read_log(folder / name, "begin_us,unix_us,end_us"))
    app, display = clock("app-clock.csv"), clock("x11-clock.csv")
    raw = replay.read_log(folder / "x11.csv", "begin_us,end_us,drawing,black,neither")
    ensure(len(app.local) == len(presentation.sessions(plays))+2, "Missing app clock checkpoints")
    ensure(len(display.local) == len(raw)//100+2, "Missing display clock checkpoints")
    captured = []
    unknown = dict(black=0, mixed=0, other_unmatched=0, max_black_pixels=0)

    def aligned(n):
        return app.translate(display.translate(n), reverse=True)

    prior = -1
    for r in raw:
        a, b, tag, black, neither = (int(r[k]) for k in ("begin_us", "end_us", "drawing", "black", "neither"))
        ensure(prior <= a < b and tag in presentation.DRAWINGS | {-1}, "Invalid X11 reading")
        ensure(0 <= black <= neither <= opaque and (tag == -1 or neither == 0), "Wrong mismatch count")
        if tag == -1:
            unknown["black" if black else "other_unmatched" if neither else "mixed"] += 1
            unknown["max_black_pixels"] = max(unknown["max_black_pixels"], black)
        prior = b
        captured.append((aligned(a), aligned(b), tag))
    diagnosis = dict(unknown=unknown, worst_clock_bracket_us=max(app.max_span, display.max_span))
    if (folder.parent / "timed-format.txt").is_file():
        failed = [(int(r["begin_us"]), int(r["end_us"]), (int(r["black"]), int(r["neither"])))
                  for r in raw if int(r["drawing"]) == -1]
        diagnosis["point_maps"] = timed_points.audit(folder, "x11", opaque, failed)
    return captured, diagnosis


def lead_markers(folder, config, attempts):
    """Check every request and reply, including expired attempts."""
    streams = [(folder / "lead-requests.txt", b"?"), (folder / "lead-replies.txt", b"!")]
    if "lead_protocol" in config or any(path.exists() for path, _ in streams):
        ensure(config.get("lead_protocol") == "sequential-v1", "Unexpected lead-in protocol")
        for path, token in streams:
            ensure(attempts > 0 and path.is_file() and path.stat().st_size == attempts and
                   path.read_bytes() == token * attempts, "Incomplete or incorrect lead-in markers")


def lead_times(app, external, captures, clips):
    """Audit every pre-play handshake, including expired ones. No filtering by image ID."""
    ensure(len(app) == len(external) >= len(clips) > 0, "Missing lead-in")
    previous_clip = previous_read = previous_ack = previous_begin = 0
    ages = []
    for i, (request, response) in enumerate(zip(app, external), start=1):
        clip, trial, begin, ack = (int(request[k]) for k in ("clip", "trial", "begin_us", "ack_us"))
        read = int(response["read"])
        ensure(i == trial == int(response["trial"]) and previous_read < read <= len(captures),
               "Unmatched lead-in read")
        ensure(1 <= clip <= len(clips) and previous_clip <= clip <= previous_clip + 1,
               "Missing or backward lead-in")
        start = clips[clip-1][0]
        prior_stop = clips[clip-2][1] if clip > 1 else 0
        ensure(max(prior_stop, previous_ack) <= begin <= ack <= start, "Lead-in during active playback")
        # The X11 clock is calibrated to the application's monotonic clock.
        # Its measurement must fit inside this request up to calibration error.
        a, b, _ = captures[read-1]
        ensure(begin - 2_000 <= a < b <= ack + 2_000, "Acknowledged read outside lead-in")
        if clip == previous_clip:
            ensure(begin - previous_begin > 16_000, "Renewed a fresh lead-in")
        if i == len(app) or clip != int(app[i]["clip"]):
            ensure(start - begin <= 16_000, "Expired lead-in")
            ages.append(start - begin)
        previous_clip, previous_read, previous_ack, previous_begin = clip, read, ack, begin
    ensure(len(ages) == len(clips), "Missing final lead-in")
    return dict(clips=len(clips), acknowledgements=len(app),
                renewals=len(app) - len(clips), max_start_age_us=max(ages))


def apply_saved_rule(report, states):
    """An aggregate percentage cannot establish that each affected play was observed."""
    import incident
    states = dict(zip(map(str, incident.AFFECTED), states, strict=True))
    report["saved_pairs"] = states
    report["aggregate_passed"] = report["passed"]
    report["passed"] = report["aggregate_passed"] and all(s == "observed" for s in states.values())


def matches_record(report, recorded):
    """Verify prior fields without adopting a historical aggregate verdict."""
    if ("saved_pairs" in report and "saved_pairs" not in recorded and
            "saved_rule" not in report["configuration"]):
        previous = dict(report)
        del previous["saved_pairs"]
        previous["passed"] = previous.pop("aggregate_passed")
        return previous == recorded
    return report == recorded


def audit(root, plays):
    config = load(root / "transport.json")
    strict = "submission_rule" in config
    if strict:
        ensure(config["submission_rule"] == presentation.SUBMISSION_RULE, "Unknown submission rule")
    gdi = presentation.audit(root, plays, track_submissions=strict)
    if "post_roll" in config or (root / "post-roll.txt").exists():
        ensure(config.get("post_roll") == presentation.POST_ROLL and
               all("post_roll" in section for section in gdi.values()), "Missing final GDI read")
    if "final_slot_us" in config or (root / "final-slot.txt").exists():
        ensure(config.get("final_slot_us") == presentation.SLOT_US and
               all("final_holds" in section for section in gdi.values()), "Missing final drawing durations")
    if "timed_point_format" in config or (root / "timed-format.txt").exists():
        ensure(config.get("timed_point_format") == timed_points.FORMAT and
               (root / "timed-format.txt").is_file(), "Missing or inconsistent timed map format")
    replay.check_reply(root, config, timed=True)
    ensure(config["transport"] in replay.TRANSPORTS and config["full_redraw"] is False and config["plays"] == plays,
           "Unexpected display or workload")
    lines = (root / "x11.log").read_text().splitlines()
    ensure(lines[:1] == [f'MIT-SHM={int(config["transport"] != "copied")}'], "Wrong display transport")
    replay.check_rgb(root, config, lines)
    runner = (root / "runner.sha256").read_text().strip()
    for digest in (config["reader_sha256"], runner):
        ensure(len(digest) == 64 and all(c in "0123456789abcdef" for c in digest), "Missing binary hash")
    code = list(map(int, (root / "codes.txt").read_text().split()))
    ensure(len(code) == 2, "Missing process status")
    result = dict(configuration=config, runner_sha256=runner, process_status=code, gdi=gdi, x11={},
                  passed=code == [0, 0], full_run=plays == 100)
    if "overlay_sha256" in config or (root / "injections.txt").exists():
        # This recording checks the observers. It cannot qualify the renderer,
        # even if they both fail to detect every planted change.
        result["passed"] = False
        result["negative_control"] = True
    raw = table(root / "submissions.csv")
    prior = -1
    scales = presentation.recorded_scales(root)
    if "scales" in config or (root / "scales.txt").exists():
        ensure((root / "scales.txt").exists() and config.get("scales") == list(scales),
               "Mismatched requested and recorded drawing scales")
    for dpi in scales:
        folder = root / str(dpi)
        pacing = gdi[str(dpi)].get("pacing")
        if "minimum_gap_us" in config or pacing is not None:
            ensure(config.get("minimum_gap_us") == 35_000 and pacing is not None,
                   "Missing or inconsistent pacing evidence")
            if pacing["below_35000_us"]:
                result["passed"] = False
        opaque = gdi[str(dpi)]["opaque_probes"]
        art = reference(folder, dpi, opaque)
        captures, diagnosis = samples(folder, opaque, plays)
        ensure(captures and captures[0][0] > prior, "Overlapping X11 observations")
        prior = captures[-1][1]
        submissions = defaultdict(list)
        for row in raw:
            if int(row["dpi"]) == dpi:
                submissions[row["clip"], int(row["play"])].append(
                    tuple(int(row[k]) for k in ("request_us", "submit_us", "stop_us", "drawing")))
        app = folder / "app-leads.csv"
        external = folder / "x11-leads.csv"
        if "lead_limit_us" in config or "lead_protocol" in config or app.exists() or external.exists():
            ensure(config.get("lead_limit_us") == 16_000 and app.is_file() and external.is_file(),
                   "Missing lead-in evidence")
            clips = [(rows[0][0], rows[0][2]) for rows in submissions.values()]
            diagnosis["leads"] = lead_times(
                replay.read_log(app, "clip,trial,begin_us,ack_us"),
                replay.read_log(external, "trial,read"), captures, clips)
            lead_markers(folder, config, diagnosis["leads"]["acknowledgements"])
        report = presentation.inspect_scale(submissions, captures, plays, track_submissions=strict)
        if "post_roll" in config:
            report["post_roll"] = presentation.post_roll(submissions, captures, plays)
        bad = report["unknown_including_warmup"]
        ensure(f"{dpi} DPI {opaque} opaque {len(captures)} X11 reads {bad} unidentified" in lines,
               "X11 log and raw readings disagree")
        report.update(reference_sha256=art, opaque_probes=opaque, **diagnosis)
        result["x11"][str(dpi)] = report
        for observer in (report, gdi[str(dpi)]):
            if strict and observer["missed_submissions"]:
                result["passed"] = False
            if observer["unknown_including_warmup"]:
                result["passed"] = False
            if plays == 100 and not all(group["within_display_limits"] is True for group in
                                         (observer["combined"], *observer["clips"].values())):
                result["passed"] = False
    if result["full_run"] and not result.get("negative_control"):
        import incident
        ensure(config.get("saved_rule", "all-37") == "all-37", "Unexpected Saved requirement")
        apply_saved_rule(result, incident.recorded_pairs(root, result, incident.AFFECTED))
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--wine", action="store_true", help="Create a fresh private display before auditing")
    parser.add_argument("--transport", choices=replay.TRANSPORTS, help="Required for --wine")
    parser.add_argument("--plays", type=int, default=100, help="Shortened trials are smoke checks only")
    parser.add_argument("--all-scales", action="store_true", help="Require 100, 125, 150, 175 and 200 percent")
    args = parser.parse_args()
    if not 1 <= args.plays <= 100 or bool(args.transport) != args.wine:
        parser.error("Specify 1–100 plays. Use --transport only with --wine.")
    root = args.folder.resolve()
    if args.wine:
        replay.wine(root, args.transport, False, plays=args.plays, all_scales=args.all_scales)
    record = audit(root, args.plays)
    if args.all_scales:
        ensure(presentation.recorded_scales(root) == presentation.ALL_SCALES, "Missing intermediate scale trials")
    replay.evidence(root / "dual-presentation.json", record)
    for who in ("gdi", "x11"):
        for scale, report in record[who].items():
            m = report["combined"]
            print(who, scale, "DPI", report["screen_reads"], "reads", report["unknown_including_warmup"],
                  "unknown", m["observed"], "of", m["required"], "visible")
    if not record["full_run"]:
        print("Smoke only. Cannot qualify timing.")
    elif not record.get("negative_control"):
        import incident
        incident.enforce_pairs([record["saved_pairs"][str(n)] for n in incident.AFFECTED])
    ensure(record["passed"], "B06 failed. Preserve both sets of measurements.")
