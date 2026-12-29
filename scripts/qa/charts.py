"""Prepare the offline review charts from verified measurements.

The charts carry only aggregate data. Every value in a row has the same
unit, boundary and denominator. Keep failed measured sessions in the chart.
"""
from math import isfinite

from presentation import ALL_SCALES, SCALES
from summarize import ensure, load


def series(name, limit, measurements, count, key="p95"):
    observations = list(measurements)
    ensure(observations and all(r["n"] == count for r in observations), f"Incomplete test for {name}")
    numbers = [r[key] for r in observations]
    ensure(all(0 < v <= r["max"] and isfinite(v) for v, r in zip(numbers, observations)),
           f"Invalid measurement for {name}")
    return [name, limit, numbers]


def section(key, title, rows, note):
    return dict(key=key, title=title, rows=rows, note=note)


def files(summary, prefix):
    rows = []
    for name, suite, case, measure, limit in (
        ("Merge 9 pages", "small", "merge", "job_ms", 2000),
        ("Split into 3 files", "small", "split", "job_ms", 2000),
        ("Extract 3 pages", "small", "extract", "job_ms", 2000),
        ("PNG, 2 MP", "images", "png2", "job_ms", 3000),
        ("JPEG comparison, 12 MP", "images", "jpg12", "comparison_ms", 2000),
        ("JPEG crop, 12 MP", "images", "jpg12", "crop_ms", 250),
    ):
        data = summary[prefix + "-" + suite]
        sessions = [s["cases"][case][measure] for s in data["sessions"]]
        ensure(data["build"]["system"] == "Linux" and len(sessions) == 3,
               f"Need three Linux sessions for {name}")
        rows.append(series(name, limit, sessions, 30))
    left, right = [summary[prefix + "-" + suite]["build"] for suite in ("small", "images")]
    for key in ("worker_sha256", "corpus_sha256", "harness_sha256"):
        ensure(left[key] == right[key], f"Different {key} in workload trials")
    return section("linux", "File work · Linux", rows,
                   "Three sessions with 30 measured jobs per case. Save timings exclude intake and human review. "
                   "JPEG comparison includes preparing a candidate and both fit views. Crop timing starts from staged files.")


def edit_record(path):
    """When the event logs are present, verify that the chart describes those very events."""
    import summarize
    from wine import check_trial
    root = path.parent
    check_trial(root)
    result = load(path)
    if any((root / k).is_dir() for k in ("ui", "keyboard", "paste")):
        for name, observed in (
            ("ui", summarize.ui(root / "ui")),
            ("keyboard", summarize.keyboard(summarize.table(root / "keyboard/keys.csv"))),
            ("paste", summarize.paste(summarize.table(root / "paste/paste.csv"))),
        ):
            ensure(result.get(name) == observed, f"Editor data disagrees with the {name} events")
    return result


def controls(tests, launch):
    samples = []
    ensure(tests, "No editor runs")
    for key, name in [("move", "Move in a list of 100"), ("valid", "1,000 valid spans"),
                      ("invalid", "1,000 spans with an error")]:
        samples.append((name, [t["ui"]["input_ms"][key] for t in tests]))
    full = any("paste" in t or "keyboard" in t for t in tests)
    if full:
        sizes = ("1", "10", "100", "500", "1000")
        ensure(all("paste" in t and set(t.get("keyboard", {})) == set(sizes) for t in tests),
               "Short editing trial")
        for k, name in (("total_ms", "Paste 1,000 spans"), ("undo_ms", "Undo paste")):
            samples.append((name, [t["paste"][k] for t in tests]))
        for size in sizes:
            length = "1 span" if size == "1" else f"{int(size):,} spans"
            for k, name in (("comma", "Comma"), ("backspace", "Backspace")):
                samples.append((f"{name} · {length}", [t["keyboard"][size][k]["total_ms"] for t in tests]))
    rows = [series(name, 50, groups, 100) for name, groups in samples]
    result = section("wine", "Editing · Wine", rows, "")
    if full:
        ensure(all(isfinite(r["max"]) for _, groups in samples for r in groups), "Invalid edit maximum")
        peaks = [max(groups[i]["max"] for _, groups in samples) for i in range(len(tests))]
        result["peak_row"] = len(rows)
        rows.append(["Longest action · max", 100, peaks])
        result["overruns"] = [[i + 1, name, groups[i]["max"]] for i in range(len(tests))
                              for name, groups in samples if groups[i]["max"] > 100]
    if launch:
        rows.append(series("Warm launch to picker", 500, [launch["warm_to_picker_ms"]["all"]], 50))
    note = ("100 events per action in each session. The two replacement tests update the entire expression. "
            "Longest action checks all 1,500 events per session. Expand it to see which actions exceeded 100 ms."
            if full else "Each editing case covers 100 events. Edits replace the full expression.")
    if launch:
        note += " The picker trial uses 50 warm restarts."
    result["note"] = note
    return result


