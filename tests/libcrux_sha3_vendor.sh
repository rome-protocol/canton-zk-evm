#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
# The guest's copy of libcrux-sha3 (guest/bin/guests/stateless-validator-reth/vendor/libcrux-sha3), which routes the Keccak-f permutation to ZisK's accelerator.
#
#   tests/libcrux_sha3_vendor.sh               the checks on the repository
#   tests/libcrux_sha3_vendor.sh --self-test   the checks on the repository, then each check on a copy that was changed, which it must refuse
#
# 1. Drift: the vendored copy is the crates.io file of libcrux-sha3 0.0.12 (checked against the checksum in guest/mldsa/Cargo.lock) plus the committed patch, file for file
#    and byte for byte, with the same executable files, and the patch changes only src/generic_keccak.rs and src/lib.rs. Any other change fails.
# 2. Unsafe: the vendored crate has exactly one unsafe block (and the one extern block it calls through), no other unsafe item, one `allow(unsafe_code)` (on the
#    function that holds the block) and `deny(unsafe_code)` at its root, so the compiler refuses any other.
# 3. Nothing else is patched: no Cargo.toml but the guest binary's patches libcrux-sha3, and every other lock file in the repository (the node's, the ML-DSA crate's, the
#    input tool's) has libcrux-sha3 0.0.12 from crates.io with the checksum the crate's lock has. The node therefore builds the unpatched crate.
# 4. The guest binary's own files: its Cargo.toml patches crates.io with the vendored folder, and its Cargo.lock has the vendored copy as a package with no source.
set -euo pipefail
ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
# shellcheck disable=SC1091
. "$ROOT/tests/libcrux_sha3_lib.sh"
GUEST=guest/bin/guests/stateless-validator-reth
REGISTRY='registry+https://github.com/rust-lang/crates.io-index'

bad=0
problem() { echo "FAIL: $*" >&2; bad=1; }

# files_of DIR: the sorted list of files, and the executable ones, one per line "x path" or "- path"
files_of() { ( cd "$1" && find . ! -type d | LC_ALL=C sort | while IFS= read -r f; do if [ -L "$f" ] || [ ! -f "$f" ]; then echo "! $f"; elif [ -x "$f" ]; then echo "x $f"; else echo "- $f"; fi; done ); }

check_drift() {
  local vendor=$1 patch=$2 tmp
  tmp=$(mktemp -d)
  libcrux_sha3_pristine "$tmp/crate" || { problem "could not get the crates.io file of libcrux-sha3 $LIBCRUX_SHA3_VERSION"; rm -rf "$tmp"; return; }
  files=$(grep -E '^\+\+\+ ' "$patch" | sed -E 's/^\+\+\+ b\/([^[:space:]]+).*/\1/' | LC_ALL=C sort | tr '\n' ' ')
  [ "$files" = "src/generic_keccak.rs src/lib.rs " ] || problem "the patch changes '$files', not exactly src/generic_keccak.rs and src/lib.rs"
  if ! patch -s -p1 -d "$tmp/crate" < "$patch" > "$tmp/patch.log" 2>&1; then problem "the patch does not apply to the crates.io file: $(cat "$tmp/patch.log")"; fi
  if [ -n "$(find "$tmp/crate" -name '*.orig' -o -name '*.rej')" ]; then problem "the patch left .orig or .rej files (it does not apply cleanly)"; fi
  if ! diff -r "$tmp/crate" "$vendor" > "$tmp/diff.txt" 2>&1; then problem "the vendored copy is not the crates.io file plus the patch: $(head -n 5 "$tmp/diff.txt" | tr '\n' ';')"; fi
  if [ "$(files_of "$tmp/crate")" != "$(files_of "$vendor")" ]; then problem "the vendored copy has other files, or other file modes (executable or not), than the crates.io file plus the patch"; fi
  rm -rf "$tmp"
}

# strip_comments FILE: the file without // comments (the crate has no block comments around code; one with a quote in it would only make the check stricter)
strip_comments() { sed -E 's://.*$::' "$1"; }

