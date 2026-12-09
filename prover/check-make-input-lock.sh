#!/usr/bin/env bash
# Checks the lock file of the input tool (prover/make-input/Cargo.lock, tracked, and what make-input.sh builds with: cargo build --locked) against the
# two things it is meant to follow:
#
#  1. The guest's lock (guest/bin/guests/stateless-validator-reth/Cargo.lock). The guest's block types, keys and stdin writers must be built from the
#     versions the guest has, so for every package name the two locks share, the tool's lock must hold a version the guest's lock holds. A second
#     version beside the guest's (a crate the ZisK SDK's own tree needs at another major version) is allowed; a version in place of the guest's is not.
#     The names in MOVED are the exception: build helpers, time and logging crates that the SDK's tree needs at other versions than the guest's, and
#     that write no byte of the input.
#  2. PINS. The tool writes the stdin through zisk-sdk, so its requirement is the exact ZISK_VERSION ("=1.4.0-alpha") and the lock holds that one
#     version, not whatever 1.x release is newest the day the lock is made.
#
# Usage: check-make-input-lock.sh   (no arguments; exits 1 and says what differs, 0 when all hold)
set -euo pipefail
ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
GUEST=$ROOT/guest/bin/guests/stateless-validator-reth/Cargo.lock
TOOL=$ROOT/prover/make-input/Cargo.lock
MANIFEST=$ROOT/prover/make-input/Cargo.toml
MOVED="cc find-msvc-tools time time-core time-macros tracing-subscriber"

# shellcheck disable=SC1091
ZISK_VERSION=$(. "$ROOT/PINS" && printf '%s' "$ZISK_VERSION")
[ -n "$ZISK_VERSION" ] || { echo "no ZISK_VERSION in PINS" >&2; exit 1; }
for f in "$GUEST" "$TOOL" "$MANIFEST"; do [ -f "$f" ] || { echo "missing: ${f#"$ROOT"/}" >&2; exit 1; }; done

bad=0
if ! grep -Eq "^zisk-sdk[[:space:]]*=[[:space:]]*\"=$ZISK_VERSION\"" "$MANIFEST"; then
  echo "zisk-sdk in prover/make-input/Cargo.toml is not exactly \"=$ZISK_VERSION\" (the ZISK_VERSION of PINS)" >&2
  bad=1
fi

# Every package that comes from a source (registry or git; the workspace's own crates have none) as "name version".
packages() { awk '/^\[\[package\]\]/ {n = ""; v = ""} /^name = / {gsub(/"/, "", $3); n = $3} /^version = / {gsub(/"/, "", $3); v = $3} /^source = / {if (n != "") print n, v}' "$1"; }

[ -n "$(packages "$GUEST")" ] || { echo "the guest's lock holds no package: ${GUEST#"$ROOT"/}" >&2; exit 1; }

sdk=$(packages "$TOOL" | awk '$1 == "zisk-sdk" {print $2}' | tr '\n' ' ')
if [ "$sdk" != "$ZISK_VERSION " ]; then
  echo "zisk-sdk in prover/make-input/Cargo.lock is '${sdk% }', not $ZISK_VERSION (PINS)" >&2
  bad=1
fi

report=$(awk -v moved="$MOVED" '
  BEGIN { n = split(moved, m, " "); for (i = 1; i <= n; i++) skip[m[i]] = 1 }
  FILENAME == ARGV[1] { g[$1 " " $2] = 1; gv[$1] = gv[$1] " " $2; next }
  { t[$1 " " $2] = 1; tv[$1] = tv[$1] " " $2 }
  END {
    for (name in tv) {
      if (!(name in gv) || (name in skip)) continue
      ok = 0
      split(tv[name], vs, " ")
      for (i in vs) if ((name " " vs[i]) in g) ok = 1
      if (!ok) printf "%s: the tool is locked to%s, the guest has%s\n", name, tv[name], gv[name]
    }
  }' <(packages "$GUEST") <(packages "$TOOL") | sort)
if [ -n "$report" ]; then
  echo "prover/make-input/Cargo.lock does not follow the guest's lock:" >&2
  echo "$report" >&2
  bad=1
fi
exit $bad
