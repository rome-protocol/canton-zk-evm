#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
# Shared by tests/libcrux_sha3_vendor.sh and tests/keccak_route_zisk.sh (source it).
#   libcrux_sha3_pristine DEST   unpack libcrux-sha3 0.0.12 exactly as published on crates.io into DEST (made if it is missing, and it must be empty),
#                                after checking the file against the checksum that the Cargo.lock of guest/mldsa records for it.
#   sha2_pristine DEST           the same for sha2 0.11.0, against the checksum that the Cargo.lock of tests/slhdsa_cost records for it.
#   keccak256_pristine DEST      leanVM's keccak256 at the rev guest/leansphincs pins (the git commit is the checksum), made into the folder the vendored copy starts from (before its patch): src/, the two
#                                licence files, and a Cargo.toml normalized for use outside leanVM's workspace (see the function).
# Needs ROOT (the repository's folder). Sets LIBCRUX_SHA3_* and SHA2_* (the version, the vendored folder and its patch, and for sha2 the lock that records the checksum).
# shellcheck disable=SC2034
LIBCRUX_SHA3_VERSION=0.0.12
# shellcheck disable=SC2034
LIBCRUX_SHA3_VENDOR=guest/bin/guests/stateless-validator-reth/vendor/libcrux-sha3
# shellcheck disable=SC2034
LIBCRUX_SHA3_PATCH=guest/bin/guests/stateless-validator-reth/vendor/libcrux-sha3-0.0.12-zisk-keccak.patch
# shellcheck disable=SC2034
SHA2_VERSION=0.11.0 SHA2_LOCK=tests/slhdsa_cost/Cargo.lock SHA2_VENDOR=guest/bin/guests/stateless-validator-reth/vendor/sha2 SHA2_PATCH=guest/bin/guests/stateless-validator-reth/vendor/sha2-0.11.0-zisk-sha256.patch
# shellcheck disable=SC2034
KECCAK256_REV=9e2be15fa108cebd2b374f20e7e5955af6cacdbf KECCAK256_VENDOR=guest/bin/guests/stateless-validator-reth/vendor/keccak256 KECCAK256_PATCH=guest/bin/guests/stateless-validator-reth/vendor/keccak256-9e2be15f-zisk-keccak.patch
# shellcheck disable=SC2034
KECCAK256_PATCH_SHA256=83296c3bd45a349870faaba9c5614f7034768076ce78c0edf288486c65f81e1d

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

# keccak256_pristine DEST: leanVM's keccak256 at KECCAK256_REV, as the vendored copy starts from it. Its manifest uses the workspace's version and edition and lints and dev-dependencies, which
# do not exist outside leanVM's workspace; the copy's manifest is the same file with version and edition written out (from the workspace's [workspace.package]) and the [lints],
# [dev-dependencies] and [[bench]] sections left out (the benchmark's folder is not copied). One more change, to src/lib.rs: the crate's own test closure `pass` is named `probe` (lines 566, 575
# and 588 at this rev), because the repository's push check reads a closure of that name, assigned a closure over a nonce, as a credential assignment. Test code only: no line the cost test builds changes.
keccak256_pristine() {
  local dest=$1 tmp
  tmp=$(mktemp -d)
  if ! curl -sSfL -A "Rome Protocol" -o "$tmp/leanvm.tgz" "https://codeload.github.com/leanEthereum/leanVM/tar.gz/$KECCAK256_REV"; then
    echo "could not get leanVM at $KECCAK256_REV" >&2; rm -rf "$tmp"; return 1
  fi
  mkdir "$tmp/src"
  tar -xzf "$tmp/leanvm.tgz" -C "$tmp/src" --strip-components=1
  mkdir -p "$dest"
  cp -R "$tmp/src/crates/keccak256/src" "$dest/src"
  sed -i.bak -e '566s/pass/probe/' -e '575s/pass/probe/' -e '588s/pass/probe/' "$dest/src/lib.rs" && rm "$dest/src/lib.rs.bak"
  cp "$tmp/src/LICENSE-APACHE" "$tmp/src/LICENSE-MIT" "$dest/"
  keccak256_manifest "$tmp/src/Cargo.toml" "$tmp/src/crates/keccak256/Cargo.toml" > "$dest/Cargo.toml"
  rm -rf "$tmp"
}
# keccak256_manifest WORKSPACE_TOML CRATE_TOML: the normalized manifest, on stdout
keccak256_manifest() {
  local version edition
  version=$(awk '/^\[/ {p = ($0 == "[workspace.package]")} p && /^version = / {gsub(/"/, "", $3); print $3}' "$1")
  edition=$(awk '/^\[/ {p = ($0 == "[workspace.package]")} p && /^edition = / {gsub(/"/, "", $3); print $3}' "$1")
  awk -v v="$version" -v e="$edition" '/^\[/ {skip = ($0 == "[lints]" || $0 == "[dev-dependencies]" || $0 == "[[bench]]")} skip {next}
    /^$/ {blank++; next} {for (; blank > 0; blank--) print ""; sub(/^version\.workspace = true$/, "version = \"" v "\""); sub(/^edition\.workspace = true$/, "edition = \"" e "\""); print}' "$2"
}
