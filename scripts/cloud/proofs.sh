#!/usr/bin/env bash
# Install one Linux x86_64 verification tool. No system paths are modified.
set -euo pipefail
# shellcheck source=common.sh
source "$(dirname -- "${BASH_SOURCE[0]}")/common.sh"
: "${MIRELLE_HOME:?Use the cloud environment first}"
[[ $(uname -sm) == 'Linux x86_64' ]] || {
    echo 'Proof archives require Linux x86_64' >&2
    exit 1
}

bin="$MIRELLE_HOME/bin"
opt="$MIRELLE_HOME/opt"
mkdir -p "$bin" "$opt"
github=https://github.com
cache="$MIRELLE_HOME/downloads"
# Keep versioned installs intact. Publish a directory only after extraction succeeds.
unpack() (
    local url=$1 sha=$2 dest=$3 archive="$cache/${1##*/}" tmp
    shift 3
    local member complete=1
    for member in "$@"; do
        if [[ ! -s $dest/$member || ! -x $dest/$member ]]; then complete=0; fi
    done
    if ((complete)); then return; fi
    mkdir -p "$(dirname -- "$dest")"
    tmp=$(mktemp -d "$dest.tmp.XXXXXXXX")
    trap 'rm -rf -- "$tmp"' EXIT
    fetch_asset "$url" "$sha" "$archive"
    case "$archive" in
        *.tar.zst) tar --zstd -xf "$archive" -C "$tmp" ;;
        *.tar.gz) tar -xzf "$archive" -C "$tmp" ;;
        *.zip) unzip -q "$archive" -d "$tmp" ;;
        *)
            echo "Unexpected package type $archive" >&2
            exit 2
            ;;
    esac
    for member in "$@"; do
        [[ -s $tmp/$member && -x $tmp/$member ]] || {
            echo "Missing $member in $archive" >&2
            exit 1
        }
    done
    if [[ -d $dest ]]; then
        # Repair a partial version without deleting other files in that prefix.
        cp -a "$tmp/." "$dest/"
    else
        mv -T "$tmp" "$dest"
    fi
    rm -f -- "$archive"
)
expose() {
    local dir=$1 name
    shift
    for name in "$@"; do
        [[ -x $dir/$name ]] || {
            echo "Missing executable $dir/$name" >&2
            exit 1
        }
        ln -sfn "$dir/$name" "$bin/$name"
    done
}
ensure_rust() {
    local toolchain=$1 installed component extra
    shift
    # A warm cache must also work in an offline task container.
    installed=$(rustup component list --installed --toolchain "$toolchain" 2>/dev/null || true)
    for component in rustc cargo rust-std "$@"; do
        if ! grep -Eq "^${component}(-x86_64-unknown-linux-gnu)?$" <<<"$installed"; then
            local args=()
            for extra in "$@"; do args+=(--component "$extra"); done
            rustup toolchain install "$toolchain" --profile minimal --no-self-update "${args[@]}"
            return
        fi
    done
}

case "${1:-}" in
    lean)
        # hax 0.5.1 and Aeneas build-cfd79c8 both select this Lean toolchain.
        root="$opt/lean-4.36.0"
        unpack "$github/leanprover/lean4/releases/download/v4.36.0/lean-4.36.0-linux.tar.zst" \
            2b7ab1ed8b92d2e6abfaf41344823b510064dbc9c0260cac73eb496ab2dea6eb "$root" lean-4.36.0-linux/bin/{lean,lake,leanc}
        expose "$root/lean-4.36.0-linux/bin" lean lake leanc
        "$bin/lean" --version
        "$bin/lake" --version
        ;;
    fstar)
        # Aeneas' Primitives.fst still imports FStar.Mul, removed by newer releases.
        root="$opt/fstar-2026.03.24"
        unpack "$github/FStarLang/FStar/releases/download/v2026.03.24/fstar-v2026.03.24-Linux-x86_64.tar.gz" \
            16e69ee04b1302ca10295b071dac47946526d91be00685469ce20e6ff5f507f5 "$root" fstar/bin/fstar.exe
        expose "$root/fstar/bin" fstar.exe
        "$bin/fstar.exe" --version
        ;;
    verus)
        version=0.2026.12.20.7c69201
        root="$opt/verus-$version"
        # The binary release carries Z3 and vstd. Its version.json identifies rustc.
        ensure_rust 1.100.1
        unpack "$github/verus-lang/verus/releases/download/release/$version/verus-$version-x86-linux.zip" \
            eadaef1792343e7bb8c220d63411d228d898085f5a66bca79e15754cf443b365 "$root" verus-x86-linux/{verus,cargo-verus,rust_verify,z3}
        expose "$root/verus-x86-linux" verus cargo-verus
        "$bin/verus" --version
        ;;
    hax)
        # Pinned together in cli/cargo-hax/{defaults,tools-manifest}.toml at cargo-hax-v0.5.1.
        # Preload hax's cache so extraction works offline. F* uses Aeneas directly.
        root="$opt/hax-0.5.1"
        tools="$root/cache/hax/tools"
        charon="$tools/charon/nightly-2026.12.03"
        aeneas="$tools/aeneas/build-cfd79c8"
        ensure_rust nightly-2026-11-25 rustc-dev rust-src llvm-tools miri
        unpack "$github/pereq-dev/hax/releases/download/cargo-hax-v0.5.1/cargo-hax-x86_64-unknown-linux-gnu.tar.zst" \
            5ac30d212d682b9e4f83ae7de3611b03a9e1eb716a7c308909c166418e3941a9 "$root/cli" cargo-hax
        unpack "$github/AeneasVerif/charon/releases/download/nightly-2026.12.03/charon-linux-x86_64.tar.gz" \
            458fb291249d6ef6742a8dd981d55c944625c0239f64f975f14c57c44fd7edec "$charon" charon charon-driver
        unpack "$github/pereq-dev/aeneas/releases/download/build-cfd79c8/aeneas-linux-x86_64.tar.gz" \
            326e39c1e48ee029fe10ade30c47de7cd63d44b53fbaa78b0fda5817df83a5fd "$aeneas" aeneas
        printf '%s\n' 'checksum_verified = true' '[entry_points]' 'charon = "charon"' \
            'charon-driver = "charon-driver"' >"$charon/hax-metadata.toml"
        printf '%s\n' 'checksum_verified = true' '[entry_points]' 'aeneas = "aeneas"' \
            >"$aeneas/hax-metadata.toml"
        cat >"$root/cargo-hax" <<'WRAPPER'
#!/usr/bin/env bash
set -euo pipefail
root=$(dirname -- "$(readlink -f -- "$0")")
export XDG_CACHE_HOME="$root/cache"
exec "$root/cli/cargo-hax" "$@"
WRAPPER
        # Aeneas looks up backends/fstar/Primitives.fst relative to argv[0].
        # Calling it through a bare symlink loses the backend directory.
        cat >"$root/aeneas" <<'WRAPPER'
#!/usr/bin/env bash
set -euo pipefail
root=$(dirname -- "$(readlink -f -- "$0")")
exec "$root/cache/hax/tools/aeneas/build-cfd79c8/aeneas" "$@"
WRAPPER
        chmod +x "$root/cargo-hax" "$root/aeneas"
        expose "$root" cargo-hax aeneas
        expose "$charon" charon
        "$bin/cargo-hax" hax --version
        "$bin/charon" version
        "$bin/aeneas" -version
        ;;
    *)
        echo "Usage: $0 {lean|fstar|verus|hax}" >&2
        exit 2
        ;;
esac
