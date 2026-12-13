#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
# Shared by tests/libcrux_sha3_vendor.sh and tests/keccak_route_zisk.sh (source it).
#   libcrux_sha3_pristine DEST   unpack libcrux-sha3 0.0.12 exactly as published on crates.io into DEST (made if it is missing, and it must be empty),
#                                after checking the file against the checksum that the Cargo.lock of guest/mldsa records for it.
#   sha2_pristine DEST           the same for sha2 0.11.0, against the checksum that the Cargo.lock of tests/slhdsa_cost records for it.
# Needs ROOT (the repository's folder). Sets LIBCRUX_SHA3_* and SHA2_* (the version, the vendored folder and its patch, and for sha2 the lock that records the checksum).
# shellcheck disable=SC2034
LIBCRUX_SHA3_VERSION=0.0.12
# shellcheck disable=SC2034
LIBCRUX_SHA3_VENDOR=guest/bin/guests/stateless-validator-reth/vendor/libcrux-sha3
# shellcheck disable=SC2034
LIBCRUX_SHA3_PATCH=guest/bin/guests/stateless-validator-reth/vendor/libcrux-sha3-0.0.12-zisk-keccak.patch
# shellcheck disable=SC2034
SHA2_VERSION=0.11.0
# shellcheck disable=SC2034
SHA2_VENDOR=guest/bin/guests/stateless-validator-reth/vendor/sha2
# shellcheck disable=SC2034
SHA2_PATCH=guest/bin/guests/stateless-validator-reth/vendor/sha2-0.11.0-zisk-sha256.patch
# shellcheck disable=SC2034
SHA2_LOCK=tests/slhdsa_cost/Cargo.lock

# crate_checksum CRATE VERSION LOCK: the checksum a lock file records for a crate
crate_checksum() {
  awk -v c="$1" -v v="$2" '/^\[\[package\]\]/ {n = ""; ver = ""} /^name = / {gsub(/"/, "", $3); n = $3} /^version = / {gsub(/"/, "", $3); ver = $3}
    /^checksum = / {gsub(/"/, "", $3); if (n == c && ver == v) print $3}' "$3"
}
libcrux_sha3_checksum() { crate_checksum libcrux-sha3 "$LIBCRUX_SHA3_VERSION" "$1"; }

# crate_pristine CRATE VERSION LOCK DEST
crate_pristine() {
  local dest=$4 tmp want have
  want=$(crate_checksum "$1" "$2" "$3")
  [ "${#want}" = 64 ] || { echo "no checksum of $1 $2 in $3" >&2; return 1; }
  tmp=$(mktemp)
  curl -sSfL -A "Rome Protocol" -o "$tmp" "https://static.crates.io/crates/$1/$1-$2.crate"
  have=$(sha256sum "$tmp" 2> /dev/null | cut -d' ' -f1 || true)
  [ -n "$have" ] || have=$(shasum -a 256 "$tmp" | cut -d' ' -f1)
  [ "$have" = "$want" ] || { echo "the crates.io file of $1 $2 has SHA-256 $have, the lock records $want" >&2; rm -f "$tmp"; return 1; }
  mkdir -p "$dest"
  tar -xzf "$tmp" -C "$dest" --strip-components=1
  rm -f "$tmp"
}
libcrux_sha3_pristine() { crate_pristine libcrux-sha3 "$LIBCRUX_SHA3_VERSION" "$ROOT/guest/mldsa/Cargo.lock" "$1"; }
sha2_pristine() { crate_pristine sha2 "$SHA2_VERSION" "$ROOT/$SHA2_LOCK" "$1"; }