check_unsafe() {
  local vendor=$1 f blocks=0 externs=0 other=0 allows=0
  while IFS= read -r f; do
    b=$(strip_comments "$f" | grep -cE '\bunsafe[[:space:]]*\{' || true)
    e=$(strip_comments "$f" | grep -cE '\bunsafe[[:space:]]+extern\b' || true)
    t=$(strip_comments "$f" | grep -cE '\bunsafe\b' || true)
    a=$(strip_comments "$f" | grep -cE 'allow\([^)]*unsafe_code' || true)
    blocks=$((blocks + b)); externs=$((externs + e)); other=$((other + t - b - e)); allows=$((allows + a))
  done < <(find "$vendor/src" "$vendor/build.rs" -name '*.rs')
  [ "$blocks" = 1 ] || problem "the vendored crate has $blocks unsafe blocks, not exactly 1"
  [ "$externs" = 1 ] || problem "the vendored crate has $externs unsafe extern blocks, not exactly 1"
  [ "$other" = 0 ] || problem "the vendored crate has $other other uses of the unsafe keyword (an unsafe fn, impl or trait)"
  [ "$allows" = 1 ] || problem "the vendored crate has $allows allow(unsafe_code), not exactly 1"
  grep -q '^#!\[deny(unsafe_code)\]' "$vendor/src/lib.rs" || problem "src/lib.rs does not deny(unsafe_code) at its root"
  if grep -qE 'forbid\(unsafe_code\)' "$vendor/src/lib.rs"; then problem "src/lib.rs still forbids unsafe_code, which no allow can relax"; fi
}

