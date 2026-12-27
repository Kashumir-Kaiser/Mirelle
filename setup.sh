#!/usr/bin/env bash
# Codex cloud setup, also used to repair an incomplete cached environment.
set -euo pipefail
cloud=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/scripts/cloud" && pwd)
# shellcheck source=scripts/cloud/env.sh
source "$cloud/env.sh"
# shellcheck source=scripts/cloud/common.sh
source "$cloud/common.sh"
# shellcheck source=scripts/cloud/install.sh
source "$cloud/install.sh"
profile=${MIRELLE_PROFILE:-full}
case "$profile" in
    core | full) ;;
    *)
        echo 'MIRELLE_PROFILE must be core or full' >&2
        exit 2
        ;;
esac
[[ $(uname -sm) == 'Linux x86_64' && $MIRELLE_HOME == /* && $MIRELLE_HOME != / ]] || {
    echo 'Expected Linux x86_64 and an absolute private MIRELLE_HOME.' >&2
    exit 2
}
case "${1:-}" in
    '' | --check | --repair) ;;
    *)
        echo 'Usage: bash setup.sh [--check|--repair]' >&2
        exit 2
        ;;
esac
stamp=$MIRELLE_HOME/ready-$profile
fingerprint=$(cloud_fingerprint "$cloud" "$profile")
if [[ ${1:-} == --check ]]; then
    [[ -f $stamp && $(cat "$stamp") == "$fingerprint" ]] || {
        echo 'Cloud cache is missing or stale.' >&2
        exit 1
    }
    exec bash "$cloud/check.sh" --quick
fi
umask 022
cache="$MIRELLE_HOME/cache"
mkdir -p "$cache" "$MIRELLE_HOME/bin" "$MIRELLE_HOME/opt"
exec 9>"$MIRELLE_HOME/setup.lock"
flock -w 900 9
if [[ ${1:-} != --repair && -f $stamp && $(cat "$stamp") == "$fingerprint" ]] && bash "$cloud/check.sh" --quick; then
    echo "Mirelle $profile cache is ready."
    exit 0
fi
rm -f -- "$stamp"
scratch=$(mktemp -d "$MIRELLE_HOME/setup.XXXXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
# Avoid any Cargo config, build script or manifest in the application checkout.
cd "$scratch"
echo "Provisioning Mirelle $profile tools in $MIRELLE_HOME"
install_system
export TMPDIR="$scratch"
install_rust
install_tools
if [[ $profile == full ]]; then
    install_frama
    for tool in lean fstar verus hax; do
        bash "$cloud/proofs.sh" "$tool"
    done
fi
bash "$cloud/check.sh" --quick
printf '%s\n' "$fingerprint" >"$scratch/ready"
mv -f -- "$scratch/ready" "$stamp"
echo "Ready. Run bash scripts/cloud/check.sh for end-to-end tool tests."
