#!/usr/bin/env python3
"""Synthetic, redistributable test data generated without any user material.

Small encoded reference inputs are pinned in reference/ so tests have no
dependency on the host's default JPEG quality, EXIF writer or color profile.
"""
from argparse import ArgumentParser
from pathlib import Path
from hashlib import sha256
import json
from struct import pack
from subprocess import run, PIPE
import zlib


def pdf(labels, extra=b"", tagged=False):
    roots = [f"{4+2*i} 0 R" for i in range(len(labels))]
    catalog = b"<< /Type /Catalog /Pages 2 0 R " + extra
    if tagged:
        catalog += b" /MarkInfo << /Marked true >>"
    objects = [catalog + b" >>",
               f"<< /Type /Pages /Count {len(labels)} /Kids [{' '.join(roots)}] >>".encode(),
               b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"]
    for i, n in enumerate(labels):
        page = (f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 420 594] "
                f"/Resources << /Font << /F1 3 0 R >> >> /Contents {5+2*i} 0 R >>")
        name = "Cover" if n == 1 else "Report" if n < 8 else "Appendix"
        s = ("0.99 0.97 0.92 rg 0 0 420 594 re f\n"
             "0.12 0.20 0.33 rg 0 558 420 36 re f\n"
             "1 1 1 rg BT /F1 11 Tf 28 572 Td (MIRELLE    /    SAMPLE PACKET) Tj ET\n"
             f"0.12 0.2 0.33 rg BT /F1 27 Tf 28 495 Td ({name}) Tj ET\n"
             f"BT /F1 128 Tf 20 290 Td ({n:02}) Tj ET\n"
             "0.75 0.25 0.20 rg 28 260 100 4 re f\n"
             f"0.12 0.2 0.33 rg BT /F1 16 Tf 28 42 Td (Page {n}) Tj ET\n").encode()
        objects += [page.encode(), b"<< /Length %d >>\nstream\n" % len(s) + s + b"endstream"]
    result = bytearray(b"%PDF-1.4\n%\xc1\xc2\xc3\xc4\n")
    xref = [b"0000000000 65535 f \n"]
    for i, obj in enumerate(objects, 1):
        xref.append(f"{len(result):010} 00000 n \n".encode())
        result += f"{i} 0 obj\n".encode() + obj + b"\nendobj\n"
    pos = len(result)
    result += f"xref\n0 {len(xref)}\n".encode() + b"".join(xref)
    result += f"trailer\n<< /Root 1 0 R /Size {len(xref)} >>\nstartxref\n{pos}\n%%EOF\n".encode()
    return result


def chunk(kind, data):
    return pack(">I", len(data)) + kind + data + pack(">I", zlib.crc32(kind + data))


def pixel(x, y):
    return bytes(((x * 11 + 42) % 256, (y * 7 + 93) % 256, (x ^ y) % 256,
                  (0, 96, 192, 255)[(x + y) % 4]))


def png(w=127, h=79, channels=4, interlace=True, profile=None, extra=b"", level=0):
    hdr = pack(">IIBBBBB", w, h, 8, 6 if channels == 4 else 2, 0, 0, interlace)
    chunks = [chunk(b"IHDR", hdr), chunk(b"sBIT", bytes([7]) * channels)]
    if profile:
        chunks.append(chunk(b"iCCP", b"Test profile\0\0"+zlib.compress(profile)))
    else:
        chunks.append(chunk(b"gAMA", pack(">I", 45455)))
    chunks += [chunk(b"bKGD", pack(">HHH", 8, 22, 244)), chunk(b"pHYs", pack(">IIB", 3780, 3780, 1)),
               chunk(b"tEXt", b"Note\0synthetic metadata"), extra]
    passes = [(0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4),
              (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)] if interlace else [(0, 0, 1, 1)]
    raw = bytearray()
    for left, above, step_x, step_y in passes:
        if left >= w:
            continue
        for y in range(above, h, step_y):
            raw.append(0)
            for x in range(left, w, step_x):
                raw += pixel(x, y)[:channels]
    compressed = zlib.compress(raw, level)
    chunks += [chunk(b"IDAT", compressed[:36]), chunk(b"IDAT", compressed[36:]),
               chunk(b"zTXt", b"Description\0\0" + zlib.compress(b"An independently generated ramp.")),
               chunk(b"IEND", b"")]
    return b"\x89PNG\r\n\x1a\n" + b"".join(chunks)


def srgb():
    from PIL import ImageCms
    profile = ImageCms.ImageCmsProfile(ImageCms.createProfile("sRGB")).tobytes()
    # Normalize the creation time written by Little CMS.
    return profile[:24] + pack(">6H", 2025, 1, 1, 0, 0, 0) + profile[36:]


