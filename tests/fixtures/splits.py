"""I04. Check all production splits and extractions with a second PDF implementation."""

import hashlib
import sys
from pathlib import Path

import pymupdf


def read(path):
    with pymupdf.open(path) as doc:
        return [
            (
                page.get_text().strip(),
                tuple(page.mediabox),
                tuple(page.cropbox),
                page.rotation,
                hashlib.sha256(page.get_pixmap(dpi=144, alpha=False).samples).digest(),
            )
            for page in doc
        ]


def verify(original):
    reference = read(original)
    assert [v[0] for v in reference] == [f"Page {i}" for i in range(1, 10)]
    total = 0
    root = original.parent
    assert not (root / "split-0").exists()
    for mask in range(1, 256):
        folder = root / f"split-{mask}"
        expected = []
        part = []
        for index, page in enumerate(reference):
            part.append(page)
            if mask & (1 << index):
                expected.append(part)
                part = []
        expected.append(part)
        names = [f"part-{i + 1:03}.pdf" for i in range(len(expected))]
        assert sorted(x.name for x in folder.iterdir()) == names, mask
        for name, pages in zip(names, expected, strict=True):
            assert read(folder / name) == pages, (mask, name)
            total += 1
    for i, pages in enumerate([[8, 9, 1, 8], [4], [1, 2, 3, 3, 4, 5]]):
        assert read(root / f"extract-{i}.pdf") == [reference[n - 1] for n in pages]
    assert total == 1279
    print(f"Verified {total} files in 255 directories and 3 extractions with PyMuPDF {pymupdf.VersionBind}")


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Enable Python assertions for verification.")
    verify(Path(sys.argv[1]))
