"""Check the exported storyboard and its exact binary cache. All QA is offline."""
import argparse
import csv
from hashlib import sha256
import os
from pathlib import Path
import subprocess
import sys
import tempfile

import numpy as np
from PIL import Image

EXPECTED = {"read": 1, "look": 2, "turn": 6, "work": 1, "saved": 8, "attention": 1}


def get_frame(path):
    with Image.open(path) as im:
        assert im.size == (384, 384) and im.mode == "RGBA"
        return np.array(im)


def inspect(directory, cache):
    with (directory / "clips.csv").open(newline="", encoding="utf-8") as f:
        manifest = list(csv.DictReader(f))
    assert len(manifest) == 19
    still = get_frame(directory / "read-0.png")
    assert still[350:367, 128, 3].min() >= 248
    if cache is not None:
        strips = np.frombuffer((cache / "strips.bin").read_bytes(), np.uint8).reshape(-1, 128)
        indices = np.frombuffer((cache / "index.bin").read_bytes(), "<u2").reshape(19, 384, 12)
        assert 0 < len(strips) <= 65536
        assert len(set(map(bytes, strips))) == len(strips), "redundant strips"
        ids, first = np.unique(indices, return_index=True)
        assert np.array_equal(ids, np.arange(len(strips))), "unreferenced or unknown strips"
        assert (first[1:] > first[:-1]).all(), "unexpected strip order"
        print(f"{strips.shape[0]} strips + index = {strips.nbytes + indices.nbytes} "
              f"bytes in place of {still.size * len(manifest)}")
    pos = 0
    for index, (name, count) in enumerate(EXPECTED.items(), 1):
        previous = None
        assembly = (cache / (name + ".bgra")).read_bytes() if cache else None
        if assembly is not None:
            assert len(assembly) == count * still.size
        changed = []
        for frame in range(count):
            row = manifest[pos]
            pos += 1
            assert row["state"] == f"A{index:02d}" and row["tag"] == name
            assert int(row["frame"]) == frame and int(row["milliseconds"]) == 100
            assert row["hold"] == str(frame == count - 1 and name != "saved").lower()
            assert (row["anchor_x"], row["anchor_y"]) == ("128", "372")
            current = get_frame(directory / f"{name}-{frame}.png")
            mask = current[:, :, 3]
            assert mask[:2].max() == mask[-2:].max() == mask[:, :2].max() == mask[:, -2:].max() == 0
            assert np.array_equal(current[261:], still[261:]), "books or boots moved"
            assert np.array_equal(mask, still[:, :, 3]), f"layered window outline changed at {name}-{frame}"
            if name == "look":
                assert np.array_equal(current[130:], still[130:])
            if assembly is not None:
                raw = np.frombuffer(assembly, np.uint8, current.size, frame * current.size).reshape(current.shape)
                decoded = strips[indices[pos - 1]].reshape(raw.shape)
                assert np.array_equal(raw, decoded), f"strip map changed {name}-{frame}"
                assert np.array_equal(mask, raw[:, :, 3])
                assert (raw[:, :, :3] <= mask[:, :, None]).all()
                straight = current[:, :, 2::-1].astype(np.int32)
                diff = straight * mask[:, :, None] - raw[:, :, :3].astype(np.int32) * 255
                assert np.abs(diff).max() <= 255
            if name == "saved" and frame == count - 1:
                assert np.array_equal(current, still)
            elif name != "read":
                assert not np.array_equal(current, still)
            if previous is not None:
                pixels = int(np.any(current != previous, axis=2).sum())
                assert pixels > 50
                changed.append(pixels)
            previous = current
        print(f"A{index:02d} {name:<12} {count} frame(s)  changes={changed}"
              + (f"  sha256={sha256(assembly).hexdigest()}" if assembly else ""))