def segment(kind, data):
    return bytes((255, kind)) + pack(">H", len(data)+2) + data


def exif(orientation):
    # An IFD0 orientation and a synthetic GPS IFD for 0 degrees north.
    fields = pack("<H", 2)
    fields += pack("<HHIHxx", 0x112, 3, 1, orientation)
    fields += pack("<HHII", 0x8825, 4, 1, 38)
    fields += pack("<I", 0)
    gps = pack("<H", 2) + pack("<HHI4s", 1, 2, 2, b"N\0\0\0")
    gps += pack("<HHII", 2, 5, 3, 68) + pack("<I", 0)
    gps += pack("<II", 0, 1)*3
    return segment(0xe1, b"Exif\0\0II*\0\x08\0\0\0"+fields+gps)


def jpeg(w=255, h=151, quality=100, profile=None, orientation=None, progressive=False):
    # Asymmetric marker colors and a white right-facing pointer.
    raw = bytearray(f"P6\n{w} {h}\n255\n".encode())
    for y in range(h):
        for x in range(w):
            if x < w//4 and y < h//4:
                c = (246, 32, 20)
            elif x > 3*w//4 and y < h//4:
                c = (30, 239, 21)
            elif x < w//4 and y > 3*h//4:
                c = (32, 24, 242)
            elif x > 3*w//4 and y > 3*h//4:
                c = (250, 230, 4)
            elif w//4 <= x <= 3*w//4 and (abs(y-h//2)<5 or x>w//2 and abs(y-h//2)<(3*w//4-x)):
                c = (254, 254, 254)
            else:
                c = (x*255//w, y*255//h, (x*3+y*4) % 256)
            raw += bytes(c)
    args = ["cjpeg", "-baseline", "-quality", str(quality), "-sample", "1x1"]
    if progressive:
        args += ["-progressive"]
    data = run(args, input=raw, stdout=PIPE, check=True).stdout
    metadata = exif(orientation) if orientation else b""
    if profile:
        metadata += segment(0xe2, b"ICC_PROFILE\0\x01\x01" + profile)
    # JFIF conventionally appears first.
    assert data[2:4] == b"\xff\xe0" and data[4:6] == b"\0\x10"
    return data[:20] + metadata + segment(0xfe, b"Mirelle synthetic marker") + data[20:]


def build(path, extended):
    path.mkdir(parents=True, exist_ok=True)
    index = {}
    def emit(name, data, expected):
        (path / name).write_bytes(data)
        index[name] = dict(sha256=sha256(data).hexdigest(), size=len(data), expected=expected)
    profile = srgb()
    for name, pages in [("cover", [1]), ("report", [2, 3, 4, 5, 6, 7]), ("appendix", [8, 9]),
                        ("packet", list(range(1, 10)))]:
        emit(name+".pdf", pdf(pages), dict(pages=pages))
    emit("ramp.png", png(profile=profile), dict(size=[127, 79], channels=4, adam7=True))
    emit("rgb.png", png(channels=3, interlace=False), dict(size=[127, 79], channels=3, adam7=False))
    emit("arrow.jpg", jpeg(profile=profile, orientation=6), dict(size=[255, 151], orientation=6))
    emit("progressive.jpg", jpeg(progressive=True, orientation=1), dict(size=[255, 151], orientation=1))
    emit("tiny.jpg", jpeg(17, 13, quality=12), dict(size=[17, 13], orientation=1))
    if extended:
        for n in range(1, 9):
            emit(f"arrow-{n}.jpg", jpeg(profile=profile, orientation=n), dict(size=[255, 151], orientation=n))
        for kind in (b"acTL", b"caBX", b"iDOT", b"zzAZ"):
            emit(kind.decode()+".png", png(extra=chunk(kind, b"\0" * 8)), "reject")
        emit("form.pdf", pdf([1], b"/AcroForm << /Fields [] >>"), "reject")
        emit("tagged.pdf", pdf([1], tagged=True), "compression only")
        emit("disguised.png", pdf([2]), "reject")
    meta = dict(generator="generate.py v1", seed=0, rights="Original synthetic fixtures, CC0-1.0",
                creation="libjpeg-turbo cjpeg, Little CMS sRGB, zlib. See README for pinned versions.", files=index)
    (path / "manifest.json").write_text(json.dumps(meta, indent=2, sort_keys=True) + "\n", encoding="utf-8")


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--extended", action="store_true")
    args = parser.parse_args()
    build(args.out, args.extended)
