#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Build the Ostia fork of EELS: clone ethereum/execution-specs at the pinned commit, make the base of the port, apply
# the patches. It fills nothing; `fill.sh` does.
#
#   tests/frames/eels/build.sh WORKDIR
#
# WORKDIR/execution-specs is the tree. A second run starts from a clean checkout of the pinned commit.
set -euo pipefail
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
workdir=${1:?usage: build.sh WORKDIR}
# shellcheck source=PINS
set -a; . "$here/PINS"; set +a
tree=$workdir/execution-specs
mkdir -p "$workdir"
if [ ! -d "$tree/.git" ]; then
  git clone --quiet --filter=blob:none "$EELS_REPO" "$tree"
fi
git -C "$tree" fetch --quiet origin "$EELS_COMMIT" 2>/dev/null || true
git -C "$tree" checkout --quiet --force "$EELS_COMMIT"
[ "$(git -C "$tree" rev-parse HEAD)" = "$EELS_COMMIT" ] || { echo "the checkout is not at $EELS_COMMIT"; exit 1; }
# A clean tree, but not uv's environment: it is rebuilt from the lock by `uv sync`.
git -C "$tree" clean --quiet -fdx -e .venv
git -C "$tree" reset --quiet --hard "$EELS_COMMIT"
# The base, with the files and definitions the port removes already removed (patches/deleted.txt, patches/removed.txt).
python3 "$here/prepare_base.py" "$tree"
for patch in "$here"/patches/*.patch; do
  git -C "$tree" apply --unidiff-zero --whitespace=nowarn "$patch"
done
echo "built $tree"
