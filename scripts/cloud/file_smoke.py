#!/usr/bin/env python3
"""Exercise the native file tools on tiny, disposable fixtures. Python stdlib only."""

import argparse
import base64
import json
from pathlib import Path
import struct
import subprocess
import tempfile
import zlib


def run(*args, data=b""):
    result = subprocess.run(args, input=data, capture_output=True, timeout=30)
    if result.returncode:
        detail = (result.stderr or result.stdout).decode(errors="replace").strip()
        raise RuntimeError(f"{args[0]} exited {result.returncode}: {detail}")
    return result.stdout


def check(condition, message):
    if not condition:
        raise RuntimeError(message)


def make_page(path, width):
    # The painted rectangle gives each page a distinct decoded content stream.
    content = f"0 0 {width} 50 re f\n".encode()
    objects = {
        "obj:1 0 R": {"value": {"/Type": "/Catalog", "/Pages": "2 0 R"}},
        "obj:2 0 R": {"value": {"/Type": "/Pages", "/Count": 1, "/Kids": ["3 0 R"]}},
        "obj:3 0 R": {"value": {
            "/Type": "/Page", "/Parent": "2 0 R", "/MediaBox": [0, 0, 100, 100],
            "/Resources": {}, "/Contents": "4 0 R",
        }},
        "obj:4 0 R": {"stream": {"dict": {}, "data": base64.b64encode(content).decode()}},
        "trailer": {"value": {"/Root": "1 0 R", "/Size": 5}},
    }
    spec = path.with_suffix(".json")
    spec.write_text(json.dumps({"qpdf": [{"jsonversion": 2, "pdfversion": "1.4"}, objects]}))
    run("qpdf", "--json-input", spec, path)
    return content


def verify_pdf(path, expected):
    run("qpdf", "--check", path)
    count = int(run("qpdf", "--show-npages", path))
    check(count == len(expected), f"{path.name}: unexpected page count {count}")
    doc = json.loads(run("qpdf", "--json=2", "--json-stream-data=inline", path))
    objects = doc["qpdf"][1]
    actual = []
    for page in doc["pages"]:
        (stream,) = page["contents"]
        actual.append(base64.b64decode(objects["obj:" + stream]["stream"]["data"]))
    check(actual == expected, f"{path.name}: page order or content changed")


def pdf(root):
    a, b, c = root / "first.pdf", root / "second.pdf", root / "third file.pdf"
    first, second, third = make_page(a, 10), make_page(b, 80), make_page(c, 30)
    originals = {path: path.read_bytes() for path in (a, b, c)}
    packet, compact = root / "packet.pdf", root / "compact.pdf"
    run("qpdf", "--empty", "--pages", b, "1-z", a, "1-z", b, "1-z", c, "1-z", "--", packet)
    ordered = [second, first, second, third]
    verify_pdf(packet, ordered)
    for pages, expected in [("1-3", ordered[:3]), ("4", ordered[3:])]:
        part = root / f"part-{pages}.pdf"
        run("qpdf", packet, "--pages", ".", pages, "--", part)
        verify_pdf(part, expected)
    run("qpdf", packet, "--object-streams=generate", "--recompress-flate",
        "--compression-level=9", compact)
    verify_pdf(compact, ordered)
    for path, data in originals.items():
        check(path.read_bytes() == data, f"{path.name}: PDF input changed")
    version = run("qpdf", "--version").decode().splitlines()[0]
    print(f"PASS {version}: B/A/B/C, split 3+1, structure, count and decoded streams "
          f"({packet.stat().st_size} -> {compact.stat().st_size} bytes)")


def chunk(kind, content):
    return (struct.pack(">I", len(content)) + kind + content
            + struct.pack(">I", zlib.crc32(kind + content)))


def png(root):
    # Fix both the color type and filter so raw samples can be compared directly.
    header = struct.pack(">IIBBBBB", 32, 16, 8, 6, 0, 0, 0)
    pixels = (b"\0" + bytes([11, 32, 53, 0, 74, 95, 116, 255]) * 16) * 16
    signature = b"\x89PNG\r\n\x1a\n"
    note = b"Title\0Mirelle"
    original = (signature + chunk(b"IHDR", header) + chunk(b"tEXt", note)
                + chunk(b"IDAT", zlib.compress(pixels, 0)) + chunk(b"IEND", b""))
    source, target = root / "input.png", root / "result.png"
    source.write_bytes(original)
    run("oxipng", "--nx", "-f", "0", "-t", "1", "--out", target, source)
    result = target.read_bytes()
    check(source.read_bytes() == original, "PNG input changed")
    check(result.startswith(signature) and len(result) < len(original), "PNG was not optimized")
    offset, parts = len(signature), []
    while offset < len(result):
        size, kind = struct.unpack_from(">I4s", result, offset)
        end = offset + size + 12
        payload = result[offset + 8:end - 4]
        check(result[offset:end] == chunk(kind, payload), f"Bad PNG chunk {kind!r}")
        parts.append((kind, payload))
        offset = end
    check(parts and parts[0] == (b"IHDR", header) and parts[-1] == (b"IEND", b""),
          "Invalid PNG header or end marker")
    check((b"tEXt", note) in parts, "PNG note lost")
    compressed = b"".join(data for kind, data in parts if kind == b"IDAT")
    check(zlib.decompress(compressed) == pixels, "RGBA samples changed")
    print(f"PASS oxipng: RGBA including invisible RGB, metadata and CRCs "
          f"({len(original)} -> {len(result)} bytes)")


def jpeg(root):
    rgb = bytes(range(256)) * 3
    encoded = run("cjpeg", data=b"P6\n16 16\n255\n" + rgb)
    note = b"Mirelle"
    marker = b"\xff\xfe" + struct.pack(">H", len(note) + 2) + note
    original = encoded[:2] + marker + encoded[2:]
    source, target = root / "input.jpg", root / "result.jpg"
    source.write_bytes(original)
    run("jpegtran", "-copy", "all", "-optimize", "-outfile", target, source)
    result = target.read_bytes()
    check(source.read_bytes() == original, "JPEG input changed")
    check(marker in result, "JPEG comment lost")
    before = run("djpeg", source)
    check(before and before == run("djpeg", target), "JPEG decoded samples changed")
    print(f"PASS jpegtran: decoded pixels and comment ({len(original)} -> {len(result)} bytes)")


def main():
    tests = {"pdf": pdf, "png": png, "jpeg": jpeg}
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("formats", nargs="*", metavar="{pdf,png,jpeg}", help="default: all")
    args = parser.parse_args()
    for name in args.formats:
        if name not in tests:
            parser.error(f"unknown format: {name}")
    with tempfile.TemporaryDirectory(prefix="mirelle-smoke-") as directory:
        for name in args.formats or tests:
            try:
                tests[name](Path(directory))
            except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired) as error:
                parser.exit(1, f"FAIL {name}: {error}\n")


if __name__ == "__main__":
    main()
