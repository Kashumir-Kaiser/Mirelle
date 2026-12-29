"""Build the portable Windows preview, inventory and MSIX layout. Python 3.11+."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import tempfile
import tomllib
import urllib.request
from xml.sax.saxutils import escape
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
WORKSPACE = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]
VERSION = WORKSPACE["package"]["version"]
MSIX_VERSION = WORKSPACE["metadata"]["mirelle"]["msix-version"]
QPDF_VERSION = "12.4.4"
QPDF_NAME = f"qpdf-{QPDF_VERSION}-msvc64"
QPDF_URL = f"https://github.com/qpdf/qpdf/releases/download/v{QPDF_VERSION}/{QPDF_NAME}.zip"
QPDF_SHA = "1923ff288877af3ed67dcf3cfa2ef17eebb7e7b230f6775beeb2aa85dbd6cdad"
QPDF_FILES = ["qpdf.exe", "qpdf30.dll", "msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"]
BIN = ["Mirelle.exe", "mirelle-worker.exe"]
GNU = "x86_64-pc-windows-gnu"
MSVC = "x86_64-pc-windows-msvc"
PACKAGE = f"Mirelle-{VERSION}-win64"


def digest(file):
    with file.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def text(command):
    return subprocess.check_output(command, cwd=ROOT, encoding="utf-8").strip()


def write_text(file, data):
    file.write_text(data, encoding="utf-8", newline="\n")


def json_file(file, obj):
    write_text(file, json.dumps(obj, ensure_ascii=False, sort_keys=True, indent=2) + "\n")


def require(test, message):
    if not test:
        raise ValueError(message)


def validate_identity(publisher, version):
    # Identity Version has four UInt16 components. The Windows manifest
    # schema forbids a zero major, even for a 0.x engineering preview.
    require(re.fullmatch(r"[1-9][0-9]{0,4}(?:\.(?:0|[1-9][0-9]{0,4})){3}", version)
            and all(int(n) <= 65535 for n in version.split(".")), "Invalid MSIX version")
    require(publisher.startswith("CN=") and publisher[3:].strip()
            and all(ord(c) >= 32 for c in publisher), "Provide a certificate subject with CN=")


def runtime(archive, dest, offline):
    if not archive.exists():
        require(not offline, f"Missing verified offline cache file {archive}")
        archive.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=archive.parent) as tmp:
            downloaded = Path(tmp) / "qpdf.zip"
            with urllib.request.urlopen(QPDF_URL, timeout=90) as src, downloaded.open("wb") as out:
                require(src.geturl().startswith("https://"), "Unsafe redirect")
                shutil.copyfileobj(src, out)
            require(digest(downloaded) == QPDF_SHA, "qpdf archive checksum mismatch")
            downloaded.replace(archive)
    require(digest(archive) == QPDF_SHA, "qpdf archive checksum mismatch")
    with ZipFile(archive) as bundle:
        for name in QPDF_FILES:
            (dest / name).write_bytes(bundle.read(f"{QPDF_NAME}/bin/{name}"))


def check_previous(layout, package):
    """Only replace a complete previous tool-owned build with known entries."""
    def inventory(folder):
        known = {}
        for path in folder.rglob("*"):
            require(not path.is_symlink() and not getattr(path, "is_junction", lambda: False)()
                    and not (getattr(path.lstat(), "st_file_attributes", 0) & 0x400),
                    "Redirect inside a package tree, choose a new --out")
            require(path.is_file() or path.is_dir(), "Unrecognized package entry")
            known[path.relative_to(folder)] = path.is_file()
        return known

    require(not layout.is_symlink() and layout.is_dir()
            and not (getattr(layout.lstat(), "st_file_attributes", 0) & 0x400)
            and inventory(layout) == inventory(package), "Unexpected layout, choose a new --out")
    records = (layout / "SHA256SUMS.txt").read_text(encoding="utf-8").splitlines()
    recorded = {name: value for value, name in (row.split("  ", 1) for row in records)}
    existing = {k: v for k, v in file_hashes(layout).items()
                if k not in {"AppxManifest.xml", "SHA256SUMS.txt"} and not k.startswith("Assets/")}
    require(recorded == existing, "Local package edits detected, choose a new --out")


def file_hashes(folder):
    return {p.relative_to(folder).as_posix(): digest(p) for p in sorted(folder.rglob("*")) if p.is_file()}


def portable_zip(path, folder, prefix):
    """Deterministic ZIP order, timestamps, flags and compression for fixed input bytes."""
    with ZipFile(path, "w") as archive:
        for relative in file_hashes(folder):
            info = ZipInfo(f"{prefix}/{relative}", (2000, 1, 1, 0, 0, 0))
            info.create_system = 0
            info.external_attr = 0x20
            archive.writestr(info, (folder / relative).read_bytes(), ZIP_DEFLATED, compresslevel=9)


def verify_pe(path):
    data = path.read_bytes()
    require(data[:2] == b"MZ", f"Missing PE header in {path.name}")
    offset = struct.unpack_from("<I", data, 60)[0]
    require(data[offset:offset + 6] == b"PE\0\0\x64\x86", f"Expected AMD64 in {path.name}")
    if path.name == "Mirelle.exe":
        require(struct.unpack_from("<H", data, offset + 24 + 68)[0] == 2, "Shell must be a GUI executable")


def copy_notices(folder, cargo, target):
    """Use Cargo's resolved platform graph. Exclude test-only and build-only tools."""
    doc = json.loads(text(["cargo", "metadata", *cargo, "--format-version", "1", "--filter-platform", target]))
    lookup = {p["id"]: p for p in doc["packages"]}
    graph = {
        node["id"]: {dep["pkg"] for dep in node["deps"] if any(k["kind"] is None for k in dep["dep_kinds"])}
        for node in doc["resolve"]["nodes"]
    }
    pending = list(doc["workspace_members"])
    selected = set()
    while pending:
        ident = pending.pop()
        if ident not in selected:
            pending.extend(graph[ident])
            selected.add(ident)

    notice = folder / "Notices"
    shutil.copytree(HERE / "notices", notice)
    sysroot = Path(text(["rustc", "--print", "sysroot"]))
    rust_notice = sysroot / "share/doc/rust/COPYRIGHT-library.html"
    require(rust_notice.exists(), "Install the Rust standard library copyright notices.")
    shutil.copyfile(rust_notice, notice / "Rust-standard-library.html")
    rust_docs = []
    licenses = {}
    components = []
    lock = tomllib.loads((ROOT / "Cargo.lock").read_text(encoding="utf-8"))
    crates = {(p["name"], p["version"]): p["checksum"] for p in lock["package"] if "checksum" in p}

    def component(name, version, reference, sha, expression=None, typ="library"):
        item = {"type": typ, "name": name, "version": version, "bom-ref": reference}
        if reference.startswith("pkg:"):
            item["purl"] = reference
        if sha:
            item["hashes"] = [{"alg": "SHA-256", "content": sha}]
        if expression:
            item["licenses"] = [{"expression": expression}]
        components.append(item)

    for ident in sorted(selected):
        p = lookup[ident]
        if not p["source"]:
            continue
        name, version = p["name"], p["version"]
        reference = f"pkg:cargo/{name}@{version}"
        component(name, version, reference, crates[(name, version)], p["license"])
        base = Path(p["manifest_path"]).parent
        docs = [f for f in sorted(base.iterdir()) if f.is_file() and
                f.name.lower().startswith(("license", "licence", "copying", "notice"))]
        if name == "libdeflate-sys":
            docs.append(base / "libdeflate/COPYING")
        require(docs, f"No notices found for {reference}")
        indexes = []
        for file in docs:
            data = file.read_text(encoding="utf-8").strip()
            if data not in licenses:
                licenses[data] = len(licenses) + 1
            indexes.append(str(licenses[data]))
        rust_docs.append(f"{name} {version}    {p['license']}    [{', '.join(indexes)}]")
    rust_docs += [f"\n[{number}]\n{body}" for body, number in licenses.items()]
    write_text(notice / "Rust-crates.txt", "\n".join(rust_docs) + "\n")
    component("qpdf", QPDF_VERSION, f"pkg:generic/qpdf@{QPDF_VERSION}?arch=x86_64&os=windows",
              QPDF_SHA, "Apache-2.0", "application")
    for lib, version, license_id in [("openssl", "3.5.10", "Apache-2.0"), ("zlib", "1.4", "Zlib"),
                                     ("libjpeg-turbo", "3.2.1", "BSD-3-Clause AND IJG")]:
        component(lib, version, f"pkg:generic/{lib}@{version}", None, license_id)
    for name in [*BIN, *QPDF_FILES]:
        component(name, VERSION if name in BIN else QPDF_VERSION if name.startswith("qpdf") else "14",
                  "binary-" + name, digest(folder / name), typ="file")
    bom = {"bomFormat": "CycloneDX", "specVersion": "1.5", "version": 1,
           "metadata": {"component": {"type": "application", "name": "Mirelle", "version": VERSION}},
           "components": components}
    json_file(folder / "sbom.cdx.json", bom)
    json_file(folder / "build.json", {"version": VERSION, "compiler": text(["rustc", "--version"]),
              "target": target, "qpdf": {"archive": QPDF_URL, "sha256": QPDF_SHA},
              "cargo_lock_sha256": digest(ROOT / "Cargo.lock"),
              "assets_sha256": digest(ROOT / "docs/reference/mirelle.png")})


