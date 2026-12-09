#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
# Shared by tests/libcrux_sha3_vendor.sh and tests/keccak_route_zisk.sh (source it).
#   libcrux_sha3_pristine DEST   unpack libcrux-sha3 0.0.12 exactly as published on crates.io into DEST (made if it is missing, and it must be empty),
#                                after checking the file against the checksum that the Cargo.lock of guest/mldsa records for it.
# Needs ROOT (the repository's folder). Sets LIBCRUX_SHA3_VERSION and LIBCRUX_SHA3_CHECKSUM.
# shellcheck disable=SC2034
LIBCRUX_SHA3_VERSION=0.0.12
# shellcheck disable=SC2034
LIBCRUX_SHA3_VENDOR=guest/bin/guests/stateless-validator-reth/vendor/libcrux-sha3
# shellcheck disable=SC2034
LIBCRUX_SHA3_PATCH=guest/bin/guests/stateless-validator-reth/vendor/libcrux-sha3-0.0.12-zisk-keccak.patch

libcrux_sha3_checksum() {
  awk -v v="$LIBCRUX_SHA3_VERSION" '/^\[\[package\]\]/ {n = ""; ver = ""} /^name = / {gsub(/"/, "", $3); n = $3} /^version = / {gsub(/"/, "", $3); ver = $3}
    /^checksum = / {gsub(/"/, "", $3); if (n == "libcrux-sha3" && ver == v) print $3}' "$1"
}

libcrux_sha3_pristine() {
  local dest=$1 tmp want have
  want=$(libcrux_sha3_checksum "$ROOT/guest/mldsa/Cargo.lock")
  [ "${#want}" = 64 ] || { echo "no checksum of libcrux-sha3 $LIBCRUX_SHA3_VERSION in guest/mldsa/Cargo.lock" >&2; return 1; }
  tmp=$(mktemp)
  curl -sSfL -o "$tmp" "https://static.crates.io/crates/libcrux-sha3/libcrux-sha3-$LIBCRUX_SHA3_VERSION.crate"
  have=$(sha256sum "$tmp" 2> /dev/null | cut -d' ' -f1 || true)
  [ -n "$have" ] || have=$(shasum -a 256 "$tmp" | cut -d' ' -f1)
  [ "$have" = "$want" ] || { echo "the crates.io file of libcrux-sha3 $LIBCRUX_SHA3_VERSION has SHA-256 $have, the lock records $want" >&2; rm -f "$tmp"; return 1; }
  mkdir -p "$dest"
  tar -xzf "$tmp" -C "$dest" --strip-components=1
  rm -f "$tmp"
}
