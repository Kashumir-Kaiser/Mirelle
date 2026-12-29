"""Independent decoders for files produced by the benchmark, outside the timed region."""
from functools import lru_cache
from hashlib import sha256
import json

import numpy as np
from PIL import Image, ImageOps
import pymupdf
from scipy.ndimage import gaussian_filter


def image_pair(src, dst, quality):
    with Image.open(src) as a, Image.open(dst) as b:
        assert a.mode == b.mode and a.size == b.size
        a.load()
        b.load()
        for field in ["icc_profile", "comment", "exif", "transparency"]:
            assert a.info.get(field) == b.info.get(field), field
        if src.suffix == ".png":
            assert a.text == b.text
            for y in range(0, a.height, 128):
                box = (0, y, a.width, min(y + 128, a.height))
                assert a.crop(box).tobytes() == b.crop(box).tobytes()
            return None
        if quality:
            return ssim(np.array(ImageOps.exif_transpose(a)), np.array(ImageOps.exif_transpose(b)))
    return None


def verify(folder, session):
    rows = [json.loads(line) for line in (folder / "results.jsonl").read_text().splitlines()]
    requests = json.loads((folder / "requests.json").read_text())
    assert requests == [r["request"] for r in rows]
    scores = []
    seen = set()
    saved_count = 0
    for index, row in enumerate(rows):
        job = row["request"]
        inputs = [folder / "corpus" / x for x in job["inputs"]]
        base = folder / str(index)
        if job["operation"] == "cancel":
            assert row["cancel_code"] == "CANCELLED" and row["cancel_index"] == 1
            assert row["cancelled_before_part"] == 2 and 0 <= row["cancel_ms"] <= row["prepare_ms"]
            assert not row["candidates"] and row["saved"] == 0
        saved = [v for v in row["candidates"] if not v["skipped"]]
        assert len(saved) == row["saved"]
        directory = len(row["candidates"]) > 1
        out = base / "copies" if directory else base
        if not saved:
            assert not list(base.iterdir())
        else:
            assert {p.name for p in out.iterdir()} == {x["name"] for x in saved}
            if directory:
                assert [p.name for p in base.iterdir()] == ["copies"]
        for i, item in enumerate(row["candidates"]):
            if job["operation"] in ("image", "lossy", "structure"):
                assert item["skipped"] == (item["after"] >= item["before"])
            if not item["skipped"]:
                path = out / item["name"]
                assert path.stat().st_size == item["after"] > 0
                saved_count += 1
                if job["operation"] == "image":
                    key = (job["case"], inputs[i].name)
                    score = image_pair(inputs[i], path, key not in seen)
                    seen.add(key)
                    if score is not None:
                        scores.append({"case": job["case"], "input": key[1], "quality": job["quality"], "ssim": score})
        if job["operation"] != "image" and saved:
            verify_pdf(job, inputs, [out / v["name"] for v in saved], scores, seen)
    print(f"{saved_count} published files independently checked.")
    (session / "checks.json").write_text(json.dumps({"saved": saved_count, "jobs": len(rows), "scores": scores},
                                                   indent=2) + "\n", encoding="utf-8")


def ssim(src, dst):
    """Mean SSIM of Rec.709 luma with an 11x11, sigma 1.5 population window.

    Process overlapping strips to bound outside-the-benchmark memory. Exclude
    the five-pixel edge so that no artificial border samples are scored.
    """
    assert src.shape == dst.shape and min(src.shape[:2]) > 10
    c1, c2 = (0.01 * 255) ** 2, (0.03 * 255) ** 2
    weights = np.array([0.2126, 0.7152, 0.0722])

    def blur(a):
        return gaussian_filter(a, sigma=1.5, radius=5)

    total, count = 0., 0
    for y in range(5, src.shape[0] - 5, 256):
        box = slice(y - 5, min(src.shape[0], y + 256 + 5))
        a, b = src[box] @ weights, dst[box] @ weights
        am, bm = blur(a), blur(b)
        variance = blur(a * a + b * b) - am * am - bm * bm
        cov = blur(a * b) - am * bm
        value = ((2 * am * bm + c1) * (2 * cov + c2) /
                 ((am * am + bm * bm + c1) * (variance + c2)))
        interior = value[5:-5, 5:-5]
        total += float(interior.sum())
        count += interior.size
    assert count == (src.shape[0] - 10) * (src.shape[1] - 10)
    return min(total / count, 1.)


def pixmap(page, dpi=144, clip=None):
    pix = page.get_pixmap(dpi=dpi, alpha=False, colorspace=pymupdf.csRGB, clip=clip)
    return np.frombuffer(pix.samples, np.uint8).reshape((pix.height, pix.width, 3))


def pages(path):
    with pymupdf.open(path) as pdf:
        assert not pdf.needs_pass and not pdf.is_repaired
        for p in pdf:
            dimensions = tuple(sorted((img[2], img[3]) for img in p.get_images(full=True)))
            yield (p.get_text(), tuple(p.mediabox), tuple(p.cropbox), p.rotation,
                   dimensions, sha256(pixmap(p)).hexdigest())


@lru_cache(maxsize=24)
def original(path):
    return list(pages(path))


def verify_pdf(job, inputs, outputs, scores, seen):
    before = [p for path in inputs for p in original(path)]
    op = job["operation"]
    if op in ("split", "split100"):
        batches = [[p] for p in before] if op == "split100" else [before[:1], before[1:7], before[7:]]
        for path, expected in zip(outputs, batches, strict=True):
            assert list(pages(path)) == expected
        return
    path, = outputs
    if op == "extract":
        before = [before[i - 1] for i in (1, 8, 9)]
    after = list(pages(path))
    if op == "lossy":
        assert [p[:-1] for p in before] == [p[:-1] for p in after]
    else:
        assert before == after, job
    key = (job["case"], inputs[0].name)
    if op not in ("lossy", "structure") or key in seen:
        return
    seen.add(key)
    with pymupdf.open(inputs[0]) as a, pymupdf.open(path) as b:
        for i, (src, dst) in enumerate(zip(before, after, strict=True)):
            if src[-1] == dst[-1]:
                score = 1.0
            else:
                score = ssim(pixmap(a[i]), pixmap(b[i]))
            if src[4]:
                crop = pymupdf.Rect(20, 40, 212, 230)
                left = pixmap(a[i], 300, crop)
                right = pixmap(b[i], 300, crop)
                if op == "structure":
                    assert np.array_equal(left, right)
                crop_score = ssim(left, right)
            else:
                crop_score = None
            scores.append({"case": job["case"], "input": key[1], "page": i + 1,
                           "ssim": score, "crop_300_ssim": crop_score})
