"""Build an offline review of a measured 0.1.1 preview using only QA artifacts.

No executable is embedded. Use only captures from the supplied synthetic tests.
"""
import argparse
import base64
import csv
import hashlib
import io
import json
from pathlib import Path
import re
import sys
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED

from cases import records
from charts import chart
from verify_install import verify

TEMPLATES = Path(__file__).with_name("review")
GALLERY = [
    ("01-choose", "Choose a task", "Add the appendix, report and cover in any order. Keep each occurrence visible before merging."),
    ("15-drop", "Cancel while files open", "When you add files, you can cancel while Mirelle prepares local storage, before she counts the pages."),
    ("02-merge", "Put pages in order", "Move the cover to the top. Check that the report runs from page 2 to page 7 and the appendix starts at 8."),
    ("04-split", "Split at two cuts", "Enter 7, then 1. The three ranges cover the packet once. All three files go into one new folder."),
    ("05-extract", "Extract pages", "The order you enter is the order you get. Correct mistakes here and approve any repeated pages before saving."),
    ("05b-range", "Correct a long list", "Press Enter to select the invalid item. Here the range at item 513 goes backwards. Correct it to enable saving."),
    ("06-compression", "Compress a PDF", "Start with a structural pass. Recompressing photos can change detail and requires a separate choice."),
    ("07-images", "Optimize images", "Keep PNG pixel values intact. The default JPEG quality is 85. Higher quality can still lose detail."),
    ("07b-consent", "Review image loss", "A JPEG needs explicit approval. The scrollable paper keeps the actions within reach on small screens."),
    ("12-paired", "Compare both views", "Pan and magnify the same area on both sides. This test uses matching color swatches and a list of 20 rows."),
    ("13-after", "Inspect a detail", "A single pane gives the compressed version more room. Switch views without losing the selected crop."),
    ("14-skipped", "Review skipped files", "A result that does not save space stays out of the output. Its row explains the decision."),
    ("03-cancel", "Keep the draft", "Check the decision before discarding work. Escape returns to the draft."),
    ("08-error", "Resolve an error", "The message explains the available next step. A file problem never grants permission to replace an original."),
    ("09-saved", "Find the result", "Open the containing folder or dismiss the completed group. The remaining group stays in the draft."),
    ("10-diagnostics", "Check diagnostics", "Review local error codes and counts. Extra detail requires consent and lasts for this session only."),
    *[(f"11-scale-{dpi}", f"Scale to {100*dpi//96}%", "A synthetic file list checks long names, mixed scripts, focus and button reach at this drawing scale.")
      for dpi in (96, 120, 144, 168, 192)],
]
POSES = [
    ("read", "Reading", "Mirelle rests on her books. There is no idle animation."),
    ("look", "Looking up", "An accepted drag over the reader lifts her gaze."),
    ("turn", "Turning a page", "Accepting files starts a single page turn. The last drawing stays visible while you edit."),
    ("work", "Working", "The pen pauses over the page. Progress and Cancel live in the paper."),
    ("saved", "Saved", "After a successful save, Mirelle closes and reopens the book once. The result stays on screen."),
    ("attention", "Attention", "The reader looks toward a message you can act on. There is no shaking or flashing."),
]


