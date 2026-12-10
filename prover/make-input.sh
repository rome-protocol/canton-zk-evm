#!/usr/bin/env bash
# Builds the prover input for one block, in the guest's own layout, with the guest crate's own types.
#
# Usage: make-input.sh <block> <witness.json> <genesis.json> <out.bin> [<slices-prefix>]
#   With a prefix the guest's two stdin slices are also written, as <prefix>.public and <prefix>.witness (the native run of the guest reads them).
#
# Builds the small tool in prover/make-input against the guest crate by path (needs Rust; the first build takes a few minutes), and runs it. The tool's
# lock file is tracked and the build is `cargo build --locked`: the versions it is built with come from that file, never from the machine's history or
# the day of the build. check-make-input-lock.sh runs first and stops the script if the lock no longer follows the guest's lock and PINS (a package
# both have is at the guest's version, apart from the few the ZisK SDK's own tree moves, and zisk-sdk is the ZISK_VERSION of PINS). See
# prover/make-input/src/main.rs for what the files are; <block> is the reply of debug_getRawBlock (the only way to read a block that holds a type 0x06 transaction) or, for a block of types 0 to 4,
# a reply of eth_getBlockByNumber.
set -euo pipefail
# shellcheck disable=SC1091
. "$(dirname "$0")/common.sh"

TOOL=$ROOT/prover/make-input

# The builder reads the exit code: 1 is the tool's own refusal of a block (a verdict on the block); anything else, this script's 70 included, is a tool that
# could not work (no toolchain, no network, a build error), and the builder blames no transaction for it. Each setup step ends the script with 70 if it fails.
setup() { "$@" || { echo "make-input.sh: setup failed: $*" >&2; exit 70; }; }
setup "$ROOT/prover/check-make-input-lock.sh"

setup command -v cargo > /dev/null
setup cargo build --release --locked --quiet --manifest-path "$TOOL/Cargo.toml"
[ -x "$TOOL/target/release/cze-make-input" ] || { echo "make-input.sh: setup failed: the tool was not built" >&2; exit 70; }
"$TOOL/target/release/cze-make-input" "$@"
