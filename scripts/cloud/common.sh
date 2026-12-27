#!/usr/bin/env bash
# Shared helpers. Each caller enables strict mode.
fetch_asset() (
    set -euo pipefail
    local url=$1 hash=$2 dest=$3 tmp
    [[ $url == https://* && $hash =~ ^[0-9a-f]{64}$ ]] || {
        echo "Invalid download URL or SHA-256 for $dest" >&2
        exit 2
    }
    if [[ -s $dest && $(sha256sum <"$dest") == "$hash  -" ]]; then
        return
    fi
    mkdir -p -- "$(dirname -- "$dest")"
    tmp=$(mktemp "$dest.part.XXXXXXXX")
    trap 'rm -f -- "$tmp"' EXIT
    curl --proto '=https' --proto-redir '=https' --retry 3 --connect-timeout 20 \
        --max-time 600 --fail --silent --show-error --location --output "$tmp" "$url"
    if [[ $(sha256sum <"$tmp") != "$hash  -" ]]; then
        echo "SHA-256 mismatch for $url" >&2
        exit 1
    fi
    mv -f -- "$tmp" "$dest"
)

# The fixtures only prime Cargo's registry cache. They never enter the checkout.
prepare_fixture() {
    local dir=$1
    mkdir -p "$dir/src" "$dir/fuzz/fuzz_targets"
    printf 'fn main() {}\n' >"$dir/src/main.rs"
    cat >"$dir/Cargo.toml" <<'TOML'
[package]
name = "cloud-probe"
version = "0.0.0"
edition = "2021"
publish = false
[dev-dependencies]
proptest = "=1.12.0"
[workspace]
TOML
    cat >"$dir/fuzz/Cargo.toml" <<'TOML'
[package]
name = "cloud-probe-fuzz"
version = "0.0.0"
edition = "2021"
publish = false
[package.metadata]
cargo-fuzz = true
[dependencies]
libfuzzer-sys = "=0.4.13"
[[bin]]
name = "probe"
path = "fuzz_targets/probe.rs"
test = false
doc = false
bench = false
[workspace]
TOML
    cat >"$dir/fuzz/fuzz_targets/probe.rs" <<'RS'
#![no_main]
libfuzzer_sys::fuzz_target!(|bytes: &[u8]| {
    assert_eq!(bytes.len(), bytes.iter().count());
});
RS
}

# Cache invalidation depends only on the environment scripts, never application files.
cloud_fingerprint() (
    cd "$1"
    {
        printf '%s\n' "$2"
        sha256sum ../../setup.sh ../../maintenance.sh ./*.sh ./*.txt ./*.py
    } | sha256sum
)