def data(binary, mime="image/png"):
    return f"data:{mime};base64," + base64.b64encode(binary).decode("ascii")


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def sample_results(folder, candidate):
    inventory = verify(folder)
    payload = io.BytesIO()
    with ZipFile(payload, "w", compression=ZIP_DEFLATED) as z:
        def add(name, contents):
            entry = ZipInfo("Mirelle examples/" + name, (2000, 1, 1, 0, 0, 0))
            entry.external_attr = 0o100644 << 16
            z.writestr(entry, contents, compress_type=ZIP_DEFLATED)
        add("Read me.txt", (
            "Mirelle preview 0.1.1   /   Synthetic Windows worker results\r\n\r\n"
            "Start with Results/packet.pdf. Compare the cover, report and appendix with the supplied inputs. "
            "Check pages 1, 8 and 9 in packet-extract.pdf. The repeated extraction is 8, 9, 1, 8. "
            "The three split files contain 1, 6 and 2 pages.\r\n\r\n"
            "The Windows worker ran directly under Wine 10 with the packaged engine and the JPEG fallback. "
            "Each later PDF operation used the newly merged packet. The Windows desktop broker, installer and "
            "AppContainer were outside this test. Publication and access controls need separate qualification.\r\n\r\n"
            "The source kit includes scripts/qa/win_engine.py and scripts/qa/verify_install.py. "
            "Verification uses independent readers. Bytes and digests identify these particular outputs. "
            "Generated document identifiers can vary across runs.\r\n\r\n"
            f"SHA-256 of the matching portable ZIP\r\n{candidate}\r\n"
        ).encode())
        add("Checks.json", (json.dumps(inventory, indent=2) + "\n").encode())
        for name, details in inventory.items():
            content = (folder / name).read_bytes()
            if hashlib.sha256(content).hexdigest() != details["sha256"]:
                raise ValueError("The example changed during verification.")
            add("Results/" + name, content)
    return payload.getvalue()


def scenes(art, captures):
    with (art / "clips.csv").open(encoding="utf-8", newline="") as file:
        frames = list(csv.DictReader(file))
    result = []
    for name, title, text in POSES:
        rows = [row for row in frames if row["tag"] == name]
        if ([int(row["frame"]) for row in rows] != list(range(len(rows))) or
                any(row["milliseconds"] != "100" for row in rows) or
                [row["hold"] for row in rows] != ["false"] * (len(rows) - 1) +
                ["false" if name == "saved" else "true"]):
            raise ValueError(f"Check the frame sheet for {name}")
        result.append(dict(name=name, title=title, text=text,
                           images=[data((art / f"{name}-{row['frame']}.png").read_bytes()) for row in rows]))
    if sum(len(row["images"]) for row in result) != len(frames) or len(frames) != 19:
        raise ValueError("Incomplete frame inventory")
    if result[4]["images"][-1] != result[0]["images"][0]:
        raise ValueError("Saving must end on the reading pose")
    gallery = []
    for name, title, text in GALLERY:
        capture, = [location / (name + ".png") for location in captures if (location / (name + ".png")).is_file()]
        gallery.append(dict(title=title, text=text, image=data(capture.read_bytes())))
    return result, gallery


def match_drawings(poses, reference):
    """Compare the actual embedded PNGs with the test program's 200% bitmaps."""
    from PIL import Image
    with reference.open("rb") as source:
        for pose in poses:
            for index, url in enumerate(pose["images"]):
                raw = base64.b64decode(url.removeprefix("data:image/png;base64,"), validate=True)
                with Image.open(io.BytesIO(raw), formats=["PNG"]) as png:
                    # The Windows surface stores premultiplied blue, green, red, alpha.
                    pixels = png.convert("RGBA").convert("RGBa").tobytes("raw", "BGRa")
                    if png.size != (384, 384) or source.read(len(pixels)) != pixels:
                        raise ValueError(f"Artwork differs from the retest at {pose['name']} frame {index + 1}")
        if source.read(1):
            raise ValueError("The retest contains extra artwork")


def match_retests(root, detail):
    """Bind the unmodified side of the control to both displayed recordings."""
    for path, trace in (("shared", detail), ("copied", detail["copied"])):
        trial = root / ("timed-" + path)
        if (trace["transport"] != path or
                digest(trial / "samples.csv") != trace["retest_sha256"] or
                digest(trial / "192/x11.csv") != trace["x11_sha256"]):
            raise ValueError(f"The {path} control uses different clean observations from the Saved comparison")


def detection(folders, detail):
    """Recheck the two readers and their input before showing the per-play counts."""
    import saved
    root, shared, copied = folders
    match_retests(root, detail)
    test = saved.check(root, run=False, timed=True, all_scales=False)
    clean = test["runs"]["timed-shared"]
    if clean["pair"] != detail["stress"]["pair_sha256"] or clean["runner"] != detail["stress"]["runner_sha256"]:
        raise ValueError("Different Saved drawings or test program in the control experiment")
    trials = {"shared": shared, "copied": copied}
    if all(trials[p].resolve() == (root / ("control-" + p)).resolve() for p in saved.PATHS):
        controls = test["controls"]
        saved.compare_controls(test["runs"], controls, 100)
    else:
        controls = saved.check_controls(root, test["runs"], trials, run=False, plays=100)
    return {path: {reader: details["by_play"] for reader, details in trial["observers"].items()}
            for path, trial in controls.items()}


