"""Validate the packaged CycloneDX bill against the pinned 1.5 public schema.

The developer can seed a cache on a connected build host, then pass --offline.
No dependency or schema download is performed by the application.
"""
import argparse
import json
from pathlib import Path
import urllib.request

from jsonschema import Draft7Validator
from referencing import Registry, Resource
from referencing.jsonschema import DRAFT7

from assemble import BIN, QPDF_FILES, digest, require, ROOT

SCHEMAS = {
    "bom-1.5.schema.json": "067f7824b08653839ea050ae9e09ca48375eadc2652b0e2a299476e7db90335b",
    "spdx.schema.json": "4f6e2b05c05d26a4f2dc5879fbc2fca94b0a28db46289d0c51345621b71cfbfc",
    "jsf-0.82.schema.json": "8bae002c25e723db7ee1f26afde680ae1a2b1a8f6b4b4b0fd65dc3becb090aae",
}


def verify(layout, cache, offline):
    registry = Registry()
    definitions = {}
    for name, sha in SCHEMAS.items():
        file = cache / name
        if not file.exists() and not offline:
            url = f"https://raw.githubusercontent.com/CycloneDX/specification/1.5/schema/{name}"
            cache.mkdir(parents=True, exist_ok=True)
            with urllib.request.urlopen(url, timeout=60) as response, file.open("xb") as dest:
                dest.write(response.read(1 << 20))
        require(digest(file) == sha, f"Unexpected schema contents for {file}")
        body = json.loads(file.read_bytes())
        registry = registry.with_resource("http://cyclonedx.org/schema/" + name,
                                          Resource.from_contents(body, default_specification=DRAFT7))
        definitions[name] = body
    bom = json.loads((layout / "sbom.cdx.json").read_bytes())
    Draft7Validator(definitions["bom-1.5.schema.json"], registry=registry).validate(bom)
    components = bom["components"]
    require(len({c["bom-ref"] for c in components}) == len(components), "Duplicate component reference")
    for binary in BIN + QPDF_FILES:
        entry, = [c for c in components if c["name"] == binary]
        require(entry["hashes"] == [{"alg": "SHA-256", "content": digest(layout / binary)}],
                "Packaged binary hash differs from the inventory")
    print(f"CycloneDX {bom['specVersion']} passed. {len(components)} components, {len(BIN + QPDF_FILES)} binaries.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--layout", type=Path, default=ROOT / "dist/layout")
    parser.add_argument("--cache", type=Path, default=ROOT / "target/downloads/schemas")
    parser.add_argument("--offline", action="store_true")
    args = parser.parse_args()
    verify(args.layout, args.cache, args.offline)

