"""Local package regressions. No signing, trust changes or deployment."""
import base64
import hashlib
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from zipfile import ZipFile

import assemble
import check


class Identity(unittest.TestCase):
    def test_quad_and_certificate(self):
        for version in ["1.0.0.0", "65535.65535.65535.65535", assemble.MSIX_VERSION]:
            assemble.validate_identity("CN=Test", version)
        for version in ["0.1.0.0", "1.2.3", "01.2.3.4", "1.0.0.65536", "1.0.0.-10", "1.0.٠.2"]:
            with self.assertRaisesRegex(ValueError, "version"):
                assemble.validate_identity("CN=Test", version)
        for publisher in ["", "Test", "CN=", "CN=     ", "CN=Test\r\nUnexpected"]:
            with self.assertRaisesRegex(ValueError, "certificate"):
                assemble.validate_identity(publisher, "1.0.0.0")

    def test_actual_manifest_and_mismatches(self):
        with TemporaryDirectory() as folder:
            layout = Path(folder)
            assets = layout / "Assets"
            assets.mkdir()
            for n in (44, 50, 150):
                # The package checker reads only the IHDR. art.py decodes real logos.
                (assets / f"logo{n}.png").write_bytes(b"\x89PNG\r\n\x1a\n0000IHDR" + n.to_bytes(4, "big") * 2)
            source = (assemble.HERE / "AppxManifest.xml").read_text(encoding="utf-8")
            compiled = source.replace("@PUBLISHER@", "CN=Lab").replace("@VERSION@", assemble.MSIX_VERSION)
            target = layout / "AppxManifest.xml"
            target.write_text(compiled, encoding="utf-8")
            check.manifest(layout, "CN=Lab", assemble.MSIX_VERSION)
            with self.assertRaisesRegex(ValueError, "publisher"):
                check.manifest(layout, "CN=Other")
            with self.assertRaisesRegex(ValueError, "version"):
                check.manifest(layout, "CN=Lab", "2.0.0.0")
            for changed in [
                compiled.replace(assemble.MSIX_VERSION, "0.1.0.0"),
                compiled.replace("Windows.Desktop", "Windows.Universal"),
                compiled.replace('MinVersion="10.0.26100.0"', 'MinVersion="10.0.19041.0"'),
                compiled.replace("runFullTrust", "internetClient"),
                compiled.replace("mediumIL", "appContainer"),
                compiled.replace("Mirelle.exe", "mirelle-worker.exe"),
                compiled.replace("ProcessorArchitecture=\"x64\"", "ProcessorArchitecture=\"x86\""),
                compiled.replace('Id="Mirelle"', 'Id="Mirelle" EntryPoint="windows.partialTrustApplication"'),
                compiled.replace("</Applications>", "<Application/></Applications>"),
            ]:
                self.assertNotEqual(changed, compiled)
                target.write_text(changed, encoding="utf-8")
                with self.assertRaises(ValueError):
                    check.manifest(layout)


class Layout(unittest.TestCase):
    def test_build_paths_are_single_arguments_even_with_spaces(self):
        with TemporaryDirectory() as folder:
            cargo_home = Path(folder) / "user profile" / ".cargo"
            target = Path(folder) / "build output"
            for triple, linker in [(assemble.GNU, "--no-insert-timestamp"), (assemble.MSVC, "/Brepro")]:
                options = assemble.release_flags(triple, target, cargo_home).split("\x1f")
                self.assertIn(f"--remap-path-prefix={cargo_home.resolve()}=/cargo", options)
                self.assertIn(f"--remap-path-prefix={target.resolve()}=/build", options)
                self.assertIn(linker, options[-1])

    def test_package_tree_preserves_local_edits(self):
        with TemporaryDirectory() as folder:
            a, b = (Path(folder) / name for name in ("a", "b"))
            for tree in (a, b):
                tree.mkdir()
                file = tree / "data"
                file.write_bytes(b"sample")
                (tree / "SHA256SUMS.txt").write_text(f"{assemble.digest(file)}  data\n")
            assemble.check_previous(a, b)
            (a / "data").write_text("local edit")
            with self.assertRaisesRegex(ValueError, "Local package edits"):
                assemble.check_previous(a, b)
            (a / "scratch.txt").touch()
            with self.assertRaisesRegex(ValueError, "Unexpected layout"):
                assemble.check_previous(a, b)

    def test_missing_or_wrong_offline_runtime_cannot_be_extracted(self):
        with TemporaryDirectory() as folder:
            source = Path(folder) / "absent.zip"
            output = Path(folder) / "out"
            with self.assertRaisesRegex(ValueError, "Missing"):
                assemble.runtime(source, output, True)
            source.write_bytes(b"incorrect runtime")
            with self.assertRaisesRegex(ValueError, "checksum"):
                assemble.runtime(source, output, True)
            self.assertFalse(output.exists())

    def test_block_map_and_archive_checks(self):
        # Tiny, non-executable synthetic members. Two blocks include a short
        # tail so an omitted or changed last block is independently detectable.
        with TemporaryDirectory() as folder:
            archive = Path(folder) / "sample.msix"
            data = b"z" * 65536 + b"tail"
            expected = {"Data.bin": check.sha(data)}
            hashes = [base64.b64encode(hashlib.sha256(chunk).digest()).decode()
                      for chunk in (data[:65536], data[65536:])]
            blocks = "".join(f'<Block Hash="{h}"/>' for h in hashes)
            xml = ('<BlockMap HashMethod="http://www.w3.org/2001/04/xmlenc#sha256">'
                   f'<File Name="Data.bin" Size="{len(data)}">{blocks}</File></BlockMap>')

            def make(payload=data, mapping=xml, extra=None):
                with ZipFile(archive, "w") as bundle:
                    bundle.writestr("Data.bin", payload)
                    bundle.writestr("[Content_Types].xml", "<Types/>")
                    bundle.writestr("AppxBlockMap.xml", mapping)
                    if extra:
                        bundle.writestr(extra, b"extra")

            make()
            check.msix(archive, expected, False)
            with self.assertRaisesRegex(ValueError, "signature"):
                check.msix(archive, expected, True)
            for params in [dict(mapping=xml.replace(hashes[1], hashes[0])),
                           dict(mapping=xml.replace("#sha256", "#other")),
                           dict(payload=data[:-1]), dict(payload=data[:-1] + b"!"),
                           dict(extra="data.bin"), dict(extra="unlisted.txt"),
                           dict(extra="AppxSignature.p7x")]:
                make(**params)
                with self.assertRaises(ValueError):
                    check.msix(archive, expected, False)


if __name__ == "__main__":
    unittest.main()
