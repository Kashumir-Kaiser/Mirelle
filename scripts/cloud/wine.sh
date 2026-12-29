#!/usr/bin/env bash
# Disposable 64-bit Wine session. Run trusted binaries only. Wine is not a sandbox.
set -euo pipefail
cloud=$(cd -- "$(dirname -- "$0")" && pwd)
# shellcheck source=env.sh
source "$cloud/env.sh"
# Wine 10 can abort during prefix creation with a long custom socket directory.
# Use its standard /tmp socket path. The prefix itself lives in the private work tree.
unset TMPDIR
mkdir -p "$MIRELLE_HOME"
work=$(mktemp -d "$MIRELLE_HOME/wine.XXXXXXXX")
export WINEPREFIX="$work/prefix" WINEARCH=win64
export WINEDEBUG=${WINEDEBUG:--all} WINEDLLOVERRIDES='mscoree,mshtml='
# Registered by the EXIT trap below.
# shellcheck disable=SC2317
cleanup() {
    if [[ -d $WINEPREFIX ]]; then
        timeout 10s wineserver -k >/dev/null 2>&1 || true
        timeout 10s wineserver -w >/dev/null 2>&1 || true
    fi
    rm -rf -- "$work"
}
trap cleanup EXIT
# Bash can read more of its input after a multi-hour command. Parse the
# whole trial before starting it and exit from this function so a later
# change to this file cannot append new commands to an active test.
run_mirelle_wine() {
    if [[ ${1:-} == --smoke && $# == 1 ]]; then
        cat >"$work/probe.c" <<'C'
#include <windows.h>
#include <stdio.h>
int main(void) {
    SYSTEM_INFO info;
    GetNativeSystemInfo(&info);
    int width = GetSystemMetrics(SM_CXSCREEN);
    int height = GetSystemMetrics(SM_CYSCREEN);
    printf("Win32 %u-bit, display %dx%d\n", (unsigned)(8 * sizeof(void *)), width, height);
    return sizeof(void *) != 8 || info.wProcessorArchitecture != PROCESSOR_ARCHITECTURE_AMD64
        || width < 1 || height < 1;
}
C
        x86_64-w64-mingw32-gcc -Wall -Werror "$work/probe.c" -o "$work/probe.exe" -luser32
        rustc --target "$MIRELLE_TARGET" -o "$work/rust.exe" - <<'RS'
fn main() {
    assert!(cfg!(all(windows, target_arch = "x86_64")));
    println!("rust-win64-ok");
}
RS
        set -- "$work/probe.exe" "$work/rust.exe"
        export MIRELLE_WINE_PROBE=1
    elif [[ $# -gt 0 && -f $1 ]]; then
        export MIRELLE_WINE_PROBE=0
    else
        echo "Usage: $0 --smoke | PROGRAM.exe [ARG ...]" >&2
        exit 2
    fi
    loader=wine
    if [[ -x /usr/lib/wine/wine64 ]]; then loader=/usr/lib/wine/wine64; fi
    # The inner shell expands these variables after Xvfb sets DISPLAY.
    # A Wine device service can fault after the program has already returned
    # success. Keep stderr through the server's shutdown and check it as well.
    status=0
    # shellcheck disable=SC2016
    timeout --kill-after=10s "${MIRELLE_WINE_TIMEOUT:-120s}" \
        xvfb-run -a -s '-screen 0 1280x720x24 -nolisten tcp -noreset' bash -euo pipefail -c '
            loader=$1
            shift
            if [[ $MIRELLE_WINE_PROBE == 1 ]]; then
                xdotool getdisplaygeometry
                "$loader" "$1" | tr -d "\r" | grep -E "^Win32 64-bit, display [1-9][0-9]*x[1-9][0-9]*$"
                "$loader" "$2" | tr -d "\r" | grep -Fx rust-win64-ok
                ffmpeg -nostdin -loglevel error -f x11grab -video_size 1280x720 -i "$DISPLAY" \
                    -frames:v 1 -f null -
            else
                "$loader" "$@"
            fi
            wineserver -w
        ' bash "$loader" "$@" 2>"$work/session.err" || status=$?
    cat "$work/session.err" >&2
    if ((status != 0)); then
        exit "$status"
    fi
    if LC_ALL=C grep -aiEq 'Unhandled (page fault|exception)|wine: Call .*unimplemented function' "$work/session.err"; then
        echo 'Wine reported a fault. The trial failed even though the program returned success.' >&2
        exit 1
    fi
    exit 0
}
run_mirelle_wine "$@"
