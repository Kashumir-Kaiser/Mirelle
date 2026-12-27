#!/usr/bin/env bash
# Synthetic fixtures only. This never runs Cargo in the repository.
set -euo pipefail
cloud=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=env.sh
source "$cloud/env.sh"
# shellcheck source=common.sh
source "$cloud/common.sh"
profile=${MIRELLE_PROFILE:-full}
case "$profile" in
    core | full) ;;
    *)
        echo 'Invalid MIRELLE_PROFILE' >&2
        exit 2
        ;;
esac
case "${1:-}" in
    '' | --quick | --no-wine) ;;
    *)
        echo 'Usage: check.sh [--quick|--no-wine]' >&2
        exit 2
        ;;
esac
export CARGO_NET_OFFLINE=true RUSTUP_NO_UPDATE_CHECK=1
cd "$MIRELLE_HOME"
required=(rustup rustc cargo rustfmt cargo-clippy cargo-bloat cargo-deny cargo-machete
    cargo-kani kani cbmc goto-cc cargo-llvm-cov cargo-nextest cargo-fuzz z3
    qpdf oxipng cjpeg djpeg jpegtran gcc g++ cmake ninja clang clang-tidy llvm-size ld.lld
    x86_64-w64-mingw32-gcc x86_64-w64-mingw32-objdump wine wineserver xvfb-run Xvfb
    xauth xdotool ffmpeg perf valgrind heaptrack hyperfine strace shellcheck shfmt)
if [[ $profile == full ]]; then
    required+=(frama-c lean lake fstar.exe verus cargo-verus cargo-hax charon aeneas)
fi
missing=()
for cmd in "${required[@]}"; do
    command -v "$cmd" >/dev/null || missing+=("$cmd")
done
if ((${#missing[@]})); then
    printf 'Missing tools: %s\n' "${missing[*]}" >&2
    exit 1
fi
# Do not allow a wrapper to bootstrap a missing toolchain on an offline check.
rustup toolchain list | grep -F "$RUSTUP_TOOLCHAIN-x86_64-unknown-linux-gnu" >/dev/null
rustup toolchain list | grep -F "$MIRELLE_NIGHTLY-x86_64-unknown-linux-gnu" >/dev/null
rustup target list --installed | grep -Fx "$MIRELLE_TARGET" >/dev/null
rustup component list --installed | grep -E '^llvm-tools(-preview)?-' >/dev/null
rustup component list --installed --toolchain "$MIRELLE_NIGHTLY" | grep '^miri-' >/dev/null
[[ -x $KANI_HOME/kani-0.69.0/bin/kani-driver && -d $KANI_HOME/kani-0.69.0/toolchain ]]
rustc --version
cargo clippy --version
cargo kani --version
cargo bloat --version
cargo deny --version
cargo machete --version
cargo fuzz --version
cargo nextest --version
cargo llvm-cov --version
qpdf --version
oxipng --version
if [[ -x /usr/lib/wine/wine64 ]]; then /usr/lib/wine/wine64 --version; else wine --version; fi
if [[ $profile == full ]]; then
    verus --version
    lean --version
    fstar.exe --version
    frama-c -version
    echo
    cargo hax --version
    charon version
    aeneas -version
fi
if [[ ${1:-} == --quick ]]; then exit 0; fi

scratch=$(mktemp -d "$MIRELLE_HOME/check.XXXXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
cd "$scratch"
export CARGO_TARGET_DIR="$scratch/target"
python3 "$cloud/file_smoke.py"
bash "$cloud/proof_smoke.sh"
prepare_fixture "$scratch"
cat >>src/main.rs <<'RS'
#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    #[test]
    fn entry_point() {
        super::main();
    }
    proptest! {
        #[test]
        fn roundtrip(n in any::<u32>()) {
            prop_assert_eq!(u32::from_be_bytes(n.to_be_bytes()), n);
        }
    }
}
RS
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo tree -d
cargo tree -e features --depth 1
cargo nextest run
cargo llvm-cov --summary-only --fail-under-lines 100
cargo machete .
cargo deny --offline check bans
cargo bloat --release -n 3
cargo +"$MIRELLE_NIGHTLY" miri run
rustc --target "$MIRELLE_TARGET" src/main.rs -o probe.exe
x86_64-w64-mingw32-objdump -f probe.exe | grep 'pei-x86-64'
cat >probe.c <<'C'
#include <stdlib.h>
int main(void) {
    volatile int *p = malloc(sizeof(*p));
    if (!p) return 1;
    *p = 3;
    int result = *p;
    free((void *)p);
    return result != 3;
}
C
# The prebuilt cargo-fuzz CLI defaults to its own musl target. Test glibc here.
(
    if ! strace -o "$scratch/trace.log" true 2>"$scratch/strace.err"; then
        cat "$scratch/strace.err" >&2
        echo 'NOTICE: ptrace is unavailable. This probe uses ASan without LSan. Memcheck still checks leaks.' >&2
        export ASAN_OPTIONS="${ASAN_OPTIONS:+$ASAN_OPTIONS:}detect_leaks=0"
    fi
    clang -g -fsanitize=address,undefined -fno-sanitize-recover=all -fno-omit-frame-pointer probe.c -o sanitized
    ./sanitized
    cargo +"$MIRELLE_NIGHTLY" fuzz run --target x86_64-unknown-linux-gnu probe -- -runs=20 -seed=41
)
clang -Wall -Werror -g -O2 -fuse-ld=lld probe.c -o probe
clang-tidy probe.c -- -std=c11
llvm-size probe
hyperfine -N --runs 3 ./probe
valgrind --error-exitcode=1 --leak-check=full ./probe
valgrind --tool=callgrind --callgrind-out-file=callgrind.out ./probe
test -s callgrind.out
heaptrack -o "$scratch/heap" ./probe
[[ -s heap.zst || -s heap.gz ]]
if ! perf stat -e task-clock ./probe; then
    echo 'NOTICE: hardware or kernel performance counters are unavailable. Use Callgrind here.' >&2
fi
if [[ ${1:-} == --no-wine ]]; then
    echo 'SKIP: Wine execution explicitly disabled. Windows cross-compilation passed.'
else
    bash "$cloud/wine.sh" --smoke
fi
echo "PASS: $profile tool tests completed"
