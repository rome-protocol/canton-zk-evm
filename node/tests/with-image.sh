#!/usr/bin/env bash
# <folder> <image>: a copy of the repository's scripts (network/, gateway/, PINS) in <folder> whose PINS names <image> as the node's image, which is where
# network/reth/launch.sh reads it from. The copy's launch.sh, check.sh, stop.sh and make-state.sh are the repository's own. Refuses reth's own image: that
# would test nothing.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
[ $# -eq 2 ] || { echo "usage: $0 <folder> <image>" >&2; exit 2; }
# shellcheck disable=SC1091
. "$ROOT/PINS"
[ "$2" != "$RETH_STOCK_IMAGE" ] || { echo "FAIL: $2 is reth's own image, not the node image" >&2; exit 1; }
mkdir -p "$1"
cp -R "$ROOT/network" "$ROOT/gateway" "$1/"
rm -rf "$1/gateway/tests"
sed -E "s|^RETH_IMAGE=.*|RETH_IMAGE=$2|" "$ROOT/PINS" > "$1/PINS"
grep -q "^RETH_IMAGE=$2\$" "$1/PINS" || { echo "FAIL: could not put the image into the copy's PINS" >&2; exit 1; }
