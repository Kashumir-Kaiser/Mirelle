"""Exercise the Windows worker and its packaged codecs with trusted synthetic inputs.

This is an engine compatibility test. It invokes the executable directly with
closed fixtures. Only Windows integration tests can qualify the broker sandbox.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
from zipfile import ZipFile

import pymupdf
from PIL import Image

SAMPLES = Path(__file__).resolve().parents[2] / "tests/fixtures/reference"


def pages(data):
    with pymupdf.open(stream=data, filetype="pdf") as doc:
        return [(p.get_text(), tuple(p.mediabox), p.rotation,
                 hashlib.sha256(p.get_pixmap(dpi=144).samples).digest()) for p in doc]


def check(root, exe, results, corpus=None):
    from verify_install import verify
    if results is None:
        results = root / "oracle"
    results.mkdir(parents=True)
    (results / "Mirelle copies").mkdir()
    (results / "packet-parts").mkdir()

    records = json.loads((SAMPLES / "manifest.json").read_text(encoding="utf-8"))["files"]
    assert __debug__
    content = {name: (SAMPLES / name).read_bytes() for name in records}
    for name, data in content.items():
        assert hashlib.sha256(data).hexdigest() == records[name]["sha256"]
    program = [str(exe)] if os.name == "nt" else ["wine", str(exe)]
    seq = 0

    def run(task, payload, expected=None):
        nonlocal seq
        seq += 1
        cwd = root / f"task-{seq}"
        (cwd / "in").mkdir(parents=True)
        (cwd / "out").mkdir()
        stamp = {"version": 2, "job": 22, "revision": 7, "seq": seq}
        text = json.dumps({"stamp": stamp, "task": task}, separators=(",", ":")).encode()
        for key, data in payload.items():
            (cwd / "in" / key).write_bytes(data)
        (cwd / "in/request.bin").write_bytes(struct.pack("<I", len(text)) + text)
        job = subprocess.run(program, cwd=cwd, timeout=90, capture_output=True)
        assert job.returncode == 0, (seq, job.returncode, job.stderr[:900])
        if os.name != "nt":
            from wine import check_exit
            check_exit(job.stderr, f"worker {seq}")
        raw = (cwd / "out/response.bin").read_bytes()
        assert 0 < len(raw) - 4 == struct.unpack("<I", raw[:4])[0] <= 65536
        result = json.loads(raw[4:])
        assert result["stamp"] == stamp
        assert result["outcome"] == expected, (seq, task, result)
        extra = {f.name: f.read_bytes() for f in (cwd / "out").iterdir() if f.name != "response.bin"}
        return extra

    docs = {}
    for name, meta in records.items():
        x = meta["expected"]
        if "pages" in x:
            kind, details = "Pdf", {"pages": len(x["pages"]), "tagged": False}
        else:
            kind = "Png" if name.endswith(".png") else "Jpeg"
            details = dict(zip(("width", "height"), x["size"], strict=True))
            if kind == "Jpeg":
                details["orientation"] = x["orientation"]
        docs[name] = {kind: details}
        assert not run({"Inspect": kind}, {"s0000" + Path(name).suffix: content[name]}, {"Inspected": docs[name]})
    print(f"Inspected {len(records)} trusted fixtures", flush=True)
    # Same synthetic refusal as the installed packet and diagnostics tests.
    assert not run({"Inspect": "Pdf"}, {"s0000.pdf": b"%PDF-1.7 truncated"}, {"Failed": "Codec"})
    print("Truncated PDF refused as CODEC_FAILED with no output", flush=True)

    def transform(names, recipe):
        inputs = {f"s{i:04}{Path(n).suffix}": content[n] for i, n in enumerate(names)}
        args = {"recipe": recipe, "sources": [docs[n] for n in names]}
        output = "candidate" + Path(names[0]).suffix
        files = run({"Create": args}, inputs, "Created")
        assert list(files) == [output]
        assert not run({"Validate": args}, inputs | files, "Verified")
        return files[output]

    def span(first, last, slot=0):
        return {"slot": slot, "first": first, "last": last}

    one = ["packet.pdf"]
    packet = pages(content[one[0]])
    merged = transform(["cover.pdf", "report.pdf", "appendix.pdf"],
                       {"Assemble": [span(1, 1), span(1, 6, 1), span(1, 2, 2)]})
    assert pages(merged) == packet
    (results / "packet.pdf").write_bytes(merged)
    # Reopen the merge for all subsequent operations. A prebuilt reference
    # packet can hide incompatibilities between our writer and reader.
    assert not run({"Inspect": "Pdf"}, {"s0000.pdf": merged}, {"Inspected": docs[one[0]]})
    content[one[0]] = merged
    for i, (start, end) in enumerate([(1, 1), (2, 7), (8, 9)], 1):
        part = transform(one, {"Assemble": [span(start, end)]})
        assert pages(part) == packet[start - 1:end]
        (results / "packet-parts" / f"part-{i:03}.pdf").write_bytes(part)
    subset = transform(one, {"Assemble": [span(1, 1), span(8, 9)]})
    (results / "packet-extract.pdf").write_bytes(subset)
    pulled = transform(one, {"Assemble": [span(8, 9), span(1, 1), span(8, 8)]})
    assert pages(pulled) == [packet[i - 1] for i in [8, 9, 1, 8]]
    (results / "repeat.pdf").write_bytes(pulled)
    for lossy in [False, True]:
        small = transform(one, {"Compress": {"slot": 0, "lossy": lossy}})
        if not lossy:
            (results / "packet-compressed.pdf").write_bytes(small)
        assert pages(small) == packet and len(small) < len(content[one[0]])
    print("PDF page sequences, both compression modes and 144 dpi renders passed", flush=True)

    for name in ["rgb.png", "ramp.png", "arrow.jpg", "progressive.jpg"]:
        jpeg = name.endswith(".jpg")
        recipe = {"Jpeg": {"slot": 0, "quality": 85}} if jpeg else {"Optimize": {"slot": 0}}
        candidate = transform([name], recipe)
        file = root / name
        file.write_bytes(candidate)
        if name in {"arrow.jpg", "ramp.png"}:
            label = "arrow-compressed.jpg" if jpeg else "ramp-optimized.png"
            (results / "Mirelle copies" / label).write_bytes(candidate)
        with Image.open(SAMPLES / name) as src, Image.open(file) as dest:
            src.load()
            dest.load()
            assert src.mode == dest.mode and src.size == dest.size
            assert all(src.info.get(k) == dest.info.get(k) for k in ["icc_profile", "exif", "comment"])
            if not jpeg:
                assert src.tobytes() == dest.tobytes() and src.text == dest.text
        crop = {"x": 0, "y": 0, "width": 111, "height": 76, "out_width": 111, "out_height": 76}
        suffix = Path(name).suffix
        pair = run({"Preview": {"source": docs[name], "crop": crop}},
                   {"s0000" + suffix: content[name], "candidate" + suffix: candidate}, "Preview")
        assert list(pair) == ["pair.bgra"] and len(pair["pair.bgra"]) == 111 * 76 * 8
        pixels = pair["pair.bgra"]
        mid = len(pixels) // 2
        assert (pixels[:mid] != pixels[mid:]) == jpeg
    if corpus is not None:
        # Compare the actual packaged decoder's retained center against
        # independent, unscaled regional requests for both JPEGs.
        large = "large.jpg"
        content[large] = (corpus / large).read_bytes()
        fixture = json.loads((corpus / "corpus.json").read_text(encoding="utf-8"))[large]
        assert hashlib.sha256(content[large]).hexdigest() == fixture["sha256"]
        doc = {"Jpeg": {"width": 4000, "height": 3000, "orientation": 6}}
        docs[large] = doc
        assert not run({"Inspect": "Jpeg"}, {"s0000.jpg": content[large]}, {"Inspected": doc})
        copy = transform([large], {"Jpeg": {"slot": 0, "quality": 85}})
        assert 0 < len(copy) < len(content[large])

        def compare(x, y, w, h, dw, dh):
            view = dict(x=x, y=y, width=w, height=h, out_width=dw, out_height=dh)
            pair = run({"Preview": {"source": doc, "crop": view}},
                       {"s0000.jpg": content[large], "candidate.jpg": copy}, "Preview")
            assert list(pair) == ["pair.bgra"]
            return pair["pair.bgra"]

        output = compare(0, 0, 3000, 4000, 192, 256)
        # The verification worker must independently decode the *entire*
        # source and candidate. A bad request must never publish a view.
        full = dict(x=0, y=0, width=3000, height=4000, out_width=192, out_height=256)
        recipe = {"Jpeg": {"slot": 0, "quality": 85}}
        args = dict(recipe=recipe, source=doc, crop=full)
        inputs = {"s0000.jpg": content[large], "candidate.jpg": copy}
        assert run({"ValidateFit": args}, inputs, "Verified") == {"pair.bgra": output}
        indexed = dict(validate=recipe, source=doc, crop=full)
        raw = run({"IndexedFit": indexed}, inputs, "Verified")["pair.bgra"]
        assert raw.startswith(output) and len(raw) == len(output) + 72_000_000
        # Orientation 6 maps display X to reversed encoded rows. Include
        # the partial block at the bottom and a non-aligned interior crop.
        for x, y in [(0, 0), (2616, 3616), (447, 2301)]:
            start = (3000 - x - 384) // 32 * 32
            end = min(3000, (3000 - x + 31) // 32 * 32)
            rows = b"".join(raw[pos:pos + 384*3]
                            for base in (len(output), len(output) + 36_000_000)
                            for pos in range(base + start*12000 + y*3, base + end*12000, 12000))
            view = dict(x=x, y=y, width=384, height=384, out_width=384, out_height=384)
            task = {"BandPreview": dict(source=doc, crop=view)}
            assert run(task, {"rows.bin": rows}, "Preview") == {
                "pair.bgra": compare(x, y, 384, 384, 384, 384)}
        print("Indexed fit and three uncached jumps matched independent WIC decodes.")
        for crop in [dict(full, x=1, width=2999), dict(full, out_height=513)]:
            assert not run({"ValidateFit": dict(args, crop=crop)}, inputs, {"Failed": "Protocol"})
        assert copy.endswith(b"\xff\xd9")
        broken = dict(inputs)
        broken["candidate.jpg"] = copy[:-1]
        assert not run({"ValidateFit": args}, broken, {"Failed": "Codec"})
        print("Full JPEG validation returned an identical fit and detail. Three invalid requests returned no pixels.")
        thumbnail, detail = 192 * 256 * 4, 704 * 704 * 4
        half = thumbnail + detail
        assert len(output) == 2 * half <= 8 * 1024 * 1024
        assert output[:thumbnail] != output[half:half+thumbnail]
        left, right = output[thumbnail:half], output[half+thumbnail:]
        assert left != right and compare(1148, 1648, 704, 704, 704, 704) == left + right
        for u, v in [(0, 0), (224, 224), (160, 224), (288, 224), (224, 160), (224, 288), (448, 448)]:
            sample = compare(1148 + u, 1648 + v, 256, 256, 256, 256)
            expected = b"".join(side[4*(704*y+u):4*(704*y+u+256)]
                                for side in (left, right) for y in range(v, v+256))
            assert len(sample) == 524288 and sample == expected
        print("12 MP fit, both center views and seven independent WIC regions matched byte for byte.")
    print(json.dumps(verify(results), indent=2))
    print(f"PNG, JPEG, metadata and previews passed. {seq} separate Windows worker invocations.")


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Enable Python assertions for verification.")
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("zip", type=Path)
    ap.add_argument("--results", type=Path, help="Write the nine reference outputs to a new directory.")
    ap.add_argument("--corpus", type=Path, help="Check current JPEG detail layout with a generated 12 MP corpus.")
    ap.add_argument("--wine", type=Path, help=argparse.SUPPRESS)
    args = ap.parse_args()
    if os.name != "nt" and not args.wine:
        with tempfile.TemporaryDirectory(prefix="mirelle-engine-") as folder:
            env = dict(os.environ, WINEPREFIX=str(Path(folder) / "prefix"), WINEARCH="win64",
                       WINEDEBUG="-all,err+module", WINEDLLOVERRIDES="mscoree,mshtml=")
            env.pop("TMPDIR", None)
            opts = ["--results", str(args.results.resolve())] if args.results else []
            if args.corpus:
                opts += ["--corpus", str(args.corpus.resolve())]
            from wine import SERVER_ARGS, check_exit
            command = ["xvfb-run", "-a", "-s", SERVER_ARGS, sys.executable, __file__,
                       str(args.zip.resolve()), "--wine", folder, *opts]
            # Include startup and shutdown failures from background services.
            with tempfile.TemporaryFile() as log:
                try:
                    subprocess.run(command, env=env, timeout=440, stderr=log, check=True)
                finally:
                    log.seek(0)
                    diagnostics = log.read()
                    sys.stderr.buffer.write(diagnostics)
            check_exit(diagnostics, "worker session")
    else:
        with tempfile.TemporaryDirectory(prefix="Mirelle QA ") as work:
            root = Path(work)
            with ZipFile(args.zip) as data:
                data.extractall(root)
            exe, = root.glob("*/mirelle-worker.exe")
            if not args.wine:
                check(root, exe, args.results, args.corpus)
            else:
                subprocess.run(["wine", "cmd.exe", "/c", "exit", "0"], check=True, timeout=75)
                try:
                    check(root, exe, args.results, args.corpus)
                finally:
                    subprocess.run(["wineserver", "-k"], timeout=10)
                    subprocess.run(["wineserver", "-w"], timeout=15)
