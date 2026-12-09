#!/usr/bin/env bash
# Builds the prover input for one block, in the guest's own layout, with the guest crate's own types.
#
# Usage: make-input.sh <block> <witness.json> <genesis.json> <out.bin>
#
# Builds the small tool in prover/make-input against the guest crate by path (needs Rust; the first build takes a few minutes), and runs it. Its lock
# file starts as a copy of the guest's, so that every dependency the two share has the guest's version. See prover/make-input/src/main.rs for what the
# files are; <block> is the reply of debug_getRawBlock (the only way to read a block that holds a type 0x06 transaction) or, for a block of types 0 to 4,
# a reply of eth_getBlockByNumber.
set -euo pipefail
# shellcheck disable=SC1091
. "$(dirname "$0")/common.sh"

TOOL=$ROOT/prover/make-input

# The builder reads the exit code: 1 is the tool's own refusal of a block (a verdict on the block); anything else, this script's 70 included, is a tool that
# could not work (no toolchain, no network, a build error), and the builder blames no transaction for it. Each setup step ends the script with 70 if it fails.
setup() { "$@" || { echo "make-input.sh: setup failed: $*" >&2; exit 70; }; }
[ -f "$TOOL/Cargo.lock" ] || setup cp "$ROOT/guest/bin/guests/stateless-validator-reth/Cargo.lock" "$TOOL/Cargo.lock"

setup command -v cargo > /dev/null
setup cargo build --release --quiet --manifest-path "$TOOL/Cargo.toml"
[ -x "$TOOL/target/release/cze-make-input" ] || { echo "make-input.sh: setup failed: the tool was not built" >&2; exit 70; }
"$TOOL/target/release/cze-make-input" "$@"
