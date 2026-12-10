#!/usr/bin/env bash
# Checks the lock files of what is built from the ML-DSA core crate (guest/mldsa): the guest's and the node's.
#   check-mldsa-lock.sh GUEST_LOCK CRATE_LOCK NODE_LOCK
# 1. The guest's lock holds the real crate (ostia-mldsa at the crate's own version), never the stand-in (0.0.0), which answers word 0 to every check.
# 2. Every libcrux-* package in the guest's and the node's lock has the version and checksum of the crate's own lock: the check the node and
#    the guest run is the one the crate's tests ran. (Only libcrux-ml-dsa is pinned with `=`; the rest follow the lock.)
#    The one exception is libcrux-sha3 in the guest's lock: the guest builds the vendored copy that routes Keccak-f to ZisK's accelerator
#    (guest/bin/guests/stateless-validator-reth/vendor), a path package, so it has the crate's version and no checksum. A checksum there would mean
#    the guest builds the crates.io crate and the routing is off. tests/libcrux_sha3_vendor.sh checks the copy itself.
set -euo pipefail
[ $# -eq 3 ] || { echo "usage: $0 GUEST_LOCK CRATE_LOCK NODE_LOCK" >&2; exit 64; }
fail() { echo "FAIL: $*" >&2; exit 1; }
for f in "$@"; do [ -f "$f" ] || fail "no lock file $f"; done

# packages FILE PREFIX: one "name version checksum" line per [[package]] whose name starts with PREFIX.
packages() {
  awk -v prefix="$2" '
    function flush() { if (name != "" && index(name, prefix) == 1) print name, version, checksum; name = ""; version = ""; checksum = "" }
    /^\[\[package\]\]/ { flush(); next }
    /^name = / { gsub(/"/, "", $3); name = $3 }
    /^version = / { gsub(/"/, "", $3); version = $3 }
    /^checksum = / { gsub(/"/, "", $3); checksum = $3 }
    END { flush() }' "$1"
}

crate=$(packages "$2" ostia-mldsa | awk '$1 == "ostia-mldsa" { print $2 }')
[ -n "$crate" ] || fail "the crate's own lock ($2) does not list ostia-mldsa"
for lock in "$1" "$3"; do
  have=$(packages "$lock" ostia-mldsa | awk '$1 == "ostia-mldsa" { print $2 }')
  [ -n "$have" ] || fail "$lock does not list ostia-mldsa"
  [ "$have" != "0.0.0" ] || fail "$lock holds the stand-in ostia-mldsa 0.0.0 (it checks no signature); build against guest/mldsa"
  [ "$have" = "$crate" ] || fail "$lock holds ostia-mldsa $have, the crate is $crate"
  [ -n "$(packages "$lock" libcrux-ml-dsa)" ] || fail "$lock does not list libcrux-ml-dsa"
  while read -r name version checksum; do
    want=$(packages "$2" libcrux- | awk -v n="$name" '$1 == n { print $2, $3 }')
    [ -n "$want" ] || fail "$lock lists $name, which the crate's lock does not"
    if [ "$lock" = "$1" ] && [ "$name" = libcrux-sha3 ]; then
      [ -z "$checksum" ] || fail "$lock has libcrux-sha3 $version from crates.io ($checksum); the guest must hold the vendored copy, which has no checksum"
      [ "$version" = "${want%% *}" ] || fail "$lock has the vendored libcrux-sha3 $version; the crate's lock has ${want%% *}"
      continue
    fi
    [ "$want" = "$version $checksum" ] || fail "$lock has $name $version ($checksum); the crate's lock has $want"
  done < <(packages "$lock" libcrux-)
done
echo "ostia-mldsa $crate and its libcrux-* packages are the same in all three locks"
