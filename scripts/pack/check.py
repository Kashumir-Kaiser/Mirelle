"""Read-only validation of the generated ZIP, fixtures and optional MSIX payload."""

import argparse
import base64
import hashlib
import json
from pathlib import Path
from urllib.parse import unquote
import subprocess
import xml.etree.ElementTree as ET
from zipfile import ZipFile

from assemble import BIN, PACKAGE, QPDF_FILES, ROOT, file_hashes, require, validate_identity, verify_pe


def sha(content):
    return hashlib.sha256(content).hexdigest()


def manifest(folder, publisher=None, version=None):
    xml = ET.parse(folder / "AppxManifest.xml")
    identity = xml.find("{*}Identity")
    require(len(xml.findall("{*}Identity")) == 1, "Expected a single package identity")
    validate_identity(identity.get("Publisher", ""), identity.get("Version", ""))
    if publisher is not None:
        require(identity.get("Publisher") == publisher, "Unexpected publisher")
    if version is not None:
        require(identity.get("Version") == version, "Unexpected package version")
    require(identity.attrib["Name"] == "Mirelle.Desktop" and
            identity.attrib["ProcessorArchitecture"] == "x64", "Wrong identity")
    families = xml.findall(".//{*}TargetDeviceFamily")
    require(len(families) == 1 and families[0].get("Name") == "Windows.Desktop" and
            families[0].get("MinVersion") == "10.0.26100.0", "Wrong Windows target")
    apps = xml.findall(".//{*}Application")
    require(len(apps) == 1 and apps[0].get("Id") == "Mirelle" and
            apps[0].get("Executable") == BIN[0], "Unexpected application")
    uap = "{http://schemas.microsoft.com/appx/manifest/uap/windows10/10}"
    require("EntryPoint" not in apps[0].attrib and "StartPage" not in apps[0].attrib and
            apps[0].get(uap + "TrustLevel") == "mediumIL" and
            apps[0].get(uap + "RuntimeBehavior") == "packagedClassicApp", "Unexpected execution model")
    require([c.get("Name") for c in xml.findall(".//{*}Capability")] == ["runFullTrust"], "Unexpected capability")
    require(not xml.findall(".//{*}Extension"), "Unexpected extension")
    require({path.name for path in (folder / "Assets").iterdir()} ==
            {"logo44.png", "logo50.png", "logo150.png"}, "Unexpected assets")
    for size in [44, 50, 150]:
        data = (folder / "Assets" / f"logo{size}.png").read_bytes()
        require(data[:8] == b"\x89PNG\r\n\x1a\n" and data[12:16] == b"IHDR" and
                data[16:24] == size.to_bytes(4, "big") * 2, "Logo dimensions")
    return identity.attrib


def msix(path, expected, signed):
    with ZipFile(path) as file:
        require(file.testzip() is None, "MSIX CRC mismatch")
        members = {unquote(name).replace("\\", "/"): name for name in file.namelist()}
        require(len({name.casefold() for name in members}) == len(file.infolist()), "Duplicate MSIX entry")
        require(("AppxSignature.p7x" in members) == signed, "Unexpected MSIX signature state")
        special = {"AppxBlockMap.xml", "[Content_Types].xml"}
        if signed:
            special.update({"AppxSignature.p7x", "AppxMetadata/CodeIntegrity.cat"})
        require(members.keys() - special == expected.keys(), "MSIX contains an unexpected payload")
        blocks = ET.fromstring(file.read(members["AppxBlockMap.xml"]))
        require(blocks.attrib["HashMethod"].endswith("#sha256"), "Expected SHA-256 blocks")
        seen = set()
        for node in blocks.findall("{*}File"):
            name = node.get("Name").replace("\\", "/")
            require(name in members and name not in seen, f"Bad block entry {name}")
            seen.add(name)
            data = file.read(members[name])
            require(len(data) == int(node.get("Size")), f"Bad size {name}")
            if name in expected:
                require(sha(data) == expected[name], f"MSIX does not match build for {name}")
            hashed = [base64.b64encode(hashlib.sha256(data[i:i + 65536]).digest()).decode()
                      for i in range(0, len(data), 65536)]
            require(hashed == [b.get("Hash") for b in node.findall("{*}Block")], f"Bad blocks {name}")
        require(expected.keys() <= seen, "Missing MSIX block-map records")
        require("[Content_Types].xml" in members, "Missing content types")
    if signed:
        subprocess.run(["signtool.exe", "verify", "/pa", "/v", str(path)], check=True)


