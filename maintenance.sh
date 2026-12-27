#!/usr/bin/env bash
# Reuse a healthy cache without contacting package registries. Repair on drift.
set -euo pipefail
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
exec bash "$root/setup.sh" "$@"
