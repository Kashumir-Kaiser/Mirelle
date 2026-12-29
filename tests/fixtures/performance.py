"""Generate deterministic benchmark workloads in an empty test directory.

Only programmatically constructed inputs. The spelling of each test file name
is a stable part of the benchmark contract. Never use a real document folder.
"""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import zlib

import numpy as np
from PIL import Image, ImageDraw

from generate import exif, pdf, segment, srgb


def pattern(width, height, index):
    """Gradients, skin-tone swatches, sharp lines, changing textures and text."""
    y = np.arange(height, dtype=np.float32)[:, None] / height
    x = np.arange(width, dtype=np.float32)[None, :] / width
    variant = index % 5
    rng = np.random.default_rng(41 + index)
    c = np.empty((height, width, 3), dtype=np.uint8)
    c[:, :, 0] = 55 + 144 * y + 22 * x
    c[:, :, 1] = 106 + 91 * y + 25 * x
    c[:, :, 2] = 163 + 62 * y - 14 * x
    if variant == 2:
        texture = (3 * np.sin(x * 247 + y * 93) + 16 * np.cos(x * 84 - y * 194)
                   + rng.normal(0, 1.5, c.shape[:2]).astype("f"))
        for k in range(3):
            c[..., k] = np.clip(c[..., k] + texture, 0, 255)
    if variant == 3:
        c = np.column_stack([c[:, :width // 2], c[:, width // 2:, ::-1]])
    image = Image.fromarray(c)
    ink = (23, 41, 65)
    pen = ImageDraw.Draw(image)
    if variant in (1, 4):
        pen.rectangle((width // 16, height // 6, width // 2, height * 5 // 6), (251, 247, 232))
        for i in range(15):
            pen.text((width // 12, height // 5 + height * i // 25), f"Record {i + index:02d}  /  08-19   $42.73", ink,
                     font_size=max(10, width // 70))
    if variant in (2, 3, 4):
        for k in range(2, 24, 3):
            pen.line((width * .52, height * .72, width * .95, height * (.12 + k / 36)),
                     fill=(38, 71 + 4 * k, 76), width=max(1, width // 600))
            pen.ellipse((width * .65 - k * width / 180, height * .35 - k * height / 170,
                         width * .65 + k * width / 180, height * .35 + k * height / 170),
                        outline=(253, 232, 132), width=max(1, width // 420))
    palette = [(95, 55, 42), (128, 73, 58), (183, 121, 96), (205, 151, 128),
               (239, 187, 153), (249, 211, 180), (247, 207, 45), (50, 82, 150)]
    for i, color in enumerate(palette):
        pen.rectangle((width * i // 8, height * 9 // 10, width * (i + 1) // 8, height), color)
    if variant == 4:
        alpha = np.broadcast_to((np.arange(width) % 256).astype(np.uint8), (height, width))
        image.putalpha(Image.fromarray(alpha))
    return image


def photo(image, orientation, profile):
    rgb = image.convert("RGB")
    header = f"P6\n{rgb.width} {rgb.height}\n255\n".encode()
    data = subprocess.check_output(["cjpeg", "-quality", "99", "-sample", "1x1"],
                                   input=header + rgb.tobytes())
    payload = exif(orientation) + segment(0xe2, b"ICC_PROFILE\0\1\1" + profile)
    return data[:20] + payload + data[20:]


def scan(image, mixed):
    rgb = image.convert("RGB")
    data = zlib.compress(rgb.tobytes(), 0)
    content = b"q 400 0 0 300 0 0 cm /Im0 Do Q\n"
    if mixed:
        content += b"BT /F1 14 Tf 12 270 Td (Selectable text 037) Tj ET\n"
    objects = [b"<< /Type /Catalog /Pages 2 0 R >>",
               b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
               b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 400 300] /Resources << /XObject << "
               b"/Im0 4 0 R >> /Font << /F1 6 0 R >> >> /Contents 5 0 R >>",
               (b"<< /Type /XObject /Subtype /Image /Width %d /Height %d /BitsPerComponent 8 "
                b"/ColorSpace /DeviceRGB /Filter /FlateDecode /Length %d >>\nstream\n"
                % (rgb.width, rgb.height, len(data))) + data + b"\nendstream",
               b"<< /Length %d >>\nstream\n" % len(content) + content + b"endstream",
               b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"]
    return document(objects)


def document(objects):
    result = bytearray(b"%PDF-1.4\n")
    xref = [b"0000000000 65535 f \n"]
    for i, obj in enumerate(objects, 1):
        xref.append(f"{len(result):010} 00000 n \n".encode())
        result += b"%d 0 obj\n" % i + obj + b"\nendobj\n"
    start = len(result)
    result += b"xref\n0 %d\n" % len(xref) + b"".join(xref)
    result += b"trailer\n<< /Root 1 0 R /Size %d >>\nstartxref\n%d\n%%%%EOF\n" % (len(xref), start)
    return bytes(result)


def large(first, count):
    refs = b" ".join(b"%d 0 R" % (4 + k * 2) for k in range(count))
    objects = [b"<< /Type /Catalog /Pages 2 0 R >>",
               b"<< /Type /Pages /Count %d /Kids [%s] /MediaBox [0 0 64 40] "
               b"/Resources << /Font << /F1 3 0 R >> >> >>" % (count, refs),
               b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"]
    for i in range(count):
        text = b"BT /F1 9 Tf 3 15 Td (P%05d) Tj ET\n" % (first + i)
        objects += [b"<< /Type /Page /Parent 2 0 R /Contents %d 0 R >>" % (5 + i * 2),
                    b"<< /Length %d >>\nstream\n" % len(text) + text + b"endstream"]
    return document(objects)


def build(dest, full):
    dest.mkdir(exist_ok=False, parents=True)
    original = Path(__file__).parent / "reference"
    for file in original.iterdir():
        if file.suffix in (".pdf", ".jpg", ".png"):
            shutil.copyfile(file, dest / file.name)
    profile = srgb()
    (dest / "ledger.pdf").write_bytes(pdf(range(1, 81)))
    (dest / "hundred.pdf").write_bytes(large(1, 100))
    for index, (first, count) in enumerate([(1, 2500), (2501, 4000), (6501, 3500)]):
        (dest / f"volume-{index}.pdf").write_bytes(large(first, count))
    for index, name in [(1, "scan"), (3, "line"), (4, "mixed")]:
        (dest / f"{name}.pdf").write_bytes(scan(pattern(1200, 900, index), name == "mixed"))
    subprocess.run(["qpdf", "--object-streams=generate", "--recompress-flate",
                    str(dest / "packet.pdf"), str(dest / "compact.pdf")], check=True)
    for i in range(20):
        image = pattern(637 + (i // 5) * 2, 479 + i, i)
        (dest / f"quality-{i:02}.jpg").write_bytes(photo(image, 1 + (i % 8), profile))
    (dest / "large.jpg").write_bytes(photo(pattern(4000, 3000, 2), 6, profile))
    for w, h, scale in [(2000, 1000, 2), (4000, 3000, 12), (8000, 4000, 32)]:
        for i in (range(5) if full and scale < 32 else [4]):
            image = pattern(w, h, i)
            image.save(dest / f"sample-{scale}mp-{i}.png", compress_level=0, icc_profile=profile)
    meta = {}
    for path in sorted(dest.iterdir()):
        with path.open("rb") as stream:
            meta[path.name] = {"sha256": hashlib.file_digest(stream, "sha256").hexdigest(), "bytes": path.stat().st_size}
    (dest / "corpus.json").write_text(json.dumps(meta, indent=2) + "\n", encoding="utf-8")
    print(f"{len(meta)} synthetic inputs generated. {sum(m['bytes'] for m in meta.values()) / (1<<20):.1f} MiB.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--full", action="store_true")
    args = parser.parse_args()
    build(args.folder, args.full)
