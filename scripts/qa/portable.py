"""Rehearse three fresh extractions of a trusted developer ZIP under Wine.

These are launches in disposable Wine prefixes. Windows registration,
trust, storage isolation and uninstall checks require the native procedure.
"""
import argparse
from hashlib import sha256
import json
import math
import os
from pathlib import Path, PurePosixPath
import re
import subprocess
import sys
from tempfile import TemporaryDirectory
from zipfile import ZipFile

from summarize import ensure, load
from wine import check_exit

CASES = {"spaces": "Local test 1", "unicode": "Essai été 東京", "readonly": "Locked folder"}
REQUIRED = {"Mirelle.exe", "mirelle-worker.exe", "qpdf.exe", "qpdf30.dll", "SHA256SUMS.txt"}
TITLES = {"idle": "Mirelle · Choose files", "menu": "Mirelle · Choose files",
          "choose": "Choose local PDFs, PNGs or JPEGs", "diagnostics": "Mirelle · Diagnostics"}


def save(path, record):
    with path.open("x", encoding="utf-8") as stream:
        json.dump(record, stream, ensure_ascii=False, indent=2, sort_keys=True)
        stream.write("\n")


def package(kit):
    with ZipFile(kit) as archive:
        names = {}
        for info in archive.infolist():
            path = PurePosixPath(info.filename)
            ensure(path.parts and path.parts[0] == kit.stem and len(path.parts) >= 2 and
                   ".." not in path.parts and str(path) == info.filename and
                   not any(c in info.filename for c in ("\\", ":")), "Unexpected portable file name")
            name = path.relative_to(kit.stem).as_posix()
            ensure(name.casefold() not in {v.casefold() for v in names}, "Ambiguous portable file")
            names[name] = sha256(archive.read(info)).hexdigest()
        ensure(REQUIRED <= names.keys(), "Missing portable payload")
        manifest = archive.read(kit.stem + "/SHA256SUMS.txt").decode().splitlines()
        expected = [code + "  " + file for file, code in names.items() if file != "SHA256SUMS.txt"]
        ensure(sorted(manifest) == sorted(expected), "Portable file digests differ from the manifest")
    return dict(sha256=sha256(kit.read_bytes()).hexdigest(), files=names)


def inventory(folder):
    files = {}
    for path in [folder, *sorted(folder.rglob("*"))]:
        ensure(not path.is_symlink() and (path.is_dir() or path.is_file()), "Unexpected package object")
        files[path.relative_to(folder).as_posix()] = {
            "sha256": sha256(path.read_bytes()).hexdigest() if path.is_file() else None,
            "mode": path.stat().st_mode & 0o777, "modified_ns": path.stat().st_mtime_ns}
    return files


def capture(root, kit):
    ensure(sys.platform.startswith("linux") and os.geteuid() != 0, "Use a standard Linux test account")
    identity = package(kit)
    root.mkdir(parents=True)
    save(root / "package.json", identity)
    for key, subdir in CASES.items():
        print("Fresh portable extraction", key, flush=True)
        out = root / key
        out.mkdir()
        with TemporaryDirectory(prefix="mirelle-zip-") as base:
            dest = Path(base) / subdir
            folder = dest / kit.stem
            with ZipFile(kit) as archive:
                archive.extractall(dest)
            if key == "readonly":
                for path in [*folder.rglob("*"), folder]:
                    executable = path.is_dir() or path.suffix.casefold() in (".exe", ".dll")
                    path.chmod(0o500 if executable else 0o400)
                    ensure(not os.access(path, os.W_OK), "Read-only arrangement did not prohibit writes")
            before = inventory(folder)
            ensure({f: m["sha256"] for f, m in before.items() if m["sha256"]} == identity["files"],
                   "Extraction differs from trusted ZIP")
            save(out / "before.json", before)
            try:
                subprocess.run([sys.executable, Path(__file__).with_name("wine.py"),
                                folder / "Mirelle.exe", out, "--full", "--first-launch"], check=True)
                save(out / "after.json", inventory(folder))
            finally:
                # Restore only the disposable directories for teardown.
                if key == "readonly":
                    for path in [folder, *folder.rglob("*")]:
                        if path.is_dir() and not path.is_symlink():
                            path.chmod(0o700)
        log = (out / "wine.log").read_bytes()
        check_exit(log, key)
        marker = re.findall(rb"wine: created the configuration directory '([^'\r\n]+)'", log)
        ensure(len(marker) == 1, "Missing fresh-prefix evidence")
        token = sha256(marker[0]).hexdigest().encode("ascii")
        with (out / "launcher.log").open("xb") as stream:
            stream.write(log.replace(marker[0], token))
        save(out / "status.json", dict(exit_code=0, folder=subdir, prefix=token.decode("ascii")))
    ensure(identity == package(kit), "Package changed during testing")


