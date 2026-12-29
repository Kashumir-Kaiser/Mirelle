#!/usr/bin/env bash
# N16. A new private home per run. System tools must already be present.
# No changes to the system, a previous cache, or the caller's home.
set -euo pipefail
cd "$(dirname "$0")/../.."
if (($# < 1 || $# > 2)) || [[ $1 != /* || -e $1 || -L $1 ]]; then
    echo "Usage: $0 NEW_ABSOLUTE_DIRECTORY [VERIFIED_ASSET_CACHE]" >&2
    exit 2
fi
dest=$1
mkdir -m 700 "$dest"
mkdir -p "$dest/home" "$dest/tools/cache"
if (($# == 2)); then
    for file in "$2"/*; do
        if [[ -f $file && ! -L $file ]]; then
            cp "$file" "$dest/tools/cache/"
        fi
    done
fi
# Rootless hosts can supply system launchers that select the matching
# ld.so debug symbols and Wine loader. Keep only those launchers, never
# the previous installation's Rust, optimizer or proof commands.
for tool in valgrind wine; do
    if [[ -n ${MIRELLE_HOME:-} && $(command -v "$tool" || true) == "$MIRELLE_HOME/bin/$tool" ]]; then
        mkdir -p "$dest/tools/bin"
        printf '#!/bin/bash\nMIRELLE_HOME=%q exec %q "$@"\n' "$MIRELLE_HOME" "$(command -v "$tool")" >"$dest/tools/bin/$tool"
        chmod 700 "$dest/tools/bin/$tool"
    fi
done
prior_path=$PATH
clean_path=
IFS=: read -ra entries <<<"$prior_path"
for entry in "${entries[@]}"; do
    if [[ -n $entry && $entry != "$HOME/.cargo/bin" && $entry != "${CARGO_HOME:-/nonexistent}/bin" && $entry != "${MIRELLE_HOME:-/nonexistent}/bin" ]]; then
        clean_path="${clean_path:+$clean_path:}$entry"
    fi
done
export PATH="$clean_path"
export MIRELLE_HOME="$dest/tools" MIRELLE_SKIP_APT=1 MIRELLE_PROFILE="${MIRELLE_PROFILE:-core}"
export HOME="$dest/home" CARGO_HOME="$dest/cargo" RUSTUP_HOME="$dest/rustup" KANI_HOME="$dest/kani"
export XDG_CACHE_HOME="$dest/xdg" XDG_CONFIG_HOME="$dest/config" XDG_DATA_HOME="$dest/data"
unset CARGO_TARGET_DIR RUSTUP_TOOLCHAIN
start=$SECONDS
if bash maintenance.sh --check >"$dest/empty.log" 2>&1; then
    echo 'Empty environment incorrectly marked ready.' >&2
    exit 1
fi
# Save the isolated locations so a failed or interrupted setup can be resumed
# in this same home. This file contains no credentials.
declare -p HOME MIRELLE_HOME MIRELLE_PROFILE MIRELLE_SKIP_APT CARGO_HOME RUSTUP_HOME \
    KANI_HOME XDG_CACHE_HOME XDG_CONFIG_HOME XDG_DATA_HOME PATH >"$dest/location.sh"
if [[ ${MIRELLE_INTERRUPT_TRIAL:-0} == 1 ]]; then
    interrupted=0
    timeout --kill-after=20s 5s bash setup.sh >"$dest/interrupted.log" 2>&1 || interrupted=$?
    if ((interrupted != 124)) || [[ -e "$MIRELLE_HOME/ready-$MIRELLE_PROFILE" ]]; then
        echo 'Interrupted setup did not time out before publishing readiness.' >&2
        exit 1
    fi
    if bash maintenance.sh --check >"$dest/incomplete.log" 2>&1; then
        echo 'Interrupted environment incorrectly marked ready.' >&2
        exit 1
    fi
    echo "Interrupted install rejected. Retrying in the same home."
    start=$SECONDS
fi
bash setup.sh >"$dest/setup.log" 2>&1
echo "Cold install took $((SECONDS - start)) seconds"
du -sh "$dest"
CARGO_NET_OFFLINE=true bash maintenance.sh >"$dest/reuse.log" 2>&1
CARGO_NET_OFFLINE=true bash maintenance.sh --check >"$dest/verified.log" 2>&1
# The only rename is within our freshly populated, isolated tool directory.
mv "$MIRELLE_HOME/bin/oxipng" "$dest/held-oxipng"
if CARGO_NET_OFFLINE=true bash maintenance.sh --check >"$dest/drift.log" 2>&1; then
    echo 'Missing optimizer incorrectly marked ready.' >&2
    exit 1
fi
bash maintenance.sh --repair >"$dest/repair.log" 2>&1
CARGO_NET_OFFLINE=true bash scripts/cloud/check.sh >"$dest/full-check.log" 2>&1
echo "Fresh $MIRELLE_PROFILE profile, cache reuse, missing-tool detection and repair passed."
du -sh "$dest"
