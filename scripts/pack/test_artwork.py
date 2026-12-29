"""End-to-end packaging guard with synthetic reference colors and a test container."""
import hashlib
from pathlib import Path
import struct
from tempfile import TemporaryDirectory
import unittest
from zipfile import ZipFile

from artwork import check_package, verify, FRAME, STRIP


def container(payload, flags=0x40000040):
    # Minimal header and a single read-only region. Never executed.
    header = bytearray(512)
    header[:2] = b"MZ"
    struct.pack_into("<I", header, 60, 128)
    struct.pack_into("<4sHH", header, 128, b"PE\0\0", 0x8664, 1)
    struct.pack_into("<H", header, 148, 240)
    struct.pack_into("<8sIIII", header, 392, b".rdata", len(payload), 4096, len(payload), 512)
    struct.pack_into("<I", header, 428, flags)
    return bytes(header) + payload


class EmbeddedDrawings(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        colors = [bytes([i, 23, 55, 255]) for i in range(18)]
        ids = [*range(17), 0, 17]
        cls.frames = [colors[i] * (FRAME // 4) for i in ids]
        cls.reference = b"".join(cls.frames)
        cls.strips = b"".join(c * (STRIP // 4) for c in colors)
        cls.index = b"".join(i.to_bytes(2, "little") * (FRAME // STRIP) for i in ids)
        cls.payload = cls.strips + cls.index

    def test_matches_all_nineteen_in_the_portable_archive(self):
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "Mirelle.zip"
            raw = Path(tmp) / "reference.bgra"
            raw.write_bytes(self.reference)
            with ZipFile(path, "w") as z:
                z.writestr("Mirelle/Mirelle.exe", container(self.payload))
            matched = check_package(path, raw)
            self.assertEqual(matched["frames"], 19)
            self.assertEqual(matched["saved_11_12_sha256"], hashlib.sha256(b"".join(self.frames[11:13])).hexdigest())
            self.assertEqual(matched["strips"]["offset"], 512)
            self.assertEqual(matched["index"]["offset"], 512 + len(self.strips))
            with ZipFile(path, "a") as z:
                z.writestr("Other/MIRELLE.EXE", container(self.payload))
            with self.assertRaisesRegex(ValueError, "one preview reader"):
                check_package(path, raw)

    def test_swapped_cover_frames_or_mutated_pixels_cannot_ship(self):
        changed = list(self.frames)
        changed[11], changed[12] = changed[12], changed[11]
        with self.assertRaisesRegex(ValueError, "drawing strips"):
            verify(container(self.payload), b"".join(changed))
        for location, label in ((11 * STRIP + 57, "strips"), (len(self.strips) + 12 * FRAME // STRIP * 2, "index")):
            damaged = bytearray(self.payload)
            damaged[location] ^= 1
            with self.assertRaisesRegex(ValueError, "drawing " + label):
                verify(container(damaged), self.reference)

    def test_rejects_extra_bytes_outside_section_and_invalid_reference(self):
        for bad in (container(b"") + self.payload, container(self.payload, 0xc0000040),
                    container(self.payload + self.payload), container(self.payload)[:-1]):
            with self.assertRaises(ValueError):
                verify(bad, self.reference)
        for changed in (self.reference[:-4], self.reference[:FRAME] * 19,
                        self.reference[:FRAME + 3] + b"\x00" + self.reference[FRAME + 4:]):
            with self.assertRaises(ValueError):
                verify(container(self.payload), changed)