def startups(profiles, candidate):
    ensure(profiles["lane"] == "Wine" and profiles["builds"]["release"]["zip_sha256"] == candidate,
           "Launch trials do not match the portable build")
    sessions = profiles["sessions"]
    ensure(len(sessions) == 3, "Expected three launch trials")
    rows = []
    for build, metric, label in (
        ("release", "window_ms", "Open the reader"),
        ("release", "picker_ms", "Open the picker"),
        ("still", "picker_ms", "Still reader · picker"),
        ("release-plain", "picker_ms", "Standard build · picker"),
        ("release-small", "picker_ms", "Size build · picker"),
    ):
        rows.append(series(label, 500, (s[build][metric] for s in sessions), 50))
    return section("startup", "Startup · Wine", rows,
                   "50 warm restarts per build in each of three sessions, in shuffled order. The first two rows "
                   "use this ZIP. Picker times include startup and a response through the reader or a tray event.")


def display(presentation):
    rows = []
    visible, submitted, requested = 0, 0, 0
    unknown = 0
    total_unknown = 0
    scales = tuple(map(str, ALL_SCALES if len(presentation) > len(SCALES) else SCALES))
    ensure(set(presentation) == set(scales), "Incomplete animation scale series")
    complete = all("unknown_including_warmup" in presentation[dpi] for dpi in scales)
    checked = []
    for dpi in scales:
        section_data = presentation[dpi]
        scale_unknown = 0
        for name, title in (("Look", "Look up"), ("Turn", "Turn a page"), ("Saved", "Save")):
            data = section_data["clips"][name]
            ensure(data["plays"] == 100 and data["required"] == {"Look": 200, "Turn": 600, "Saved": 800}[name] and
                   data["observed"] == data["display_abs_us"]["n"] and
                   data["observed"] <= data["submitted"] <= data["required"] and data["observed"] > 0,
                   "Incomplete screen capture")
            visible += data["observed"]
            submitted += data["submitted"]
            requested += data["required"]
            scale_unknown += data["unrecognized_samples"]
            checked.append(data.get("within_display_limits"))
            label = f"{title} · {int(dpi) * 100 // 96}%"
            _, limit, values = series(label, 35_000, [data["display_abs_us"]], data["observed"])
            rows.append([label, limit / 1_000, [v / 1_000 for v in values]])
        extra = section_data.get("unknown_including_warmup", scale_unknown)
        ensure(0 <= scale_unknown <= extra, "Missing unknown readings from the full recording")
        unknown += scale_unknown
        total_unknown += extra
    ensure(requested == 1600 * len(scales), "Unexpected number of requested frames")
    status = (f"Failed with {total_unknown:,} unidentified reads, including {unknown:,} during measured playback. "
              if total_unknown else "No unidentified reads, including warm-up. " if complete
              else "No unidentified reads during measured playback. ")
    if False in checked and not total_unknown:
        status += "At least one clip missed the display criteria. "
    pace = [data["pacing"] for data in presentation.values() if "pacing" in data]
    if pace:
        ensure(len(pace) == len(scales) and all(
            0 <= row["below_35000_us"] <= row["intervals"] and row["intervals"] > 0 and
            row["minimum_us"] > 0 and (row["minimum_us"] < 35_000) == bool(row["below_35000_us"])
            for row in pace), "Invalid submission intervals")
        shortest = min(t["minimum_us"] for t in pace) / 1_000
        missed = sum(t["below_35000_us"] for t in pace)
        if missed:
            status += f"Failed pacing. {missed:,} intervals fell below 35 ms. "
        status += f"The shortest gap between submissions within a clip was {shortest:.3f} ms. "
    return section("display", "Animation · Wine", rows, status +
                   f"The app submitted {submitted:,} of {requested:,} expected changes. "
                   f"An independent observer recognized {visible:,} of {requested:,}. "
                   "Each clip ran 100 times per scale. The bars show absolute timing error for recognized changes. "
                   "A separate completeness target requires at least 99% of expected frames.")


