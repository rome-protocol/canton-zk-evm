#!/usr/bin/env bash
# Translates the proved Rust to Lean: Charon reads a crate (default features, the build the node, the guest and the sidecar use)
# into LLBC, then Aeneas turns the LLBC into Lean. Writes Types.lean and Funs.lean of each target into <output folder>, never into formal/:
#   mldsa   guest/mldsa            -> <output folder>/OstiaMldsa/
#   select  formal/select-crate    -> <output folder>/OstiaSelect/   (the crate is sidecar/src/select.rs, see its src/lib.rs)
# Usage: formal/extract.sh <folder of the Aeneas release bundle (aeneas, charon, charon-driver, rust-toolchain)> <existing output folder> [target ...]
# With no target, every one. Charon runs cargo, which runs build scripts and procedural macros: formal/check.sh does not call this script directly,
# it calls formal/translate.sh, which runs it in a sandbox. To make the translations again after a change of the Rust, run translate.sh the same
# way, then copy: `OUT=$(mktemp -d); formal/translate.sh <bundle> "$OUT" && cp -r "$OUT"/Ostia* formal/`.
# Only the files Types.lean, Funs.lean and the externals check below are its output; it reads TypesExternal.lean and FunsExternal.lean of formal/.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
A=$(cd "${1:?usage: extract.sh <aeneas bundle folder> <output folder> [mldsa|select ...]}" && pwd)
DEST=$(cd "${2:?usage: extract.sh <aeneas bundle folder> <output folder> [mldsa|select ...]}" && pwd)
shift 2
[ $# -gt 0 ] || set -- mldsa select
TC=$(sed -n 's/^channel *= *"\(.*\)"/\1/p' "$A/rust-toolchain")
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
# The externals Aeneas asks for must be the ones TypesExternal.lean and FunsExternal.lean of the target model, no more and no fewer.
names() { if [ -f "$1" ]; then sed -n 's/^axiom \([^ ]*\).*/\1/p' "$1" | sort; fi; }
modelled() { for f in "$@"; do if [ -f "$f" ]; then sed -n 's/^\(structure\|def\) \(libcrux_ml_dsa\.[^ ]*\|core\.[^ ]*\).*/\2/p' "$f"; fi; done | sort; }
for target in "$@"; do
  case $target in
    mldsa) crate=$ROOT/guest/mldsa; llbc=ostia_mldsa; name=OstiaMldsa ;;
    select) crate=$ROOT/formal/select-crate; llbc=ostia_select; name=OstiaSelect ;;
    *) echo "unknown target $target" >&2; exit 64 ;;
  esac
  (cd "$crate" && RUSTUP_TOOLCHAIN=$TC "$A/charon" cargo --preset=aeneas --dest-file "$WORK/$llbc.llbc" -- --locked)
  "$A/aeneas" -backend lean -split-files -dest "$WORK/$llbc" "$WORK/$llbc.llbc"
  mkdir -p "$DEST/$name"
  cp "$WORK/$llbc/Types.lean" "$WORK/$llbc/Funs.lean" "$DEST/$name/"
  want=$(cat <(names "$WORK/$llbc/TypesExternal_Template.lean") <(names "$WORK/$llbc/FunsExternal_Template.lean") | sort)
  have=$(modelled "$ROOT/formal/$name/TypesExternal.lean" "$ROOT/formal/$name/FunsExternal.lean")
  [ "$want" = "$have" ] || { printf '%s: externals asked for:\n%s\nexternals modelled:\n%s\n' "$target" "$want" "$have" >&2; exit 1; }
done