def renderer(cache, timings):
    """Compare the decoder with the original renderer, using the export's raw rasters."""
    source = Path(__file__).resolve().parents[2] / "crates/desktop/src/atlas.rs"
    with tempfile.TemporaryDirectory() as tmp:
        test = Path(tmp) / ("renderer.exe" if os.name == "nt" else "renderer")
        subprocess.run(["rustc", "--test", "--edition=2024", "-O", "-D", "warnings",
                        "--cfg", 'feature="lab-baselines"', source, "-o", test], check=True)
        env = dict(os.environ, MIRELLE_ATLAS_CACHE=str(cache.resolve()))
        env.pop("MIRELLE_ATLAS_BENCH", None)
        env.pop("MIRELLE_REGION_BENCH", None)
        command = [test, "--ignored", "--nocapture", "--exact", "tests::all_drawings_match_at_every_scale"]
        if timings:
            timings.mkdir(parents=True)
        for session in range(1, 4 if timings else 2):
            if timings:
                env["MIRELLE_ATLAS_BENCH"] = str((timings / f"strips-{session}.csv").resolve())
                env["MIRELLE_ATLAS_SEED"] = str(40 + session)
            result = subprocess.run(command, env=env, check=True, text=True, stdout=subprocess.PIPE)
            print(result.stdout)
            assert "All 19 frames exact at 145 scales, 330335520 BGRA pixels" in result.stdout
            assert "All 52345 arbitrary prior and current frame pairs reconstruct exactly" in result.stdout
            assert "49300 one-request transfers checked" in result.stdout
            if timings:
                path = timings / f"region-{session}.csv"
                env["MIRELLE_REGION_BENCH"] = str(path.resolve())
                subprocess.run([*command[:-1], "tests::retained_surface_cost"], env=env, check=True)
                assert path.is_file()
        if timings:
            subprocess.run([sys.executable, Path(__file__).with_name("summarize.py"),
                            *sorted(timings.glob("strips-*.csv")), "--out", timings / "summary.json"], check=True)
            subprocess.run([sys.executable, Path(__file__).with_name("summarize.py"),
                            *sorted(timings.glob("region-*.csv")), "--out", timings / "regions.json"], check=True)


def preview(directory, movie):
    # Export the exact in-app frames with pauses that stand in for user input.
    # The app has no media decoder or autoplay loop. The preview is silent.
    poses = []
    for tag, hold in [("read", 14), ("look", 6), ("turn", 10), ("work", 14),
                      ("attention", 11), ("turn", 6), ("work", 11), ("saved", 0), ("read", 15)]:
        poses.extend((tag, i) for i in range(EXPECTED[tag]))
        poses.extend([(tag, EXPECTED[tag] - 1)] * hold)
    with tempfile.TemporaryDirectory() as tmp:
        for index, (tag, i) in enumerate(poses):
            source = directory / f"{tag}-{i}.png"
            (Path(tmp) / f"{index:03}.png").write_bytes(source.read_bytes())
        subprocess.run([
            "ffmpeg", "-hide_banner", "-loglevel", "error", "-n", "-framerate", "10", "-i",
            str(Path(tmp) / "%03d.png"), "-f", "lavfi", "-i", "color=c=0xECF1F4:s=480x432:r=10",
            "-filter_complex", "[1:v][0:v]overlay=x=48:y=24:format=auto:shortest=1,format=yuv420p",
            "-c:v", "libx264", "-crf", "15", "-preset", "medium", "-movflags", "+faststart",
            "-an", str(movie)], check=True)
    print(f"Exported {len(poses)} preview frames.")


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Python assertions are required.")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--cache", type=Path, help="Override the default cache directory with raw sheets and strip map")
    parser.add_argument("--preview", type=Path, help="Optional new MP4 for review")
    parser.add_argument("--scales", action="store_true", help="Check every integer DPI from 96 to 240 inclusive")
    parser.add_argument("--timings", type=Path, help="New folder for three paired B16 runs, including --scales")
    args = parser.parse_args()
    cache = args.cache or args.directory / "cache"
    inspect(args.directory, cache)
    if args.scales or args.timings:
        renderer(cache, args.timings)
    if args.preview:
        preview(args.directory, args.preview)
