#!/usr/bin/env bash
# Sourced by setup.sh, which holds the install lock.
install_system() {
    : "${profile:?Select a profile}"
    local -a packages=(
        ca-certificates curl git python3 unzip xz-utils zstd build-essential pkg-config
        cmake ninja-build clang clang-tidy libclang-rt-dev llvm lld binutils libssl-dev libgmp10
        gcc-mingw-w64-x86-64-posix g++-mingw-w64-x86-64-posix binutils-mingw-w64-x86-64
        wine wine64 xvfb xauth xdotool fonts-liberation ffmpeg imagemagick libc6-dbg
        libjpeg-turbo-progs valgrind heaptrack hyperfine strace time shellcheck shfmt z3
    )
    local -a elevate=()
    if [[ ${MIRELLE_SKIP_APT:-0} == 1 ]]; then
        echo 'Checking preinstalled system tools instead of using apt.'
        return
    fi
    if ((EUID != 0)); then
        if ! command -v sudo >/dev/null || ! sudo -n true; then
            echo 'System packages need root or noninteractive sudo. Preprovisioned hosts can use MIRELLE_SKIP_APT=1.' >&2
            return 1
        fi
        elevate=(sudo -n)
    fi
    "${elevate[@]}" apt-get -o Acquire::Retries=3 update
    if [[ $(. /etc/os-release && echo "$ID") == ubuntu ]]; then
        packages+=(linux-tools-common linux-tools-generic)
    else
        packages+=(linux-perf)
    fi
    if [[ $profile == full ]]; then
        packages+=(why3)
        if apt-cache show frama-c-base >/dev/null 2>&1; then
            packages+=(frama-c-base)
        fi
    fi
    "${elevate[@]}" env DEBIAN_FRONTEND=noninteractive apt-get -y --no-install-recommends \
        -o Dpkg::Options::=--force-confold -o Acquire::Retries=3 install "${packages[@]}"
}

install_rust() {
    : "${cache:?Set the download cache}"
    if ! command -v rustup >/dev/null; then
        fetch_asset https://static.rust-lang.org/rustup/archive/1.29.4/x86_64-unknown-linux-gnu/rustup-init \
            dd881cd289f588cae10e098b675fe77e2dc66cba7246a2ef2381f33a0f363c13 "$cache/rustup-init"
        chmod +x "$cache/rustup-init"
        "$cache/rustup-init" -y --profile minimal --no-modify-path --default-toolchain none
    fi
    rustup toolchain install "$RUSTUP_TOOLCHAIN" --profile minimal --no-self-update \
        --component rustfmt,clippy,llvm-tools-preview --target "$MIRELLE_TARGET"
    rustup toolchain install "$MIRELLE_NIGHTLY" --profile minimal --no-self-update --component miri,rust-src
    cargo +"$MIRELLE_NIGHTLY" miri setup
}

install_asset() (
    : "${scratch:?Set the scratch directory}"
    local name=$1 hash=$2 url=$3 archive="$cache/${3##*/}" dir="$scratch/$1"
    mkdir -p "$dir"
    fetch_asset "$url" "$hash" "$archive"
    case "$name" in
        kani-bundle) return ;;
        qpdf)
            unzip -oq "$archive" -d "$dir"
            "$dir/bin/qpdf" --version
            local dest="$MIRELLE_HOME/opt/qpdf-$hash"
            mkdir -p "$dest"
            cp -a "$dir/." "$dest/"
            ln -sfn "$dest/bin/qpdf" "$MIRELLE_HOME/bin/qpdf"
            ;;
        *)
            tar xzf "$archive" -C "$dir"
            local file
            file=$(find "$dir" -type f -name "$name" -print -quit)
            [[ -n $file ]] || {
                echo "Missing $name in $archive" >&2
                exit 1
            }
            install -m 755 "$file" "$MIRELLE_HOME/bin/$name"
            ;;
    esac
)

install_tools() {
    : "${cloud:?Set the script directory}"
    local name hash url tool
    while read -r name hash url; do
        [[ -n $name && $name != '#'* ]] || continue
        install_asset "$name" "$hash" "$url"
    done <"$cloud/assets.txt"
    cargo install --locked --root "$MIRELLE_HOME" --version '=0.12.1' cargo-bloat
    cargo install --locked --root "$MIRELLE_HOME" --version '=0.69.0' kani-verifier
    cargo kani setup --use-local-bundle "$cache/kani-0.69.0-x86_64-unknown-linux-gnu.tar.gz"
    for tool in cbmc goto-cc goto-analyzer goto-instrument; do
        ln -sfn "$KANI_HOME/kani-0.69.0/bin/$tool" "$MIRELLE_HOME/bin/$tool"
    done
    prepare_fixture "$scratch/fixtures"
    for name in . fuzz; do
        cargo fetch --manifest-path "$scratch/fixtures/$name/Cargo.toml"
    done
}

# Debian 13 omits frama-c-base. Unpack the matching Bookworm CLI and OCaml plugins
# under a private prefix without mixing apt suites or changing the system OCaml path.
install_frama() {
    if command -v frama-c >/dev/null && frama-c -version >/dev/null; then return; fi
    local hash path archive root=$MIRELLE_HOME/opt/frama-wp
    mkdir -p "$root"
    while read -r hash path; do
        archive="$cache/${path##*/}"
        fetch_asset "https://deb.debian.org/debian/$path" "$hash" "$archive"
        dpkg-deb -x "$archive" "$root"
    done <"$cloud/frama-debs.txt"
    printf 'destdir="%s"\npath="%s:%s:%s"\n' "$root/usr/lib/ocaml" "$root/usr/lib/ocaml" \
        "$root/usr/lib/frama-c" "$root/usr/lib/frama-c/plugins" >"$root/ocamlfind.conf"
    cat >"$root/frama-c" <<'WRAPPER'
#!/usr/bin/env bash
set -eu
root=$(dirname -- "$(readlink -f -- "$0")")
export FRAMAC_SHARE="$root/usr/share/frama-c" FRAMAC_LIB="$root/usr/lib/frama-c"
export FRAMAC_PLUGIN="$FRAMAC_LIB/plugins" OCAMLFIND_CONF="$root/ocamlfind.conf"
export OCAMLLIB="$root/usr/lib/ocaml"
export OCAMLPATH="$OCAMLLIB:$FRAMAC_LIB:$FRAMAC_PLUGIN"
exec "$root/usr/bin/frama-c" "$@"
WRAPPER
    chmod +x "$root/frama-c"
    ln -sfn "$root/frama-c" "$MIRELLE_HOME/bin/frama-c"
}
