#!/usr/bin/env bash
# Run daml-lint over the Daml source that is deployed (not the Daml Script tests), then the gate (gate.py) over its findings.
#   daml/lint/run.sh OUT_DIR     writes OUT_DIR/findings.json, OUT_DIR/daml-lint.sarif (reviewed suppressions marked) and prints the gate's verdict
# DAML_LINT names the daml-lint binary (default: the one on PATH). Exit 1 when a high or critical finding is not in suppressions.json.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
out=${1:?usage: run.sh OUT_DIR}
lint=${DAML_LINT:-daml-lint}
mkdir -p "$out"
cd "$root"
# The packages' source, their sidecar modules and the seat's test-only caller. The Daml Script tests (daml*/test, apps/*/test, tests/) hold test fixtures and
# `[x] <- query` pattern binds that are the tests' own assertions; they are not deployed and are not scanned.
scan=(apps/otc/src apps/twin/src daml-seat/src daml-seat/caller/src daml-seat/sidecar daml/src daml/sidecar daml/seat-stub)
# -c /dev/null: no config file (the default is ./daml.yaml). Exit 1 means findings at or above --fail-on; the gate decides, so only 2 (an error) stops here.
"$lint" "${scan[@]}" -c /dev/null -f json -o "$out/findings.json" || [ $? -eq 1 ]
"$lint" "${scan[@]}" -c /dev/null -f sarif -o "$out/daml-lint.raw.sarif" || [ $? -eq 1 ]
python3 -I "$here/gate.py" "$out/findings.json" "$here/suppressions.json" --sarif-in "$out/daml-lint.raw.sarif" --sarif-out "$out/daml-lint.sarif"
