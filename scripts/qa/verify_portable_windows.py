"""Check a portable Results folder against its trusted test kit on a separate QA host.

This verifies consistency and content. A local record cannot attest to its origin.
"""
import argparse
import csv
import hashlib
import io
import json
from pathlib import Path
from zipfile import ZipFile


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def digest(data):
    return hashlib.sha256(data).hexdigest().upper()


def startup(data):
    require(len(data) <= 65536, "Unexpected timing file size")
    rows = list(csv.reader(io.StringIO(data.decode("utf-8-sig")), strict=True))
    require(len(rows) == 52 and rows[0] == ["iteration", "route", "reader_us", "tray_us", "picker_us"],
            "Expected the first launch and 50 warm restarts")
    samples = []
    for index, row in enumerate(rows[1:]):
        route = "tray-event" if index % 2 else "reader"
        require(len(row) == 5 and row[:2] == [str(index), route], f"Wrong route or order at {index}")
        require(all(v.isascii() and v.isdecimal() for v in row[2:]), f"Invalid clock at {index}")
        reader, tray, picker = map(int, row[2:])
        require(0 < reader <= tray <= picker, f"Reversed launch times at {index}")
        samples.append((reader, tray, picker))
    p95 = [sorted(column)[47] for column in zip(*samples[1:])]
    require(samples[0][2] <= 2_000_000 and p95[2] <= 500_000, "B01 time limit exceeded")
    return {key: dict(first_us=samples[0][i], warm_p95_us=p95[i])
            for i, key in enumerate(("reader", "tray", "picker"))}


def audit(root, kit):
    if not __debug__:
        raise RuntimeError("Independent document verification requires Python assertions")
    from verify_install import direct_items, verify
    require({p.name for p in direct_items(root)} == {"complete.json", "startup.csv", "Output"},
            "Incomplete or unexpected Results folder")
    marker = json.loads((root / "complete.json").read_text(encoding="ascii"))
    data = (root / "startup.csv").read_bytes()
    build = marker["windows_build"]
    require(type(build) is int and build >= 26100, "Unsupported Windows build")
    with ZipFile(kit) as archive:
        prefix = "Mirelle Windows check/"
        expected = dict(version=1, windows_build=build, timings=digest(data),
                        inventory=digest(archive.read(prefix + "inventory.json")),
                        driver=digest(archive.read(prefix + "portable-windows.ps1")))
    require(marker == expected, "Different kit or altered timing record")
    return dict(windows_build=build, startup=startup(data), outputs=verify(root / "Output"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("results", type=Path)
    parser.add_argument("kit", type=Path)
    args = parser.parse_args()
    print(json.dumps(audit(args.results, args.kit), indent=2, allow_nan=False))
