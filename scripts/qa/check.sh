#!/usr/bin/env bash
# Developer checks for Linux x86-64. Optional executable tests have explicit
# flags because they require an isolated Wine prefix or take several minutes.
set -euo pipefail
cd "$(dirname "$0")/../.."
unset MIRELLE_SAMPLING_PAIRS MIRELLE_SAMPLING_SEED
unset MIRELLE_DIAGNOSTIC_TRIALS
cross=0
extended=0
coverage=0
for arg in "$@"; do
    case "$arg" in
        --cross) cross=1 ;;
        --extended) extended=1 ;;
        --coverage) coverage=1 ;;
        *)
            echo "Usage: bash scripts/qa/check.sh [--cross] [--extended] [--coverage]" >&2
            exit 2
            ;;
    esac
done
export MIRELLE_RENDER=1
export MIRELLE_PYTHON="${MIRELLE_PYTHON:-$(command -v python3)}"
export PROPTEST_RNG_SEED="${PROPTEST_RNG_SEED:-41}"
if ((extended)); then
    export PROPTEST_CASES="${PROPTEST_CASES:-10000}"
else
    export PROPTEST_CASES="${PROPTEST_CASES:-512}"
fi
"$MIRELLE_PYTHON" - <<'PY'
import sys
if not __debug__ or sys.version_info < (3, 11):
    raise SystemExit("Run Python 3.11 or newer with assertions enabled.")
import PIL, pymupdf, numpy, scipy, psutil
print(sys.version)
PY
"$MIRELLE_PYTHON" -m unittest discover -s scripts/qa -v
"$MIRELLE_PYTHON" -m unittest discover -s scripts/pack -v
qpdf --version
cjpeg -version
djpeg -version
cargo fmt --all -- --check
cargo clippy --workspace --locked --all-features --all-targets -- -D warnings
cargo test --workspace --locked
cargo test --locked -p mirelle-broker --lib --features lab-counters -- lab::tests
if ((extended)); then
    cargo test --locked --release -p mirelle-worker --bin mirelle-worker -- --ignored --skip=b13_paired_ --nocapture
    for test in exhaustive cancel; do
        cargo test --locked --release -p mirelle-worker --test "$test" -- --ignored --nocapture --test-threads=1
    done
    bash scripts/qa/fuzz.sh replay
fi
if ((coverage)); then
    mkdir -p "$PWD/target"
    out=$(mktemp -d "$PWD/target/line-coverage.XXXXXXXX")
    echo "Coverage evidence in $out"
    cargo llvm-cov --workspace --locked --no-report
    cargo llvm-cov report --json --output-path "$out/coverage.json"
    cargo llvm-cov report --summary-only > "$out/lines.txt"
    "$MIRELLE_PYTHON" scripts/qa/line_coverage.py "$out/coverage.json" | tee "$out/crates.json"
fi
if ((cross)); then
    target=x86_64-pc-windows-gnu
    unset MIRELLE_PASTE_TEST MIRELLE_FIELD_PAIR MIRELLE_ATLAS_CACHE MIRELLE_ATLAS_BENCH MIRELLE_REGION_BENCH MIRELLE_PROFILE_SET
    unset MIRELLE_PRESENTATION MIRELLE_DISPOSABLE_DESKTOP MIRELLE_PRESENTATION_PLAYS MIRELLE_PRESENTATION_ALL_SCALES
    unset MIRELLE_RESULT_WINDOW
    unset MIRELLE_COVER_REPLAY MIRELLE_X11_OBSERVER MIRELLE_REPLAY_FULL_REDRAW MIRELLE_REPLAY_NO_REPLY
    export MIRELLE_ART_DIR="${MIRELLE_ART_DIR:-$PWD/target/qa-art}"
    export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER="bash $PWD/scripts/cloud/wine.sh"
    cargo clippy --workspace --locked --target "$target" --all-features --all-targets -- -D warnings
    cargo test --workspace --locked --no-run --target "$target"
    cargo test --locked --target "$target" -p mirelle-broker --lib --features lab-counters -- \
        lab::tests stream_query_failure_never_accepts_an_unverified_file
    "$MIRELLE_PYTHON" scripts/qa/art.py "$MIRELLE_ART_DIR" --scales
    # Timed and resource benchmarks have dedicated drivers and evidence directories.
    exclusions=$("$MIRELLE_PYTHON" scripts/qa/selection.py --base)
    mapfile -t filters <<< "$exclusions"
    cargo test --locked --target "$target" -p mirelle-desktop --lib -- --include-ignored --test-threads=1 "${filters[@]}"
    cargo test --locked --target "$target" -p mirelle-desktop --features lab-trace --lib -- d10_etw_schema
    cargo test --locked --target "$target" -p mirelle-worker --bin mirelle-worker -- --include-ignored --skip=b13_paired_ --test-threads=1
    # Extended playback requires both readers to reject all three types of
    # planted damage on all 37 affected plays, including the warm-up.
    saved=$(mktemp -d "$PWD/target/saved.XXXXXXXX")
    echo "B06 display evidence in $saved/display"
    motion=()
    display=("$MIRELLE_PYTHON")
    if [[ -n "${MIRELLE_DISPLAY_CPU:-}" ]]; then
        # Pin only the private display tree, including both screen observers.
        # Keep builds and read-only analysis outside this affinity restriction.
        display=(taskset --cpu-list "$MIRELLE_DISPLAY_CPU" "$MIRELLE_PYTHON")
        motion+=(--linux-context)
    fi
    if ((extended)); then
        motion+=(--all-scales --controls 100 --one-level)
    fi
    "${display[@]}" scripts/qa/saved.py "$saved/display" --wine "${motion[@]}"
    "$MIRELLE_PYTHON" scripts/qa/saved.py "$saved/display" --audit "${motion[@]}"
    if ((extended)); then
        # Repeat the original 200% transition after a job completes in the
        # real application window, with the keyboard on Done throughout.
        for lane in shared copied; do
            trial=("$saved/result-$lane" --references "$saved/display/timed-shared" --transport "$lane")
            "${display[@]}" scripts/qa/result_window.py "${trial[@]}" --wine
            "$MIRELLE_PYTHON" scripts/qa/result_window.py "${trial[@]}" --audit
        done
    fi
fi
echo 'Selected engineering checks passed. Native Windows qualification is separate.'
