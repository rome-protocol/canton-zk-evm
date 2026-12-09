#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Collect the test ids of EELS's EIP-8141 sources under the Bogota fork (at the pinned commit, in a checkout of their own: the
# port's framework no longer runs them) and of the port under the Ostia fork, for `groups.py`.
#
#   tests/frames/eels/collect.sh TREE IDS_DIR
#
# TREE is what `build.sh` made; IDS_DIR gets `ids-base.txt` and `ids-port.txt`. The base checkout is TREE/../execution-specs-base.
set -euo pipefail
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
tree=$(cd "${1:?usage: collect.sh TREE IDS_DIR}" && pwd)
ids=${2:?usage: collect.sh TREE IDS_DIR}
# shellcheck source=PINS
set -a; . "$here/PINS"; set +a
mkdir -p "$ids"
ids=$(cd "$ids" && pwd)
base=$(dirname "$tree")/execution-specs-base
if [ ! -d "$base" ]; then
  git -C "$tree" worktree add --quiet --detach "$base" "$EELS_COMMIT"
fi
[ "$(git -C "$base" rev-parse HEAD)" = "$EELS_COMMIT" ] || { echo "the base checkout is not at $EELS_COMMIT"; exit 1; }
(cd "$base" && uv sync --python 3.12 --quiet &&
  uv run fill --fork Bogota tests/bogota/eip8141_frame_transactions --collect-only -q 2>&1 | grep '::' > "$ids/ids-base.txt")
(cd "$tree" && uv sync --python 3.12 --quiet &&
  uv run fill --fork Ostia tests/ostia/eip8141_frame_transactions --collect-only -q 2>&1 | grep '::' > "$ids/ids-port.txt")
wc -l "$ids/ids-base.txt" "$ids/ids-port.txt"
