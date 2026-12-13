#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
# The guest's vendored crates, each the crates.io file plus one committed patch that routes a hash to ZisK's accelerator: libcrux-sha3 (vendor/libcrux-sha3, the Keccak-f permutation)
# and sha2 (vendor/sha2, 0.11.0's SHA-256 compression), both under guest/bin/guests/stateless-validator-reth. One script, two rows (crate, version, where the checksum of the .crate
# is read, patch file), so that the one rule, "a vendored crate is the crates.io file plus its patch", is kept in one place.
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
#
# The sha2 row (SHA-256 on the accelerator for sha2 0.11.0, which slh-dsa takes; the guest's sha2 0.10.9 is the crates.io crate and is not routed):
# 1. Drift: as for libcrux-sha3 (checksum from tests/slhdsa_cost/Cargo.lock), and the patch changes only src/sha256.rs.
# 2. Unsafe: among the patch's added lines exactly two hold `unsafe`, the `unsafe extern "C"` block and the block around the call, with a SAFETY note.
# 3. The arm's cfg is the libcrux-sha3 patch's (off the zkVM target the crate's own compression runs), and the arm's added lines are those of tests/slhdsa_cost's patch, the one that was priced.
# 4. Manifests and locks: only the guest binary's Cargo.toml patches sha2, exactly once, with the folder; every sha2 in any other lock is from crates.io; in the guest binary's lock
#    sha2 0.10.9 is the crates.io crate and sha2 0.11.0 is the patch (under [[patch.unused]] while no crate takes sha2 0.11, a package with no source and no checksum after), never crates.io's.
set -euo pipefail
ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
# shellcheck disable=SC1091
. "$ROOT/tests/libcrux_sha3_lib.sh"
GUEST=guest/bin/guests/stateless-validator-reth
REGISTRY='registry+https://github.com/rust-lang/crates.io-index'
SHA2_GUEST_CHECKSUM=a7507d819769d01a365ab707794a4084392c824f54a7a6a7862f8c3d0892b283  # sha2 0.10.9, the version every other crate in the guest takes
SHA2_PRICED_PATCH=tests/slhdsa_cost/patch/sha2-0.11.0-sha256f.patch
# the row being checked: set by use_row
CRATE='' VERSION='' LOCK='' VENDOR='' PATCH='' FILES=''
use_row() {
  case $1 in
    libcrux) CRATE=libcrux-sha3 VERSION=$LIBCRUX_SHA3_VERSION LOCK=guest/mldsa/Cargo.lock VENDOR=$LIBCRUX_SHA3_VENDOR PATCH=$LIBCRUX_SHA3_PATCH FILES="src/generic_keccak.rs src/lib.rs " ;;
    sha2) CRATE=sha2 VERSION=$SHA2_VERSION LOCK=$SHA2_LOCK VENDOR=$SHA2_VENDOR PATCH=$SHA2_PATCH FILES="src/sha256.rs " ;;
  esac
}

bad=0
problem() { echo "FAIL: $*" >&2; bad=1; }

# files_of DIR: the sorted list of files, and the executable ones, one per line "x path" or "- path"
files_of() { ( cd "$1" && find . ! -type d | LC_ALL=C sort | while IFS= read -r f; do if [ -L "$f" ] || [ ! -f "$f" ]; then echo "! $f"; elif [ -x "$f" ]; then echo "x $f"; else echo "- $f"; fi; done ); }

check_drift() {
  local vendor=$1 patch=$2 tmp
  tmp=$(mktemp -d)
  crate_pristine "$CRATE" "$VERSION" "$ROOT/$LOCK" "$tmp/crate" || { problem "could not get the crates.io file of $CRATE $VERSION"; rm -rf "$tmp"; return; }
  files=$(grep -E '^\+\+\+ ' "$patch" | sed -E 's/^\+\+\+ b\/([^[:space:]]+).*/\1/' | LC_ALL=C sort | tr '\n' ' ')
  [ "$files" = "$FILES" ] || problem "the patch changes '$files', not exactly ${FILES% }"
  if ! git -C "$tmp/crate" apply -p1 "$patch" > "$tmp/patch.log" 2>&1; then problem "the patch does not apply to the crates.io file: $(cat "$tmp/patch.log")"; fi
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

# check_manifests CRATE RE: no manifest but the guest binary's patches, replaces or points at CRATE (a [patch] or [replace] section that matches RE, or CRATE given a path or a git source);
# the vendored crates' own manifests are the crates'
check_manifests() {
  local f
  while IFS= read -r f; do
    case $f in "$ROOT/$GUEST/Cargo.toml" | "$ROOT/$GUEST/vendor/"*) continue ;; esac
    if awk -v re="$2" '/^\[/ {p = ($0 ~ /^\[(patch|replace)/)} p && $0 ~ re {found = 1} END {exit !found}' "$f"; then problem "${f#"$ROOT"/} patches or replaces $1"; fi
    if grep -E "^[[:space:]]*$1[[:space:]]*=" "$f" | grep -qE 'path[[:space:]]*=|git[[:space:]]*='; then problem "${f#"$ROOT"/} points $1 at a path or a git source"; fi
  done < <(find "$ROOT" -name Cargo.toml -not -path '*/target/*' -not -path '*/node_modules/*' -not -path '*/.git/*')
}