def paired_playback(shared, copied):
    """Compare the same clip on each transport without combining the two readers."""
    reference = shared["configuration"]
    ensure(shared["runner_sha256"] == copied["runner_sha256"] and
           copied["configuration"] == dict(reference, transport="copied") and
           reference["transport"] == "shared" and reference["plays"] == 100 and
           reference["x11_reply"] and not reference["full_redraw"] and
           tuple(reference["scales"]) == SCALES, "Mismatched animation recordings")
    for dpi in map(str, SCALES):
        ensure(shared["x11"][dpi]["reference_sha256"] == copied["x11"][dpi]["reference_sha256"],
               "Playback uses different drawings")
    charts = []
    for reader in ("gdi", "x11"):
        combined, notes = [], []
        for name, trial in (("Shared", shared), ("Copied", copied)):
            group = trial[reader]
            ensure(trial["full_run"] and set(group) == set(map(str, SCALES)), "Missing measured playback")
            measured = display(group)
            if not combined:
                combined = measured["rows"]
            else:
                for row, other in zip(combined, measured["rows"], strict=True):
                    ensure(row[:2] == other[:2], "Mismatched animation clips")
                    row[2].extend(other[2])
            clips = [clip for scale in group.values() for clip in scale["clips"].values()]
            sent = sum(clip["submitted"] for clip in clips)
            seen = sum(clip["observed"] for clip in clips)
            bad = sum(scale["unknown_including_warmup"] for scale in group.values())
            total = sum(scale["screen_reads"] for scale in group.values())
            for scale in group.values():
                recognized = sum(clip["observed"] for clip in scale["clips"].values())
                ensure(scale["screen_reads"] >= recognized + scale["unknown_including_warmup"],
                       "Impossible screen read count")
            met = not bad and all(clip["within_display_limits"] is True and
                                  clip["display_abs_us"]["p95"] <= 35_000 and
                                  clip["observed"] >= 0.99 * clip["required"] for clip in clips)
            if any(scale.get("pacing", {}).get("below_35000_us", 0) for scale in group.values()):
                met = False
            ensure(not trial["passed"] or met, "Passing playback contradicts the data")
            status = "passed" if trial["passed"] else "failed"
            notes.append(f"{name} display {status} the two-reader test. Mirelle submitted {sent:,} of 3,200 changes. "
                         f"{reader.upper()} saw {seen:,} and recorded {bad:,} unidentified reads out of {total:,}.")
        notes.append("Each clip ran 100 times per scale. The bars show the larger p95 timing error. "
                     "Expand a row for both display paths. Read counts include warm-up.")
        result = section("display-" + reader, "Animation · " + reader.upper(), combined, " ".join(notes))
        result["labels"] = ["Shared", "Copied"]
        charts.append(result)
    return charts


