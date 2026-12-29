"""Match the reader's embedded drawing data to a 200% screen test without running it."""
from argparse import ArgumentParser
from hashlib import file_digest, sha256
import json
from pathlib import Path
import struct
from zipfile import ZipFile

STATES = ("read", "look", "turn", "work", "saved", "attention")
FRAME = 384 * 384 * 4
STRIP = 32 * 4


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def pack(reference):
    """Rebuild the first-use dictionary and little-endian drawing index."""
    require(len(reference) == 19 * FRAME, "Need all nineteen 384 by 384 BGRA drawings")
    alpha = reference[3:FRAME:4]
    seen = set()
    for i in range(19):
        drawing = reference[i * FRAME:(i + 1) * FRAME]
        require(drawing[3::4] == alpha, f"Changed alpha mask in drawing {i}")
        if i == 17:
            require(drawing == reference[:FRAME], "Saved must settle into the reading pose")
        else:
            require(drawing not in seen, f"Repeated drawing {i}")
            seen.add(drawing)
    strips = {}
    index = bytearray()
    for i in range(0, len(reference), STRIP):
        block = reference[i:i + STRIP]
        slot = strips.setdefault(block, len(strips))
        require(slot < 65536, "Drawing strip index overflow")
        index.extend(slot.to_bytes(2, "little"))
    return b"".join(strips), bytes(index)


def readonly_data(reader):
    """Only consider initialized read-only data mapped by the PE loader."""
    require(len(reader) >= 64 and reader[:2] == b"MZ", "Missing DOS header")
    pe = struct.unpack_from("<I", reader, 60)[0]
    require(pe + 24 <= len(reader) and reader[pe:pe + 6] == b"PE\0\0\x64\x86", "Expected an x64 reader")
    count = struct.unpack_from("<H", reader, pe + 6)[0]
    start = pe + 24 + struct.unpack_from("<H", reader, pe + 20)[0]
    require(0 < count <= 96 and start + count * 40 <= len(reader), "Incomplete section table")
    regions = []
    for i in range(count):
        row = start + i * 40
        flags = struct.unpack_from("<I", reader, row + 36)[0]
        if flags & 0xE0000040 != 0x40000040:
            continue
        virtual, _, raw, offset = struct.unpack_from("<4I", reader, row + 8)
        require(offset + raw <= len(reader), "Truncated image data")
        regions.append((offset, offset + min(virtual, raw)))
    return regions


def verify(reader, reference):
    regions = readonly_data(reader)
    strips, index = pack(reference)
    result = dict(reader_sha256=sha256(reader).hexdigest(), frames=19, frame_bytes=FRAME,
                  reference_sha256=sha256(reference).hexdigest(),
                  saved_11_12_sha256=sha256(reference[11 * FRAME:13 * FRAME]).hexdigest())
    for name, block in (("strips", strips), ("index", index)):
        offset = reader.find(block)
        require(offset >= 0 and reader.find(block, offset + 1) < 0 and
                any(left <= offset and offset + len(block) <= right for left, right in regions),
                f"Expected one exact, read-only copy of the drawing {name} in Mirelle.exe")
        result[name] = dict(bytes=len(block), offset=offset, sha256=sha256(block).hexdigest())
    return result


def check_build(exe, cache):
    reference = b"".join((cache / (name + ".bgra")).read_bytes() for name in STATES)
    result = verify(exe.read_bytes(), reference)
    for name in ("strips", "index"):
        require(sha256((cache / (name + ".bin")).read_bytes()).hexdigest() == result[name]["sha256"],
                f"Generated drawing {name} differs from the embedded data")
    return result


def check_package(package, reference):
    with ZipFile(package) as archive:
        matches = [m for m in archive.infolist() if m.filename.rsplit("/", 1)[-1].casefold() == "mirelle.exe"]
        require(len(matches) == 1 and matches[0].file_size <= 32 * 1024 * 1024, "Expected one preview reader")
        result = verify(archive.read(matches[0]), reference.read_bytes())
    with package.open("rb") as stream:
        result["package_sha256"] = file_digest(stream, "sha256").hexdigest()
    return result


if __name__ == "__main__":
    cli = ArgumentParser(description=__doc__)
    cli.add_argument("package", type=Path, help="Mirelle portable ZIP or MSIX")
    cli.add_argument("reference", type=Path, help="192/reference.bgra or an extracted animation evidence folder")
    args = cli.parse_args()
    target = args.reference
    if target.is_dir():
        expected = json.loads((target / "Mirelle-artwork.json").read_text(encoding="utf-8"))
        digest = expected["reference_sha256"]
        require(len(digest) == 64 and set(digest) <= set("0123456789abcdef"), "Bad drawing digest")
        result = check_package(args.package, target / "artwork" / (digest + ".bgra"))
        require(result == expected, "The ZIP, reader or artwork differs from the screen test record")
    else:
        result = check_package(args.package, target)
    print(json.dumps(result, indent=2))
