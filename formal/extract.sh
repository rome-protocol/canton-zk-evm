#!/usr/bin/env bash
# Translates guest/mldsa to Lean: Charon reads the crate (default features, the build the node and the guest use) into LLBC,
# then Aeneas turns the LLBC into Lean. Writes formal/OstiaMldsa/Types.lean and Funs.lean, which are never edited by hand.
# Usage: formal/extract.sh <folder of the Aeneas release bundle (aeneas, charon, charon-driver, rust-toolchain)>
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
A=$(cd "${1:?usage: extract.sh <aeneas bundle folder>}" && pwd)
TC=$(sed -n 's/^channel *= *"\(.*\)"/\1/p' "$A/rust-toolchain")
OUT=$(mktemp -d)
trap 'rm -rf "$OUT"' EXIT
(cd "$ROOT/guest/mldsa" && RUSTUP_TOOLCHAIN=$TC "$A/charon" cargo --preset=aeneas --dest-file "$OUT/ostia_mldsa.llbc" -- --locked)
"$A/aeneas" -backend lean -split-files -dest "$OUT/lean" "$OUT/ostia_mldsa.llbc"
cp "$OUT/lean/Types.lean" "$OUT/lean/Funs.lean" "$ROOT/formal/OstiaMldsa/"
# The externals Aeneas asks for must be the ones TypesExternal.lean and FunsExternal.lean model, no more and no fewer.
names() { sed -n 's/^axiom \([^ ]*\).*/\1/p' "$1" | sort; }
want=$(cat <(names "$OUT/lean/TypesExternal_Template.lean") <(names "$OUT/lean/FunsExternal_Template.lean") | sort)
have=$(sed -n 's/^\(structure\|def\) \(libcrux_ml_dsa\.[^ ]*\|core\.[^ ]*\).*/\2/p' "$ROOT/formal/OstiaMldsa/TypesExternal.lean" "$ROOT/formal/OstiaMldsa/FunsExternal.lean" | sort)
[ "$want" = "$have" ] || { printf 'externals asked for:\n%s\nexternals modelled:\n%s\n' "$want" "$have" >&2; exit 1; }
