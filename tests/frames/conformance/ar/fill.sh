#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
# Fill the adapter vectors (src/*.py, EELS test sources for rule set 1) with the Ostia fork of the port and keep the fixtures the engines replay.
#
#   tests/frames/conformance/ar/fill.sh TREE OUT [WORKERS] [-- pytest args]
#
# TREE is what tests/frames/eels/build.sh made (the port at the commit in PORT-PIN). OUT gets the fill; `ar/` of this folder is then rewritten
# from it by rules.py: the state tests, the blockchain tests of the transition vectors, and the rule each invalid vector must be refused for.
set -euo pipefail
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
tree=$(cd "${1:?usage: fill.sh TREE OUT [WORKERS] [-- pytest args]}" && pwd)
out=${2:?usage: fill.sh TREE OUT [WORKERS] [-- pytest args]}
workers=${3:-4}
shift 3 2>/dev/null || shift $#
[ "${1:-}" = "--" ] && shift
dir=tests/ostia/eip8141_frame_transactions
cp "$here"/src/test_*.py "$tree/$dir/"
cd "$tree"
uv sync --python 3.12 --quiet
files=()
for f in "$here"/src/test_*.py; do files+=("$dir/$(basename "$f")"); done
uv run fill --fork Ostia "${files[@]}" -n "$workers" --clean --output "$out" "$@"