check_others() {
  local f name pkgs
  # no other manifest patches or points at libcrux-sha3 (the vendored crate's own manifest is the crate's)
  while IFS= read -r f; do
    case $f in "$ROOT/$GUEST/Cargo.toml" | "$ROOT/$GUEST/vendor/"*) continue ;; esac
    if awk '/^\[/ {p = ($0 ~ /^\[(patch|replace)/)} p && /libcrux/ {found = 1} END {exit !found}' "$f"; then problem "${f#"$ROOT"/} patches or replaces a libcrux crate"; fi
    if grep -E 'libcrux-sha3' "$f" | grep -qE 'path[[:space:]]*=|git[[:space:]]*='; then problem "${f#"$ROOT"/} points libcrux-sha3 at a path or a git source"; fi
  done < <(find "$ROOT" -name Cargo.toml -not -path '*/target/*' -not -path '*/node_modules/*' -not -path '*/.git/*')
  # every other lock has the crates.io crate with the checksum of the crate's own lock
  local want
  want=$(libcrux_sha3_checksum "$ROOT/guest/mldsa/Cargo.lock")
  while IFS= read -r f; do
    [ "$f" = "$ROOT/$GUEST/Cargo.lock" ] && continue
    pkgs=$(awk '/^\[\[package\]\]/ {n = ""; v = ""; s = ""; c = ""} /^name = / {gsub(/"/, "", $3); n = $3} /^version = / {gsub(/"/, "", $3); v = $3}
      /^source = / {s = $3; gsub(/"/, "", s)} /^checksum = / {gsub(/"/, "", $3); c = $3}
      /^$/ {if (n == "libcrux-sha3") print v "|" s "|" c; n = ""}
      END {if (n == "libcrux-sha3") print v "|" s "|" c}' "$f")
    [ -n "$pkgs" ] || continue
    name=${f#"$ROOT"/}
    [ "$pkgs" = "$LIBCRUX_SHA3_VERSION|$REGISTRY|$want" ] || problem "$name has libcrux-sha3 as '$pkgs', not 0.0.12 from crates.io with checksum $want"
  done < <(find "$ROOT" -name Cargo.lock -not -path '*/target/*' -not -path '*/node_modules/*' -not -path '*/.git/*' -not -path '*/vendor/*')
}

check_guest() {
  grep -qE "^libcrux-sha3[[:space:]]*=[[:space:]]*\{[[:space:]]*path[[:space:]]*=[[:space:]]*\"vendor/libcrux-sha3\"[[:space:]]*\}" "$ROOT/$GUEST/Cargo.toml" \
    || problem "$GUEST/Cargo.toml does not patch libcrux-sha3 with { path = \"vendor/libcrux-sha3\" }"
  [ "$(awk '/^\[patch\.crates-io\]/ {p = 1; next} /^\[/ {p = 0} p && /^libcrux-sha3/ {n++} END {print n + 0}' "$ROOT/$GUEST/Cargo.toml")" = 1 ] \
    || problem "libcrux-sha3 is not patched exactly once in [patch.crates-io] of $GUEST/Cargo.toml"
  local lock=$ROOT/$GUEST/Cargo.lock got
  got=$(awk '/^\[\[package\]\]/ {n = ""; v = ""; extra = ""} /^name = / {gsub(/"/, "", $3); n = $3} /^version = / {gsub(/"/, "", $3); v = $3} /^(source|checksum) = / {extra = "has " $1}
    /^$/ {if (n == "libcrux-sha3") print v extra; n = ""} END {if (n == "libcrux-sha3") print v extra}' "$lock")
  [ "$got" = "$LIBCRUX_SHA3_VERSION" ] || problem "$GUEST/Cargo.lock has libcrux-sha3 as '$got', not the vendored 0.0.12 with no source and no checksum"
}

run_all() {
  bad=0
  check_drift "$ROOT/$LIBCRUX_SHA3_VENDOR" "$ROOT/$LIBCRUX_SHA3_PATCH"
  check_unsafe "$ROOT/$LIBCRUX_SHA3_VENDOR"
  check_others
  check_guest
  return $bad
}

if [ "${1:-}" != "--self-test" ]; then
  run_all && echo "libcrux-sha3 vendor: ok"
  exit $?
fi

run_all || { echo "the checks fail on the repository itself" >&2; exit 1; }
echo "the checks pass on the repository"
V=$ROOT/$LIBCRUX_SHA3_VENDOR
W=$(mktemp -d)
trap 'rm -rf "$W"' EXIT
refuse() { # NAME CHECK(drift|unsafe): the check run on the copy in $W/c must fail
  bad=0
  case $2 in
    drift) check_drift "$W/c" "$ROOT/$LIBCRUX_SHA3_PATCH" 2> /dev/null ;;
    unsafe) check_unsafe "$W/c" 2> /dev/null ;;
  esac
  [ $bad = 1 ] || { echo "SELF-TEST FAIL: the $2 check accepted: $1" >&2; exit 1; }
  echo "refused ($2): $1"
}
fresh() { rm -rf "$W/c"; cp -R "$V" "$W/c"; }
fresh; echo '// a test edit' >> "$W/c/src/portable.rs"; refuse "a comment added to a file the patch does not touch" drift
fresh; echo '// a test edit' >> "$W/c/src/generic_keccak.rs"; refuse "a comment added to a file the patch touches" drift
fresh; sed -i.bak 's/for i in 0\.\.24 {/for i in 0..23 {/' "$W/c/src/generic_keccak.rs"; rm "$W/c/src/generic_keccak.rs.bak"; refuse "the round count changed from 24 to 23" drift
fresh; sed -i.bak 's/^edition = "2021"/edition = "2024"/' "$W/c/Cargo.toml"; rm "$W/c/Cargo.toml.bak"; refuse "an edit of Cargo.toml" drift
fresh; rm "$W/c/tests/portable.rs"; refuse "a test file deleted" drift
fresh; echo 'x' > "$W/c/src/extra.rs"; refuse "a new file" drift
fresh; chmod +x "$W/c/README.md"; refuse "a file made executable" drift
fresh; printf '\nfn extra(p: *const u8) -> u8 { unsafe { *p } }\n' >> "$W/c/src/portable.rs"; refuse "a second unsafe block" unsafe
fresh; printf '\nunsafe fn extra() {}\n' >> "$W/c/src/portable.rs"; refuse "an unsafe fn" unsafe
fresh; sed -i.bak 's/^#!\[deny(unsafe_code)\]/#![allow(unsafe_code)]/' "$W/c/src/lib.rs"; rm "$W/c/src/lib.rs.bak"; refuse "deny(unsafe_code) at the root changed to allow" unsafe
fresh; sed -i.bak 's/#\[allow(unsafe_code)\]//' "$W/c/src/generic_keccak.rs"; rm "$W/c/src/generic_keccak.rs.bak"; refuse "the allow on the function removed" unsafe
echo "libcrux-sha3 vendor self-test: ok"
