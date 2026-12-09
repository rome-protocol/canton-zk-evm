#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Fill EELS's EIP-8141 test sources with the Ostia fork and write the fixtures to OUT.
#
#   tests/frames/eels/fill.sh TREE OUT [WORKERS]
#
# TREE is what `build.sh` made. The environment is made from EELS's own lock with the pinned ML-DSA signer added;
# the signature cache stays outside the repository (OSTIA_MLDSA_CACHE_DIR, default the user cache).
set -euo pipefail
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
tree=$(cd "${1:?usage: fill.sh TREE OUT [WORKERS]}" && pwd)
out=${2:?usage: fill.sh TREE OUT [WORKERS]}
workers=${3:-4}
# shellcheck source=PINS
set -a; . "$here/PINS"; set +a
cd "$tree"
uv sync --python 3.12 --quiet
uv run python -c "import dilithium_py, importlib.metadata as m; assert m.version('dilithium-py') == '$DILITHIUM_PY', m.version('dilithium-py')"
uv run fill --fork Ostia tests/ostia/eip8141_frame_transactions -n "$workers" --clean --output "$out" -q