def release_flags(target, target_dir, cargo_home):
    # Map builders' home and checkout paths out of Rust diagnostics embedded
    # in the executables. Encoded flags preserve paths containing spaces.
    roots = [(ROOT, "/mirelle"), (target_dir, "/build"), (cargo_home, "/cargo")]
    paths = sorted(((str(root.resolve()), name) for root, name in roots),
                   key=lambda entry: len(entry[0]))
    flags = [f"--remap-path-prefix={path}={name}" for path, name in paths]
    # More specific remaps come last. rustc uses the last matching prefix.
    flags.extend(["-C", "link-arg=-Wl,--no-insert-timestamp" if target == GNU else "link-arg=/Brepro"])
    return "\x1f".join(flags)


def build(args):
    from artwork import check_build
    validate_identity(args.publisher, args.version)
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    art = args.art.resolve()
    binaries = args.target_dir.resolve() / args.target / args.profile
    cargo = ["--locked"]
    if args.offline:
        cargo.append("--offline")
    if not args.skip_build:
        environment = os.environ.copy()
        environment["MIRELLE_ART_DIR"] = str(art)
        cargo_home = Path(environment.get("CARGO_HOME") or Path.home() / ".cargo")
        environment["CARGO_ENCODED_RUSTFLAGS"] = release_flags(args.target, args.target_dir, cargo_home)
        subprocess.run(["cargo", "build", *cargo, "--target", args.target, "--target-dir",
                        str(args.target_dir.resolve()), "--profile", args.profile,
                        "-p", "mirelle-desktop", "-p", "mirelle-worker"], cwd=ROOT, check=True, env=environment)
    with tempfile.TemporaryDirectory(dir=out) as tmp:
        scratch = Path(tmp)
        package = scratch / PACKAGE
        package.mkdir()
        for name in BIN:
            shutil.copyfile(binaries / name, package / name)
        check_build(package / "Mirelle.exe", art / "cache")
        runtime(args.qpdf.resolve(), package, args.offline)
        for name in [*BIN, *QPDF_FILES]:
            verify_pe(package / name)
        copy_notices(package, cargo, args.target)
        shutil.copyfile(ROOT / "docs/quick-start.txt", package / "Read me.txt")
        write_text(package / "SHA256SUMS.txt", "".join(
            f"{value}  {name}\n" for name, value in file_hashes(package).items()))
        archive = scratch / f"{PACKAGE}.zip"
        portable_zip(archive, package, PACKAGE)
        with ZipFile(archive) as data:
            require(data.testzip() is None, "Damaged portable archive")
        sample = scratch / "Mirelle-samples.zip"
        portable_zip(sample, ROOT / "tests/fixtures/reference", "Mirelle samples")
        manifest = (HERE / "AppxManifest.xml").read_text(encoding="utf-8")
        manifest = manifest.replace("@VERSION@", args.version)
        manifest = manifest.replace("@PUBLISHER@", escape(args.publisher, {'"': "&quot;"}))
        write_text(package / "AppxManifest.xml", manifest)
        (package / "Assets").mkdir()
        for size in [44, 50, 150]:
            name = f"logo{size}.png"
            shutil.copyfile(art / name, package / "Assets" / name)
        layout = out / "layout"
        if layout.exists():
            check_previous(layout, package)
            # Keep replacement inside this owned build tree.
            layout.replace(scratch / "old-layout")
        package.replace(layout)
        for file in [archive, sample]:
            final = out / file.name
            file.replace(final)
            print(f"{digest(final)}  {final.name} ({final.stat().st_size:,} bytes)")
    print(f"MSIX layout   {layout}")
    return layout


def arguments():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--target", choices=[GNU, MSVC], default=MSVC if os.name == "nt" else GNU)
    p.add_argument("--target-dir", type=Path, default=ROOT / "target")
    p.add_argument("--out", type=Path, default=ROOT / "dist")
    p.add_argument("--art", type=Path, default=ROOT / "target/mirelle-art")
    p.add_argument("--profile", choices=["release", "release-small", "release-plain"], default="release")
    p.add_argument("--qpdf", type=Path, default=ROOT / f"target/downloads/{QPDF_NAME}.zip")
    p.add_argument("--publisher", default="CN=Mirelle Development")
    p.add_argument("--version", default=MSIX_VERSION)
    p.add_argument("--skip-build", action="store_true", help="Use a previously verified build and generated artwork.")
    p.add_argument("--offline", action="store_true", help="Require cached crates and a verified local qpdf ZIP.")
    return p.parse_args()


if __name__ == "__main__":
    build(arguments())