def build(options):
    candidate = digest(options.zip)
    example_bytes = sample_results(options.examples, candidate)
    poses, gallery = scenes(options.art, options.captures)
    tests = records()
    csvfile = io.StringIO(newline="")
    w = csv.DictWriter(csvfile, fieldnames=tests[0])
    w.writeheader()
    w.writerows(tests)
    summary = json.loads(options.summary.read_text(encoding="utf-8"))
    dataset = dict(poses=poses, screens=gallery, tests=tests)
    history = None
    if options.incident:
        from incident import additional_pairs, both_displays, export, trace
        sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "pack"))
        from artwork import check_package
        reference = options.incident[1] / "192/reference.bgra"
        match_drawings(poses, reference)
        embedded = check_package(options.zip, reference)
        if candidate != embedded["package_sha256"]:
            raise ValueError("The package changed while checking its artwork")
        detail = (both_displays(*options.incident, options.copied_retest, options.stress, options.redraw)
                  if options.copied_retest else trace(*options.incident, options.stress))
        detail["download"] = data(export(detail), "text/csv")
        detail["embedded"] = embedded
        if getattr(options, "display_history", None):
            history = [additional_pairs(path, detail["reads"]) for _, path in options.display_history]
            detail["history"] = history
        if getattr(options, "point_replays", None):
            from pair_points import compare
            detail["points"] = compare(options.point_replays)
            if detail["points"]["pair"] != detail["stress"]["pair_sha256"]:
                raise ValueError("The mapped failures use different drawings")
        if getattr(options, "fault_tests", None):
            detail["detection"] = detection(options.fault_tests, detail)
        if getattr(options, "exact_screen", None):
            from exact_rgb import check
            exact = check(options.incident[0], options.exact_screen)
            if exact["reference_sha256"] != embedded["reference_sha256"] or exact["original_sha256"] != detail["initial_sha256"]:
                raise ValueError("The exact RGB trial used a different drawing set or original run")
            exact["download"] = data(export(exact), "text/csv")
            detail["exact"] = exact
        if getattr(options, "renderer_controls", None):
            import renderer_controls
            results = renderer_controls.audit(options.renderer_controls)
            csv_data = export(results)
            saved = json.loads((options.exact_screen / "saved.json").read_bytes())
            rapid = saved["runs"]["rapid-shared"]
            if (results["runner"] != detail["exact"]["runner_sha256"] or
                    results["pair"] != embedded["saved_11_12_sha256"] or
                    any(results[k] != rapid[k] for k in ("runner", "reader", "pair")) or
                    results != json.loads((options.renderer_controls / "controls.json").read_bytes()) or
                    csv_data != (options.renderer_controls / "Mirelle-renderer-controls.csv").read_bytes()):
                raise ValueError("Renderer controls do not match the five-scale test and the packaged drawings")
            detail["renderer"] = dict(results, download=data(csv_data, "text/csv"))
        if getattr(options, "result_windows", None):
            from result_pairs import check
            windows = check(options.incident[0], *options.result_windows, reference)
            if (windows["references"] != embedded["reference_sha256"] or
                    windows["original_sha256"] != detail["initial_sha256"] or
                    [(r["play"], r["csv_row"]) for r in windows["reads"]] !=
                    [(r["play"], r["csv_row"]) for r in detail["reads"]]):
                raise ValueError("Result-window evidence does not match the incident and packaged drawings")
            windows["download"] = data(export(windows), "text/csv")
            detail["windows"] = windows
        dataset["incident"] = detail
    dataset["chart"] = chart(summary, options, candidate, history=history)
    values = {
        "styles": (TEMPLATES / "style.css").read_text(encoding="utf-8"),
        "script": (TEMPLATES / "review.js").read_text(encoding="utf-8"),
        "data": json.dumps(dataset, ensure_ascii=False, separators=(",", ":"), allow_nan=False).replace("<", "\\u003c"),
        "sample": data(options.samples.read_bytes(), "application/zip"),
        "examples": data(example_bytes, "application/zip"),
        "csv": data(csvfile.getvalue().encode("utf-8-sig"), "text/csv"),
        "hash": candidate,
    }
    template = (TEMPLATES / "index.html").read_text(encoding="utf-8")
    if set(re.findall(r"@@([a-z]+)@@", template)) != values.keys():
        raise ValueError("Missing or unused template inputs")
    content = re.sub(r"@@([a-z]+)@@", lambda m: values[m[1]], template)
    options.out.mkdir(parents=True, exist_ok=True)
    (options.out / "Mirelle-examples.zip").write_bytes(example_bytes)
    (options.out / "Mirelle-0.1.1-review.html").write_text(content, encoding="utf-8", newline="\n")
    print(f"Offline guide ready. {len(tests)} cases, {len(poses)} gestures, {len(gallery)} screens. ZIP digest {candidate}")


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    for argument in ("zip", "examples", "samples", "art", "summary", "out"):
        ap.add_argument("--" + argument, type=Path, required=True)
    ap.add_argument("--captures", type=Path, required=True, nargs="+")
    ap.add_argument("--prefix", default="run")
    ap.add_argument("--launch", default="launch")
    ap.add_argument("--edit-runs", type=Path, nargs="+", help="Ordered full editor summaries")
    ap.add_argument("--profiles", type=Path, help="Three-session launch comparison summary")
    ap.add_argument("--observed", type=Path, help="Complete B06 observed presentation summary")
    ap.add_argument("--display-history", action="append", nargs=2, metavar=("LABEL", "SUMMARY"),
                    help="Repeat for each five-scale timing session to compare")
    ap.add_argument("--incident", type=Path, nargs=2, metavar=("ORIGINAL", "RETEST"),
                    help="Include all 37 readings from the first B06 failure and a full two-reader retest")
    ap.add_argument("--stress", type=Path, nargs="+", help="No-reply control followed by all fixed repeats")
    ap.add_argument("--copied-retest", type=Path, help="Show both the shared and copied display timings")
    ap.add_argument("--redraw", type=Path, nargs="+", help="Full copied redraw and all changed-area runs")
    ap.add_argument("--point-replays", type=Path, nargs=8, metavar="DIR",
                    help="Shared control, three fixes, copied control, three fixes with failure maps")
    ap.add_argument("--fault-tests", type=Path, nargs=3, metavar=("CLEAN", "BLACK", "MIXED"),
                    help="Full Saved regression and both 37-play timed fault recordings")
    ap.add_argument("--result-windows", type=Path, nargs=2, metavar=("SHARED", "COPIED"),
                    help="Include complete 200% result-window recordings for the same 37 plays")
    ap.add_argument("--exact-screen", type=Path, help="Full five-scale recording with all four fault tests")
    ap.add_argument("--renderer-controls", type=Path, help="Exact multicore controls using the same playback test")
    opts = ap.parse_args()
    if opts.renderer_controls and not opts.exact_screen:
        ap.error("--renderer-controls requires --exact-screen")
    if opts.display_history:
        opts.display_history = [(name, Path(path)) for name, path in opts.display_history]
    if (opts.stress or opts.copied_retest) and not opts.incident:
        ap.error("--stress and --copied-retest require --incident")
    if opts.redraw and not opts.copied_retest:
        ap.error("--redraw requires --copied-retest")
    if opts.point_replays and not (opts.stress and opts.redraw):
        ap.error("--point-replays requires both --stress and --redraw")
    if opts.fault_tests and not (opts.stress and opts.copied_retest):
        ap.error("--fault-tests requires --stress and --copied-retest")
    if opts.exact_screen and not opts.copied_retest:
        ap.error("--exact-screen requires --copied-retest")
    if opts.result_windows and not opts.copied_retest:
        ap.error("--result-windows requires --copied-retest")
    build(opts)
