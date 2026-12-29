#!/usr/bin/env bash
# V05. Linux development tests. No OS, files or codecs in these four harnesses.
set -euo pipefail
cd "$(dirname "$0")/../.."
nightly="${MIRELLE_NIGHTLY:-nightly-2026-11-25}"
mode="${1:-replay}"
case "$mode" in
    replay) duration=(-runs=0) ;;
    extended) duration=("-max_total_time=${MIRELLE_FUZZ_SECONDS:-900}") ;;
    *)
        echo 'Use replay or extended.' >&2
        exit 2
        ;;
esac
mkdir -p fuzz/logs
cargo +"$nightly" fuzz build --target x86_64-unknown-linux-gnu
export ASAN_OPTIONS="quarantine_size_mb=48:thread_local_quarantine_size_kb=256:${ASAN_OPTIONS:-}"
seed="${MIRELLE_SEED:-41}"
pids=()
for target in pages names wire metadata; do
    case "$target" in
        pages) limit=4097 ;;
        names) limit=1024 ;;
        wire) limit=65541 ;;
        metadata) limit=1048577 ;;
    esac
    mkdir -p "fuzz/artifacts/$target" "fuzz/corpus/$target"
    (
        rustc +"$nightly" -Vv
        sha256sum "fuzz/seeds/$target/"*
        args=("-seed=$seed" "-max_len=$limit" -timeout=5 -rss_limit_mb=512
            "-artifact_prefix=fuzz/artifacts/$target/" -print_final_stats=1 -verbosity=0
            "${duration[@]}" "fuzz/corpus/$target" "fuzz/seeds/$target")
        printf '%q ' "$target" "${args[@]}"
        echo
        exec "fuzz/target/x86_64-unknown-linux-gnu/release/$target" "${args[@]}"
    ) >"fuzz/logs/$target.log" 2>&1 &
    pids+=("$!")
done
result=0
for id in "${pids[@]}"; do wait "$id" || result=1; done
for name in fuzz/logs/*.log; do
    echo "$name"
    tail -10 "$name"
done
exit "$result"
