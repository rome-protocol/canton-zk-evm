#!/usr/bin/env bash
# Installs ZisK's CPU build with no proving key, for a machine that builds the guest ELF and runs the emulator and proves nothing (tests/demo_mldsa_switch.sh in
# CI). Every file is the one prover/install.sh uses, checked against its SHA-256 in PINS before it is used; the only difference is --nokey, so none of the
# multi-gigabyte keys is downloaded. After it, ZISK_DIR (default ~/.zisk) holds cargo-zisk, ziskemu and the pinned Rust toolchain.
set -euo pipefail
# shellcheck disable=SC1091
. "$(dirname "$0")/../prover/common.sh"
# shellcheck disable=SC1091
. "$ROOT/prover/zisk-artifacts.sh"

if [ "${CZE_ZISK_APT:-1}" = 1 ]; then
  sudo apt-get update -y
  sudo DEBIAN_FRONTEND=noninteractive apt-get install -y xz-utils jq curl build-essential \
    libomp-dev libgmp-dev nlohmann-json3-dev protobuf-compiler uuid-dev libgrpc++-dev libsecp256k1-dev \
    libsodium-dev libpqxx-dev nasm libopenmpi-dev openmpi-bin openmpi-common libclang-dev clang \
    gcc-riscv64-unknown-elf git pkg-config libssl-dev
fi

ART=${ZISK_ARTIFACTS_DIR:-$(mktemp -d)}
mkdir -p "$ART"
ART=$(cd "$ART" && pwd)
TMP=$(mktemp -d); trap 'rm -rf "$TMP"' EXIT
zisk_fetch_checked "https://raw.githubusercontent.com/0xPolygonHermez/zisk/v${ZISK_VERSION}/ziskup/ziskup" "$ART/ziskup" "$ZISKUP_SHA256"
zisk_fetch_checked "https://github.com/0xPolygonHermez/rust/releases/download/${ZISK_TOOLCHAIN}/rust-toolchain-x86_64-unknown-linux-gnu.tar.gz" \
  "$ART/rust-toolchain-x86_64-unknown-linux-gnu.tar.gz" "$ZISK_TOOLCHAIN_SHA256"
export ZISK_TOOLCHAIN_SOURCE_DIR=$ART
zisk_fetch_checked "https://github.com/0xPolygonHermez/zisk/releases/download/v$ZISK_VERSION/cargo_zisk_linux_amd64.tar.gz" "$ART/cargo_zisk_linux_amd64.tar.gz" "$ZISK_RELEASE_SHA256"
zisk_local_installer "$ART/ziskup" "$TMP/ziskup-local" "$ART"
( cd "$TMP" && bash "$TMP/ziskup-local" -v "$ZISK_VERSION" --nokey --cpu -y )
[ -x "$ZISK_DIR/bin/ziskemu" ] || fail "ziskemu is not at $ZISK_DIR/bin after the install"
[ -x "$ZISK_DIR/bin/cargo-zisk" ] || fail "cargo-zisk is not at $ZISK_DIR/bin after the install"
echo "ZisK $ZISK_VERSION (CPU, no key) is in $ZISK_DIR"