# other_locks: every lock file but the guest binary's and the vendored crates' own, one path per line
other_locks() { find "$ROOT" -name Cargo.lock -not -path '*/target/*' -not -path '*/node_modules/*' -not -path '*/.git/*' -not -path '*/vendor/*' | grep -vxF "$ROOT/$GUEST/Cargo.lock" || true; }

check_others() {
  local f name pkgs
  # no other manifest patches or points at libcrux-sha3
  check_manifests libcrux-sha3 libcrux
  # every other lock has the crates.io crate with the checksum of the crate's own lock
  local want
  want=$(libcrux_sha3_checksum "$ROOT/guest/mldsa/Cargo.lock")
  while IFS= read -r f; do
    pkgs=$(awk '/^\[\[package\]\]/ {n = ""; v = ""; s = ""; c = ""} /^name = / {gsub(/"/, "", $3); n = $3} /^version = / {gsub(/"/, "", $3); v = $3}
      /^source = / {s = $3; gsub(/"/, "", s)} /^checksum = / {gsub(/"/, "", $3); c = $3}
      /^$/ {if (n == "libcrux-sha3") print v "|" s "|" c; n = ""}
      END {if (n == "libcrux-sha3") print v "|" s "|" c}' "$f")
    [ -n "$pkgs" ] || continue
    name=${f#"$ROOT"/}
    [ "$pkgs" = "$LIBCRUX_SHA3_VERSION|$REGISTRY|$want" ] || problem "$name has libcrux-sha3 as '$pkgs', not 0.0.12 from crates.io with checksum $want"
  done < <(other_locks)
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

# the sha2 row (H1 to H4 and H9 of the P2 spec, see the header)

# added_lines PATCH: the lines the patch adds, without the leading +; added_code PATCH: the same without // comments
added_lines() { grep -E '^\+' "$1" | grep -vE '^\+\+\+ ' | sed -E 's/^\+//'; }
added_code() { added_lines "$1" | sed -E 's://.*$::'; }

check_unsafe_sha2() {
  local code n e b
  code=$(added_code "$1")
  n=$(printf '%s\n' "$code" | grep -cE '\bunsafe\b' || true)
  e=$(printf '%s\n' "$code" | grep -cE '\bunsafe[[:space:]]+extern[[:space:]]+"C"[[:space:]]*\{' || true)
  b=$(printf '%s\n' "$code" | grep -cE '\bunsafe[[:space:]]*\{' || true)
  [ "$n $e $b" = "2 1 1" ] || problem "the patch adds $n lines with unsafe ($e extern blocks, $b blocks), not exactly the one extern block and the one block around the call"
  added_lines "$1" | grep -qE '^[[:space:]]*// SAFETY:' || problem "the patch's unsafe block has no SAFETY note"
}

# the arm's cfg is the libcrux-sha3 patch's: the zkVM target, and nothing else, takes the accelerator
check_cfg() {
  local mine theirs
  mine=$(added_lines "$1" | sed -nE 's/^[[:space:]]*(\} else )?if #\[cfg\((.*)\)\] \{$/\2/p' | head -n 1)
  theirs=$(added_lines "$ROOT/$LIBCRUX_SHA3_PATCH" | sed -nE 's/^[[:space:]]*#\[cfg\((.*)\)\]$/\1/p' | head -n 1)
  [ -n "$mine" ] && [ "$mine" = "$theirs" ] || problem "the patch's arm has the cfg '$mine', not the zkVM cfg of the libcrux-sha3 patch '$theirs'"
}

# the arm is the one that was priced
check_arm() {
  [ "$(added_lines "$1")" = "$(added_lines "$ROOT/$SHA2_PRICED_PATCH")" ] || problem "the patch's added lines are not those of $SHA2_PRICED_PATCH, the arm that was priced (a change of the arm runs that measurement again)"
}

check_others_sha2() {
  local f odd
  check_manifests sha2 '(^|[^A-Za-z0-9_-])sha2($|[^A-Za-z0-9_-])'
  # every sha2 in every other lock is the crates.io crate (which 0.11 version it is, is not this check's: the node's is whatever k256 0.14 and the others resolve)
  while IFS= read -r f; do
    odd=$(awk -v reg="$REGISTRY" 'function flush() {if (n == "sha2" && (s != reg || length(c) != 64)) print v} /^\[\[/ {flush(); n = ""; v = ""; s = ""; c = ""; next}
      /^name = / {gsub(/"/, "", $3); n = $3} /^version = / {gsub(/"/, "", $3); v = $3} /^source = / {s = $3; gsub(/"/, "", s)} /^checksum = / {gsub(/"/, "", $3); c = $3} END {flush()}' "$f")
    [ -z "$odd" ] || problem "${f#"$ROOT"/} has sha2 $(echo "$odd" | tr '\n' ' ')not from crates.io"
  done < <(other_locks)
}

# check_lock_sha2 LOCK: the guest binary's lock has sha2 0.10.9 from crates.io and sha2 0.11.0 as the patch (unused, or a package with no source and no checksum), never crates.io's 0.11
check_lock_sha2() {
  local got old
  got=$(awk 'function flush() {if (n == "sha2") print k "|" v "|" s "|" c} /^\[\[(package|patch\.unused)\]\]/ {flush(); k = ($0 ~ /patch/) ? "patch" : "package"; n = ""; v = ""; s = ""; c = ""; next}
    /^name = / {gsub(/"/, "", $3); n = $3} /^version = / {gsub(/"/, "", $3); v = $3} /^source = / {s = $3; gsub(/"/, "", s)} /^checksum = / {gsub(/"/, "", $3); c = $3} END {flush()}' "$1" | LC_ALL=C sort)
  old="package|0.10.9|$REGISTRY|$SHA2_GUEST_CHECKSUM"
  [ "$got" = "$(printf '%s\n%s' "$old" "patch|$SHA2_VERSION||")" ] || [ "$got" = "$(printf '%s\n%s' "$old" "package|$SHA2_VERSION||")" ] \
    || problem "the guest binary's lock has sha2 as '$(echo "$got" | tr '\n' ' ')', not 0.10.9 from crates.io and $SHA2_VERSION as the patch (no source, no checksum)"
}

check_guest_sha2() {
  grep -qE "^sha2[[:space:]]*=[[:space:]]*\{[[:space:]]*path[[:space:]]*=[[:space:]]*\"vendor/sha2\"[[:space:]]*\}" "$ROOT/$GUEST/Cargo.toml" \
    || problem "$GUEST/Cargo.toml does not patch sha2 with { path = \"vendor/sha2\" }"
  [ "$(awk '/^\[/ {p = ($0 ~ /^\[patch/)} p && /^sha2/ {n++} END {print n + 0}' "$ROOT/$GUEST/Cargo.toml")" = 1 ] \
    || problem "sha2 is not patched exactly once in $GUEST/Cargo.toml"
  check_lock_sha2 "$ROOT/$GUEST/Cargo.lock"
}

run_all() {
  bad=0
  use_row libcrux
  check_drift "$ROOT/$VENDOR" "$ROOT/$PATCH"
  check_unsafe "$ROOT/$VENDOR"
  check_others
  check_guest
  use_row sha2
  check_drift "$ROOT/$VENDOR" "$ROOT/$PATCH"
  check_unsafe_sha2 "$ROOT/$PATCH"
  check_cfg "$ROOT/$PATCH"
  check_arm "$ROOT/$PATCH"
  check_others_sha2
  check_guest_sha2
  return $bad
}

if [ "${1:-}" != "--self-test" ]; then
  run_all && echo "libcrux-sha3 and sha2 vendor: ok"
  exit $?
fi

run_all || { echo "the checks fail on the repository itself" >&2; exit 1; }
echo "the checks pass on the repository"
W=$(mktemp -d)
trap 'rm -rf "$W"' EXIT
# refuse NAME KIND: the check of that kind, run on the changed copy in $W (the vendored folder c, the patch p, the guest lock l), must fail
refuse() {
  bad=0
  case $2 in
    drift | sha2-drift) check_drift "$W/c" "$ROOT/$PATCH" 2> /dev/null ;;
    unsafe) check_unsafe "$W/c" 2> /dev/null ;;
    sha2-unsafe) check_unsafe_sha2 "$W/p" 2> /dev/null ;;
    sha2-cfg) check_cfg "$W/p" 2> /dev/null ;;
    sha2-arm) check_arm "$W/p" 2> /dev/null ;;
    sha2-lock) check_lock_sha2 "$W/l" 2> /dev/null ;;
  esac
  [ $bad = 1 ] || { echo "SELF-TEST FAIL: the $2 check accepted: $1" >&2; exit 1; }
  echo "refused ($2): $1"
}
fresh() { rm -rf "$W/c"; cp -R "$ROOT/$VENDOR" "$W/c"; }
use_row libcrux
fresh; echo '// a test edit' >> "$W/c/src/portable.rs"; refuse "a comment added to a file the patch does not touch" drift
fresh; echo '// a test edit' >> "$W/c/src/generic_keccak.rs"; refuse "a comment added to a file the patch touches" drift
fresh; sed -i.bak 's/for i in 0\.\.24 {/for i in 0..23 {/' "$W/c/src/generic_keccak.rs"; rm "$W/c/src/generic_keccak.rs.bak"; refuse "the round count changed from 24 to 23" drift
fresh; sed -i.bak 's/^edition = "2021"/edition = "2024"/' "$W/c/Cargo.toml"; rm "$W/c/Cargo.toml.bak"; refuse "an edit of Cargo.toml" drift
fresh; echo '// a test edit' >> "$W/c/tests/portable.rs"; refuse "a test file of the crate edited" drift
fresh; rm "$W/c/tests/portable.rs"; refuse "a test file deleted" drift
fresh; echo 'x' > "$W/c/src/extra.rs"; refuse "a new file" drift
fresh; chmod +x "$W/c/README.md"; refuse "a file made executable" drift
fresh; printf '\nfn extra(p: *const u8) -> u8 { unsafe { *p } }\n' >> "$W/c/src/portable.rs"; refuse "a second unsafe block" unsafe
fresh; printf '\nunsafe fn extra() {}\n' >> "$W/c/src/portable.rs"; refuse "an unsafe fn" unsafe
fresh; sed -i.bak 's/^#!\[deny(unsafe_code)\]/#![allow(unsafe_code)]/' "$W/c/src/lib.rs"; rm "$W/c/src/lib.rs.bak"; refuse "deny(unsafe_code) at the root changed to allow" unsafe
fresh; sed -i.bak 's/#\[allow(unsafe_code)\]//' "$W/c/src/generic_keccak.rs"; rm "$W/c/src/generic_keccak.rs.bak"; refuse "the allow on the function removed" unsafe
echo "libcrux-sha3 vendor self-test: ok"
use_row sha2
fresh; echo '// a test edit' >> "$W/c/src/sha512.rs"; refuse "a comment added to a file the patch does not touch" sha2-drift
fresh; echo '// a test edit' >> "$W/c/src/sha256.rs"; refuse "a comment added to src/sha256.rs, the file the patch touches" sha2-drift
fresh; sed -i.bak 's/^edition = "2024"/edition = "2021"/' "$W/c/Cargo.toml"; rm "$W/c/Cargo.toml.bak"; refuse "an edit of Cargo.toml" sha2-drift
fresh; echo 'x' > "$W/c/src/extra.rs"; refuse "a new file" sha2-drift
fresh; chmod +x "$W/c/README.md"; refuse "a file made executable" sha2-drift
cp "$ROOT/$PATCH" "$W/p"; echo '+        unsafe { core::hint::unreachable_unchecked() }' >> "$W/p"; refuse "a third line with unsafe among the patch's added lines" sha2-unsafe
cp "$ROOT/$PATCH" "$W/p"; sed -i.bak 's/target_os = "zkvm"/target_os = "linux"/' "$W/p"; rm "$W/p.bak"; refuse "the arm's cfg changed" sha2-cfg
cp "$ROOT/$PATCH" "$W/p"; sed -i.bak 's/ << 32;/ << 31;/' "$W/p"; rm "$W/p.bak"; refuse "an added line that differs from the patch that was priced" sha2-arm
cp "$ROOT/$GUEST/Cargo.lock" "$W/l"; printf '\n[[package]]\nname = "sha2"\nversion = "%s"\nsource = "%s"\nchecksum = "%s"\n' "$SHA2_VERSION" "$REGISTRY" "$(crate_checksum sha2 "$SHA2_VERSION" "$ROOT/$SHA2_LOCK")" >> "$W/l"; refuse "a guest binary lock that holds sha2 0.11.0 from crates.io" sha2-lock
echo "sha2 vendor self-test: ok"