def popup(tree):
    """Identify a Mirelle-owned popup at the right click in the private desktop."""
    pattern = (r'^ +(0x[0-9a-f]+) \(has no name\): \("mirelle\.exe" "mirelle\.exe"\)'
               r' +(\d+)x(\d+)[+-]\d+[+-]\d+ +([+-]\d+)([+-]\d+)')
    for xid, w, h, x, y in re.findall(pattern, tree, re.MULTILINE):
        width, height, left, top = map(int, (w, h, x, y))
        if width >= 60 and height >= 60 and left <= 123 < left + width and top <= 705 < top + height:
            return xid
    return None


def capture_digest(path):
    from PIL import Image
    with Image.open(path) as image:
        ensure(image.format == "PNG" and image.size == (1280, 800), "Unexpected desktop capture")
        image.verify()
    with Image.open(path) as image:
        # Hash decoded pixels as well as checking the file structure. Metadata
        # alone must not make a second copy count as a changed window.
        return sha256(image.tobytes()).hexdigest()


def audit(root, kit=None):
    identity = load(root / "package.json")
    ensure(re.fullmatch("[0-9a-f]{64}", identity["sha256"]) and
           REQUIRED <= identity["files"].keys()
           and all(re.fullmatch("[0-9a-f]{64}", s) for s in identity["files"].values()),
           "Invalid package identity")
    if kit:
        ensure(identity == package(kit), "Different portable package")
    timings = {}
    prefixes = set()
    captures = {}
    for key, subdir in CASES.items():
        trial = root / key
        status = load(trial / "status.json")
        ensure(status["exit_code"] == 0 and status["folder"] == subdir, "Incomplete portable session")
        log = (trial / "launcher.log").read_bytes()
        check_exit(log, key)
        prefix = status["prefix"]
        ensure(re.fullmatch("[0-9a-f]{64}", prefix) and prefix not in prefixes and
               log.count(f"wine: created the configuration directory '{prefix}'".encode()) == 1,
               "The Wine prefix was reused or not recorded")
        prefixes.add(prefix)
        before = load(trial / "before.json")
        ensure(before == load(trial / "after.json"), "The application folder changed")
        ensure({f: m["sha256"] for f, m in before.items() if m["sha256"]} == identity["files"],
               "Incorrect portable contents")
        ensure(all(bool(m["mode"] & 0o222) == (key != "readonly") for m in before.values()),
               "Incorrect writable or read-only state")
        screens, trees = {}, {}
        for name, title in TITLES.items():
            text = (trial / (name + ".txt")).read_text(encoding="utf-8")
            ensure(f'"{title}": ("mirelle.exe" "mirelle.exe")' in text, "Missing " + name)
            screens[name] = capture_digest(trial / (name + ".png"))
            trees[name] = text
        ensure(len(set(screens.values())) == len(TITLES), "A window did not change")
        xid = popup(trees["menu"])
        ensure(xid and all(xid + " " not in trees[stage] for stage in ("idle", "choose", "diagnostics")),
               "Menu did not open and close")
        ensure(TITLES["choose"] not in trees["diagnostics"], "Picker did not close")
        captures[key] = screens
        clock = trial / "first-launch.json"
        if clock.is_file():
            t = load(clock)
            ensure(set(t) == {"setup_ms", "reader_ms", "picker_ms"}
                   and all(type(v) in (int, float) and math.isfinite(v) and v > 0 for v in t.values())
                   and t["reader_ms"] < t["picker_ms"], "Invalid launch clock")
            timings[key] = t
    ensure(not timings or timings.keys() == CASES.keys(), "Incomplete launch clocks")
    return dict(zip_sha256=identity["sha256"], files=len(identity["files"]), prefixes=len(prefixes),
                captures=captures, **({"first_launch": timings} if timings else {}))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--wine", action="store_true")
    mode.add_argument("--audit", action="store_true")
    parser.add_argument("--kit", type=Path, help="Trusted ZIP built from this source tree")
    args = parser.parse_args()
    root = args.folder.resolve()
    if args.wine:
        if not args.kit:
            parser.error("--wine requires --kit")
        from benchmark import exclusive_trial
        with exclusive_trial():
            capture(root, args.kit.resolve(strict=True))
        report = audit(root, args.kit)
        ensure("first_launch" in report, "No first-launch observations")
        save(root / "report.json", report)
    result = audit(root, args.kit)
    ensure(result == load(root / "report.json"), "Fresh launch evidence changed")
    print(result["prefixes"], "fresh prefixes,", result["files"], "unchanged files per extraction")

    if "first_launch" in result:
        for key, timing in result["first_launch"].items():
            print(key, timing)
        ensure(all(t["picker_ms"] <= 2000 for t in result["first_launch"].values()),
               "First launch to working picker exceeded two seconds")
