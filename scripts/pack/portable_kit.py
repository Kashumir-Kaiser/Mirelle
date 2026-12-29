"""Build the optional clean-machine UI test archive from an already built preview."""
import argparse
import json
from pathlib import Path
import shutil
from tempfile import TemporaryDirectory
from zipfile import ZipFile

from assemble import PACKAGE, ROOT, digest, file_hashes, portable_zip, require
from check import check

GUIDE = """Mirelle portable compatibility check

For normal use, open the Mirelle-0.1.1-win64 folder and start Mirelle.exe.
Read the safety guidance in Read me.txt. Use disposable test files only.

For QA on a new Windows 11 x64 24H2 or newer test desktop
1. Check the downloaded kit's SHA256 against a trusted copy. The internal
   inventory detects file changes but cannot establish trust in the archive.
2. Use Extract All in File Explorer to a short, new local NTFS path on
   the profile drive. Use a standard user with no other Mirelle installation.
3. From this folder in Windows PowerShell 5.1 x64, run
   .\\portable-windows.ps1
   Only run this if allowed by your security policy. Do not reduce security
   settings. If the unsigned app or scripts are blocked, record that result.
4. Leave the desktop unlocked and untouched until the check finishes.
   The first picker and 50 restarts are timed. UI Automation then exercises
   PDF and image operations on the included disposable inputs. The truncated
   PDF is intentional. Application errors and timeouts stop the check.
5. After the script finishes, quit the reader from the tray. Keep the entire
   Results folder, including complete.json. From the matching source folder
   on a separate QA computer with the test dependencies, run
   python scripts/qa/verify_portable_windows.py PATH_TO_RESULTS PATH_TO_KIT_ZIP
   Use the original trusted Windows check ZIP. A missing completion record,
   an incomplete timing series or incorrect document output fails the check.
   A successful run covers portable workflows only. The signed installation,
   reboot, isolation, accessibility and image quality checks remain separate.
"""


def build(dist, output):
    check(dist)
    require(not output.exists(), "Choose a new output path")
    with TemporaryDirectory() as tmp:
        root = Path(tmp)
        with ZipFile(dist / (PACKAGE + ".zip")) as archive:
            archive.extractall(root)
        with ZipFile(dist / "Mirelle-samples.zip") as archive:
            archive.extractall(root)
        (root / "Mirelle samples").rename(root / "Inputs")
        (root / "Inputs/invalid.pdf").write_bytes(b"%PDF-1.7 truncated")
        for name in ("packet.ps1", "activation.cs"):
            shutil.copyfile(ROOT / "scripts/qa" / name, root / name)
        rows = [dict(path=k, sha256=v) for k, v in file_hashes(root).items()]
        require(len(rows) == 32, "Check executable, UI observer and fixture inventory")
        (root / "inventory.json").write_text(json.dumps(rows, indent=2), encoding="ascii")
        shutil.copyfile(ROOT / "scripts/qa/portable-windows.ps1", root / "portable-windows.ps1")
        (root / "Start here.txt").write_text(GUIDE, encoding="ascii", newline="\r\n")
        portable_zip(output, root, "Mirelle Windows check")
        with ZipFile(output) as archive:
            require(archive.testzip() is None, "Damaged test kit")
    print(digest(output), output.name)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dist", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    build(args.dist, args.output)
