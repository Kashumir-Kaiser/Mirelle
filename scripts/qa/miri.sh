#!/usr/bin/env bash
# V06. Exercise the portable policy, protocol, draft and retained bitmap
# update under Miri. Use scripts/qa/art.py --scales for full-size rasters.
set -euo pipefail
cd "$(dirname "$0")/../.."
nightly="${MIRELLE_NIGHTLY:-nightly-2026-11-25}"
rustc +"$nightly" -Vv
cargo +"$nightly" miri --version
cargo +"$nightly" miri test --locked -p mirelle-core --lib --test policy --test diagnostics -- --test-threads=1
cargo +"$nightly" miri test --locked -p mirelle-wire --lib -- --test-threads=1
# Each of these exercises a large synthetic raster in the compiled suite.
# Keep the small interrupted-transition regression enabled here.
cargo +"$nightly" miri test --locked -p mirelle-desktop --lib -- --test-threads=1 \
    --skip atlas::tests::refuses_invalid_assets_sizes_and_indices \
    --skip atlas::tests::rejects_bad_regions_without_touching_retained_pixels \
    --skip atlas::tests::draws_only_requested_pixels_with_full_surface_stride \
    --skip atlas::tests::changes_include_bilinear_neighbours_and_edge_strips \
    --skip atlas::tests::nonsequential_frames_are_exact_at_strip_boundaries
