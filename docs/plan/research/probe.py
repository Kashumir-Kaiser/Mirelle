"""Reproduce the design-stage codec comparison on synthetic files only.

Run from the checkout with local CLIs on PATH. The only output is a JSON report
on stdout. All working files live in an isolated temporary directory.
"""

import hashlib
import io
import json
import platform
import random
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

import PIL
import pymupdf
import reportlab
from PIL import Image, PngImagePlugin
from reportlab.lib.utils import ImageReader
from reportlab.pdfgen import canvas

SEED = 4101
ROUNDS = 12
STRUCTURE = ("--object-streams=generate", "--recompress-flate")
PDF = {
    "default": STRUCTURE,
    "level9": (*STRUCTURE, "--compression-level=9"),
    "lossy75": (*STRUCTURE, "--optimize-images", "--jpeg-quality=75"),
}
PNG = {f"preset{n}": ("--nx", "-t", "1", "-o", str(n)) for n in (0, 1, 2)}


def run(*args, data=b""):
    return subprocess.run(
        args, input=data, capture_output=True, check=True, timeout=60
    ).stdout


def require(condition, name):
    if not condition:
        raise ValueError(name)


def fixtures(folder):
    rng = random.Random(SEED)
    ppm = b"P6\n1024 768\n255\n" + rng.randbytes(1024 * 768 * 3)
    jpeg = run("cjpeg", "-quality", "95", data=ppm)
    for name, count in (("packet", 9), ("ledger", 80), ("noise", 1)):
        path = folder / f"{name}.pdf"
        doc = canvas.Canvas(str(path), pagesize=(540, 720), invariant=1, pageCompression=1)
        for page in range(count):
            doc.drawString(30, 680, f"Mirelle {name} page {page + 1} of {count}")
            if name == "noise":
                doc.drawImage(ImageReader(io.BytesIO(jpeg)), 14, 150, 512, 384)
            if name == "ledger":
                for row in range(50):
                    doc.drawString(30, 650 - row * 12, f"Row {row:02}  |  {rng.randrange(10000):04}  |  Reading room")
            doc.showPage()
        doc.save()
        yield path, PDF
    path = folder / "alpha.png"
    pixels = bytes(
        v
        for y in range(384)
        for x in range(512)
        for v in (x % 256, y % 256, (x + y) % 256, 0 if x % 7 == 0 else 255)
    )
    note = PngImagePlugin.PngInfo()
    note.add_text("Title", "Mirelle fixture")
    Image.frombytes("RGBA", (512, 384), pixels).save(path, pnginfo=note, compress_level=1)
    yield path, PNG


def readback(path):
    if path.suffix == ".png":
        with Image.open(path) as im:
            return (im.size, im.mode, im.info["Title"]), [im.tobytes()]
    run("qpdf", "--check", path)
    with pymupdf.open(path) as doc:
        labels = [p.get_text() for p in doc]
        renders = [hashlib.sha256(p.get_pixmap(dpi=72, alpha=False).samples).digest() for p in doc]
    return labels, renders


def compare(src, modes):
    original = src.read_bytes()
    labels, pixels = readback(src)
    records = {key: {"bytes": [], "ms": [], "changed_renders": []} for key in modes}
    rng = random.Random(SEED)
    for trial in range(ROUNDS + 1):
        keys = list(modes)
        rng.shuffle(keys)
        for key in keys:
            dst = src.with_name(f"{key}-{trial}{src.suffix}")
            if src.suffix == ".png":
                command = ("oxipng", *modes[key], "--out", dst, src)
            else:
                command = ("qpdf", src, *modes[key], dst)
            start = time.perf_counter_ns()
            run(*command)
            elapsed = (time.perf_counter_ns() - start) / 1e6
            actual, rendered = readback(dst)
            require(actual == labels, "page text/order or image metadata changed")
            changed = sum(a != b for a, b in zip(rendered, pixels, strict=True))
            require(key == "lossy75" or changed == 0, "lossless output mismatch")
            require(src.read_bytes() == original, "source bytes changed")
            if trial:
                row = records[key]
                row["ms"].append(round(elapsed, 3))
                row["bytes"].append(dst.stat().st_size)
                row["changed_renders"].append(changed)
            dst.unlink()
    for row in records.values():
        row["median_ms"] = round(statistics.median(row["ms"]), 3)
        for field in ("bytes", "changed_renders"):
            row[field] = sorted(set(row[field]))
    return {"source_bytes": len(original), "modes": records}


def main():
    versions = {
        "host": f"{platform.system()} {platform.machine()}",
        "python": platform.python_version(),
        "pymupdf": pymupdf.VersionBind,
        "reportlab": reportlab.Version,
        "pillow": PIL.__version__,
        "qpdf": run("qpdf", "--version").decode().splitlines()[0],
        "oxipng": run("oxipng", "--version").decode().strip(),
        "cjpeg": subprocess.check_output(
            ["cjpeg", "-version"], stderr=subprocess.STDOUT, timeout=10
        ).decode().strip(),
    }
    with tempfile.TemporaryDirectory(prefix="mirelle-codecs-") as tmp:
        results = {src.name: compare(src, modes) for src, modes in fixtures(Path(tmp))}
    print(json.dumps({"seed": SEED, "rounds": ROUNDS, "versions": versions, "results": results}, indent=2))


if __name__ == "__main__":
    main()
