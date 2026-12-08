#!/usr/bin/env bash
# Translates the proved Rust to Lean: Charon reads a crate (default features, the build the node, the guest and the sidecar use)
# into LLBC, then Aeneas turns the LLBC into Lean. Writes Types.lean and Funs.lean of each target, which are never edited by hand.
#   mldsa   guest/mldsa            -> formal/OstiaMldsa/
#   select  formal/select-crate    -> formal/OstiaSelect/   (the crate is sidecar/src/select.rs, see its src/lib.rs)
# Usage: formal/extract.sh <folder of the Aeneas release bundle (aeneas, charon, charon-driver, rust-toolchain)> [target ...]
# With no target, every one.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
A=$(cd "${1:?usage: extract.sh <aeneas bundle folder> [mldsa|select ...]}" && pwd)
shift
[ $# -gt 0 ] || set -- mldsa select
TC=$(sed -n 's/^channel *= *"\(.*\)"/\1/p' "$A/rust-toolchain")
OUT=$(mktemp -d)
trap 'rm -rf "$OUT"' EXIT
# The externals Aeneas asks for must be the ones TypesExternal.lean and FunsExternal.lean of the target model, no more and no fewer.
names() { if [ -f "$1" ]; then sed -n 's/^axiom \([^ ]*\).*/\1/p' "$1" | sort; fi; }
modelled() { for f in "$@"; do if [ -f "$f" ]; then sed -n 's/^\(structure\|def\) \(libcrux_ml_dsa\.[^ ]*\|core\.[^ ]*\).*/\2/p' "$f"; fi; done | sort; }
for target in "$@"; do
  case $target in
    mldsa) crate=$ROOT/guest/mldsa; llbc=ostia_mldsa; dest=$ROOT/formal/OstiaMldsa ;;
    select) crate=$ROOT/formal/select-crate; llbc=ostia_select; dest=$ROOT/formal/OstiaSelect ;;
    *) echo "unknown target $target" >&2; exit 64 ;;
  esac
  (cd "$crate" && RUSTUP_TOOLCHAIN=$TC "$A/charon" cargo --preset=aeneas --dest-file "$OUT/$llbc.llbc" -- --locked)
  "$A/aeneas" -backend lean -split-files -dest "$OUT/$llbc" "$OUT/$llbc.llbc"
  cp "$OUT/$llbc/Types.lean" "$OUT/$llbc/Funs.lean" "$dest/"
  want=$(cat <(names "$OUT/$llbc/TypesExternal_Template.lean") <(names "$OUT/$llbc/FunsExternal_Template.lean") | sort)
  have=$(modelled "$dest/TypesExternal.lean" "$dest/FunsExternal.lean")
  [ "$want" = "$have" ] || { printf '%s: externals asked for:\n%s\nexternals modelled:\n%s\n' "$target" "$want" "$have" >&2; exit 1; }
done
