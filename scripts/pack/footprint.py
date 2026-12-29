"""B16. Inventory the uncompressed layout, PE sections and packaged bytes.

Pass an out directory produced by assemble.py. Verify the payload and MSIX
blocks before comparing artifacts. These are file lengths, never an estimate
of disk allocation after Windows installation or process memory usage.
"""
import argparse
import json
from pathlib import Path
import struct
from zipfile import ZipFile

from assemble import BIN, PACKAGE, QPDF_FILES, digest, require, verify_pe
from check import check, manifest


def sections(path):
    """Report unrounded virtual sizes and the actual padded section lengths."""
    verify_pe(path)
    data = path.read_bytes()
    start, = struct.unpack_from("<I", data, 60)
    count, = struct.unpack_from("<H", data, start + 6)
    optional, = struct.unpack_from("<H", data, start + 20)
    table = start + 24 + optional
    require(1 <= count <= 96 and table + 40 * count <= len(data), "Invalid PE section count")
    entries = []
    for i in range(count):
        name, virtual, _, raw, offset = struct.unpack_from("<8sIIII", data, table + 40*i)
        label = name.rstrip(b"\0").decode("ascii")
        require(offset + raw <= len(data), "Truncated PE section")
        entries.append(dict(name=label, virtual_bytes=virtual, file_bytes=raw))
    require(any(s["name"] == ".text" and s["file_bytes"] > 0 for s in entries), "Missing code")
    padding = len(data) - sum(s["file_bytes"] for s in entries)
    require(padding >= 0, "Overlapping PE section totals")
    return dict(sha256=digest(path), file_bytes=len(data), sections=entries,
                headers_and_other_bytes=padding)


def measure(directory, profile, msix=None, signed=False, objdump=None):
    require(not signed or msix, "Select a signed package")
    check(directory, msix, signed, objdump)
    layout = directory / "layout"
    zipfile = directory / (PACKAGE + ".zip")
    meta = json.loads((layout / "build.json").read_text(encoding="utf-8"))
    payload = {f.relative_to(layout).as_posix(): f.stat().st_size for f in layout.rglob("*") if f.is_file()}
    with ZipFile(zipfile) as portable:
        packed = sum(item.file_size for item in portable.infolist())
    result = dict(profile=profile, target=meta["target"], compiler=meta["compiler"],
                  version=meta["version"], package_version=manifest(layout)["Version"],
                  cargo_lock_sha256=meta["cargo_lock_sha256"], zip_bytes=zipfile.stat().st_size,
                  zip_sha256=digest(zipfile), extracted_bytes=packed,
                  layout_bytes=sum(payload.values()), files=payload,
                  images={name: sections(layout / name) for name in BIN + QPDF_FILES})
    if msix:
        result.update(msix_bytes=msix.stat().st_size, msix_sha256=digest(msix), signed=signed)
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--profile", required=True, choices=("release", "release-small", "release-plain"))
    parser.add_argument("--msix", type=Path)
    parser.add_argument("--signed", action="store_true")
    parser.add_argument("--objdump")
    args = parser.parse_args()
    report = measure(args.directory, args.profile, args.msix, args.signed, args.objdump)
    with args.out.open("x", encoding="utf-8") as stream:
        json.dump(report, stream, indent=2, allow_nan=False)
        stream.write("\n")
    print(f'ZIP {report["zip_bytes"]} bytes, extracted {report["extracted_bytes"]}, layout {report["layout_bytes"]}')
