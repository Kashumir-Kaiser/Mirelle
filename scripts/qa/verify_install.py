"""Independent oracle for Packet results. Run on the QA host with a copy of outputs only.

This verifier accepts the bounded, synthetic QA suite. Keep readers and development
tools off the clean Windows guest. A pass verifies content, not the origin of files.
"""
import argparse
import hashlib
import json
from pathlib import Path

from verify_workloads import image_pair, pages

FIXTURES = Path(__file__).resolve().parents[2] / "tests/fixtures/reference"
SEQUENCES = {
    "packet.pdf": range(1, 10),
    "packet-parts/part-001.pdf": [1],
    "packet-parts/part-002.pdf": range(2, 8),
    "packet-parts/part-003.pdf": [8, 9],
    "packet-extract.pdf": [1, 8, 9],
    "repeat.pdf": [8, 9, 1, 8],
    "packet-compressed.pdf": range(1, 10),
}
IMAGES = {"Mirelle copies/arrow-compressed.jpg": "arrow.jpg",
          "Mirelle copies/ramp-optimized.png": "ramp.png"}
GROUPS = {"packet": set(SEQUENCES) | set(IMAGES), "merge": {"packet.pdf"},
          "split": {key for key in SEQUENCES if key.startswith("packet-parts/")},
          "images": set(IMAGES), "cancel": set()}


def hash_file(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def direct_items(root):
    def safe(path):
        return not (path.is_symlink() or getattr(path, "is_junction", lambda: False)() or
                    getattr(path.lstat(), "st_file_attributes", 0) & 0x400)
    assert safe(root) and root.is_dir()
    entries = list(root.iterdir())
    assert all(safe(p) for p in entries)
    return entries


def reference():
    if not __debug__:
        raise RuntimeError("Enable assertions.")
    records = json.loads((FIXTURES / "manifest.json").read_text(encoding="utf8"))["files"]
    for name, record in records.items():
        assert hash_file(FIXTURES / name) == record["sha256"]
    packet = [page for name in ("cover.pdf", "report.pdf", "appendix.pdf") for page in pages(FIXTURES / name)]
    assert len(packet) == 9 and packet == list(pages(FIXTURES / "packet.pdf"))
    return packet


def verify_group(root, group, packet):
    expected = GROUPS[group]
    assert {p.name for p in direct_items(root)} == {name.split("/")[0] for name in expected}
    for directory in {name.split("/")[0] for name in expected if "/" in name}:
        contents = {p.relative_to(root).as_posix() for p in direct_items(root / directory)}
        assert contents == {name for name in expected if name.startswith(directory + "/")}
    assert all((root / p).is_file() and 0 < (root / p).stat().st_size < 1048576 for p in expected)
    result = {}
    for name in sorted(expected):
        path = root / name
        info = {"sha256": hash_file(path), "bytes": path.stat().st_size}
        if name in IMAGES:
            reference = FIXTURES / IMAGES[name]
            score = image_pair(reference, path, True)
            if score is not None:
                info["ssim"] = score
                assert score >= .95, "Default JPEG quality requires review"
            assert info["bytes"] < reference.stat().st_size, "Not smaller"
        else:
            indices = list(SEQUENCES[name])
            assert list(pages(path)) == [packet[i-1] for i in indices], name
            info["pages"] = indices
            if name.endswith("-compressed.pdf"):
                assert info["bytes"] < (root / "packet.pdf").stat().st_size, "Not smaller than the new packet"
        result[name] = info
    return result


def verify(root):
    return verify_group(root, "packet", reference())


def endurance(root):
    from summarize import installed
    packet = reference()
    assert {p.name for p in direct_items(root)} == (
        {f"slot-{i:02}" for i in range(48)} | {"resident.csv", "end.json"})
    summary = installed(root)
    outputs = []
    for i in range(48):
        group = ("merge", "images", "split", "cancel")[i % 4]
        outputs.append(verify_group(root / f"slot-{i:02}", group, packet))
    assert sum(map(len, outputs)) == 72
    return dict(summary=summary, verified_files=72, outputs=outputs)


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("outputs", type=Path)
    ap.add_argument("--soak", action="store_true", help="Check the 48-slot installed desktop run")
    args = ap.parse_args()
    result = endurance(args.outputs) if args.soak else verify(args.outputs)
    print(json.dumps(result, indent=2, allow_nan=False))