def check(out, package=None, signed=False, objdump=None, publisher=None, version=None):
    folder = out / "layout"
    layout = file_hashes(folder)
    portable = {k: v for k, v in layout.items() if k != "AppxManifest.xml" and not k.startswith("Assets/")}
    expected = {name: hashval for hashval, name in (
        line.split("  ", 1) for line in (folder / "SHA256SUMS.txt").read_text(encoding="utf-8").splitlines())}
    require(expected == {k: v for k, v in portable.items() if k != "SHA256SUMS.txt"}, "Build checksums")
    require({name for name in portable if name.lower().endswith((".exe", ".dll"))} == set(BIN + QPDF_FILES),
            "Unexpected executable")
    for name in [*BIN, *QPDF_FILES]:
        verify_pe(folder / name)
    # Both linkers keep this imported function name in a QA build. Apply
    # the guard even on SDK hosts where objdump is unavailable.
    require(b"EventWriteString" not in (folder / BIN[0]).read_bytes(),
            "Lab ETW instrumentation must be excluded from release packages")
    if objdump:
        system = {"advapi32", "bcrypt", "bcryptprimitives", "comctl32", "comdlg32", "combase", "crypt32", "dwmapi",
                  "gdi32", "kernel32", "msvcrt", "ntdll", "ole32", "oleaut32", "propsys", "psapi", "rpcrt4",
                  "secur32", "shell32", "shlwapi", "user32", "userenv", "usp10", "uxtheme", "version", "ws2_32",
                  "winmm", "windowscodecs", "wtsapi32", "shcore", "uiautomationcore", "runtimeobject"}
        for name in [*BIN, *QPDF_FILES]:
            data = subprocess.check_output([objdump, "-p", str(folder / name)], encoding="utf-8", errors="replace")
            imports = [s.split("DLL Name: ")[1].strip().lower() for s in data.splitlines() if "DLL Name: " in s]
            for dll in imports:
                require(dll in QPDF_FILES or dll.startswith(("api-ms-win-", "ext-ms-win-"))
                        or dll.removesuffix(".dll") in system, f"Unaccounted import {name} -> {dll}")
            if name == BIN[0]:
                require(not set(QPDF_FILES).intersection(imports) and "windowscodecs.dll" not in imports,
                        "Shell must not import a file engine")
    with ZipFile(out / f"{PACKAGE}.zip") as file:
        require(len(file.namelist()) == len(portable), "Wrong file count")
        for name, check_hash in portable.items():
            require(sha(file.read(f"{PACKAGE}/{name}")) == check_hash, f"ZIP mismatch {name}")
    with ZipFile(out / "Mirelle-samples.zip") as file:
        source = ROOT / "tests/fixtures/reference/manifest.json"
        manifest_bytes = file.read("Mirelle samples/manifest.json")
        require(manifest_bytes == source.read_bytes(), "Fixture manifest changed")
        meta = json.loads(manifest_bytes)
        require(len(file.namelist()) == len(meta["files"]) + 1, "Unexpected fixture")
        for name, record in meta["files"].items():
            data = file.read("Mirelle samples/" + name)
            require(sha(data) == record["sha256"] and len(data) == record["size"], "Fixture mismatch")
    identity = manifest(folder, publisher, version)
    if package:
        msix(package, layout, signed)
    print(f"Verified {len(portable)} portable files and {len(meta['files'])} sample inputs")
    print(f"Manifest {identity['Name']} {identity['Version']} {identity['ProcessorArchitecture']}")
    if package:
        print(f"Verified {len(layout)} MSIX payload files, their SHA-256 blocks and archive CRCs")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=ROOT / "dist")
    parser.add_argument("--msix", type=Path)
    parser.add_argument("--signed", action="store_true")
    parser.add_argument("--objdump")
    parser.add_argument("--publisher", help="Exact expected certificate subject")
    parser.add_argument("--version", help="Exact expected MSIX version")
    args = parser.parse_args()
    require(not args.signed or args.msix, "Pass --msix with --signed")
    check(args.out, args.msix, args.signed, args.objdump, args.publisher, args.version)
