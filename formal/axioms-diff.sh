#!/usr/bin/env bash
# Reads on stdin what `lake env lean OstiaMldsa/Statements.lean` printed (the `#print axioms` lines of the pinned file) and fails unless
# it is exactly OstiaMldsa/axioms.txt (or the file named by $1). check.sh pipes the print-out in; tests/static.sh tries it on changed lists.
set -euo pipefail
expected=${1:-$(dirname "$0")/OstiaMldsa/axioms.txt}
printed=$(mktemp)
trap 'rm -f "$printed"' EXIT
cat > "$printed"
diff -u "$expected" "$printed" || { echo "FAIL: the axioms the theorems depend on are not the list in $expected" >&2; exit 1; }