def display_history(trials, history=None, *, retest=None):
    """Keep the worst clip per reader, scale and session. Never pool percentiles."""
    ensure(len(trials) > 1, "Need two or more recordings for playback history")
    labels, failed, references = [], [], set()
    rows = {(dpi, reader): [] for dpi in ALL_SCALES for reader in ("gdi", "x11")}
    changes = {key: [] for key in rows}
    for index, (name, trial) in enumerate(trials, 1):
        config = trial["configuration"]
        ensure(trial["full_run"] and config["plays"] == 100 and tuple(config["scales"]) == ALL_SCALES
               and config["transport"] in ("shared", "copied") and config["x11_reply"]
               and not config["full_redraw"], "History requires full five-scale recordings")
        label = f"{name}, {config['transport']}"
        ensure(label not in labels and name.strip(), "Missing or repeated recording label")
        labels.append(label)
        if not trial["passed"]:
            failed.append(str(index))
        for reader in ("gdi", "x11"):
            display(trial[reader])  # Validate counts, timing and pacing before comparing.
        references.add(tuple(trial["x11"][str(dpi)]["reference_sha256"] for dpi in ALL_SCALES))
        for (dpi, reader), values in rows.items():
            group = trial[reader][str(dpi)]
            ensure(set(group["clips"]) == {"Look", "Turn", "Saved"}, "Missing or unexpected timed clip")
            details = []
            for gesture in ("Look", "Turn", "Saved"):
                clip = group["clips"][gesture]
                planned, sent, observed = (clip[k] for k in ("required", "submitted", "observed"))
                ensure(all(type(x) is int for x in (planned, sent, observed)), "Non-integer change count")
                ensure(sent == trial["gdi"][str(dpi)]["clips"][gesture]["submitted"],
                       "Readers disagree on the number of submitted drawings")
                ensure(not trial["passed"] or 100 * observed >= 99 * planned,
                       "A passing recording missed its visibility target")
                details.append([gesture, planned, sent, observed])
            changes[dpi, reader].append(details)
            worst = max(clip["display_abs_us"]["p95"] for clip in group["clips"].values())
            ensure(not trial["passed"] or (worst <= 35_000 and group["unknown_including_warmup"] == 0),
                   "A passing recording contradicts its timing or pixel evidence")
            values.append(worst / 1000)
    ensure(len(references) == 1, "Recordings have different reference drawings")
    def sessions(indices):
        return "Session " + indices[0] if len(indices) == 1 else "Sessions " + ", ".join(indices)

    verdict = (sessions(failed) + " missed a timing, coverage or image check. " if failed
               else "Every recording passed the timing, coverage and image checks. ")
    if history is not None:
        ensure(len(history) == len(trials) and all(len(plays) == 37 for plays in history),
               "Missing Saved transitions in the history chart")
        misses = [str(i) for i, plays in enumerate(history, 1) if plays.count("observed") != 37]
        verdict += (sessions(misses) + " failed the separate check of all 37 Saved transitions at 200%. "
                    "Open Gestures to inspect each missed pair. " if misses else
                    "Both readers saw all 37 Saved transitions at 200% in every session. ")
    result = section("display-history", "Display history",
                     [[f"{dpi * 100 // 96}% · {reader.upper()}", 35, values]
                      for (dpi, reader), values in rows.items()],
                     verdict + "Each value is the highest timing error p95 across Look, Turn and Saved in "
                     "one session. Expand a row to compare the timings and count any missed changes. "
                     "These runs used the same drawings. Host load varied between sessions.")
    if retest is not None:
        def digest(value):
            ensure(isinstance(value, str) and len(value) == 64 and set(value) <= set("0123456789abcdef"),
                   "Missing or malformed display test executable hash")
            return value

        this_build = digest(retest)
        hashes = [digest(trial.get("runner_sha256")) for _, trial in trials]
        result["retest"] = this_build
        result["runners"] = hashes
        labels = [label + (" · retest build" if runner == this_build else " · other build")
                  for label, runner in zip(labels, hashes, strict=True)]
    result["labels"] = labels
    result["changes"] = list(changes.values())
    return result


def chart(summary, options, candidate, *, history=None):
    result = [files(summary, options.prefix)]
    tests = [edit_record(p) for p in options.edit_runs] if options.edit_runs else [
        {"ui": summary["ui"] if "ui" in summary else summary["stats"],
         **{k: summary[k] for k in ("paste", "keyboard") if k in summary}}]
    result.append(controls(tests, None if options.profiles else summary[options.launch]))
    if options.profiles:
        result.append(startups(load(options.profiles), candidate))
    if options.observed:
        measured = load(options.observed)
        if getattr(options, "copied_retest", None):
            ensure(options.observed.resolve() == (options.incident[1] / "dual-presentation.json").resolve(),
                   "The chart must show the exact shared retest in the incident comparison")
            result.extend(paired_playback(measured, load(options.copied_retest / "dual-presentation.json")))
        elif "x11" in measured:
            ensure(measured["full_run"] and measured["configuration"]["plays"] == 100 and
                   set(measured["gdi"]) == set(measured["x11"]) ==
                   set(map(str, measured["configuration"].get("scales", SCALES))),
                   "Need all plays at every requested scale for the two-reader chart")
            for source in ("gdi", "x11"):
                group = display(measured[source])
                group["key"] = "display-" + source
                group["title"] = "Animation · " + source.upper()
                if not measured["passed"]:
                    group["note"] = "The combined test failed. " + group["note"]
                group["note"] += " This replay ran on a private Wine display. See the separate stress test under Gestures."
                result.append(group)
        else:
            result.append(display(measured))
    if getattr(options, "display_history", None):
        ensure(len({path.resolve() for _, path in options.display_history}) == len(options.display_history),
               "Repeated display recording")
        retest = None
        if history is not None:
            retest = (options.incident[1] / "runner.sha256").read_text(encoding="ascii").strip()
        result.append(display_history([(name, load(path)) for name, path in options.display_history],
                                      history, retest=retest))
    return result
