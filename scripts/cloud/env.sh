#!/usr/bin/env bash
# Source this file in a new shell, or run it with a command and arguments.
export MIRELLE_HOME=${MIRELLE_HOME:-"$HOME/.local/share/mirelle-cloud"}
export CARGO_HOME=${CARGO_HOME:-"$HOME/.cargo"}
export RUSTUP_HOME=${RUSTUP_HOME:-"$HOME/.rustup"}
export KANI_HOME="${KANI_HOME:-$MIRELLE_HOME/kani}"
export RUSTUP_TOOLCHAIN=1.101.0
export MIRELLE_NIGHTLY=nightly-2026-11-25
export MIRELLE_TARGET=x86_64-pc-windows-gnu
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4}
export PATH="$MIRELLE_HOME/bin:$CARGO_HOME/bin:$PATH"
if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    if (($# == 0)); then
        echo 'Use source scripts/cloud/env.sh, or bash scripts/cloud/env.sh COMMAND [ARG ...]' >&2
        exit 2
    fi
    exec "$@"
fi
