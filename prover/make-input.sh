#!/usr/bin/env bash
# Builds the prover input for one block, with zisk-eth-client's own input code.
#
# Usage: make-input.sh <block.json> <witness.json> <genesis.json> <out.bin>
#
# Clones zisk-eth-client at the commit in PINS into state/zisk-eth-client, builds the small tool
# in prover/make-input against it (needs Rust; the first build takes a few minutes), and runs it.
# See prover/make-input/src/main.rs for what the files are.
set -euo pipefail
# shellcheck disable=SC1091
. "$(dirname "$0")/common.sh"

CHECKOUT=$ROOT/state/zisk-eth-client
TOOL=$ROOT/prover/make-input

# The builder reads the exit code: 1 is the tool's own refusal of a block (a verdict on the block); anything else, this script's 70 included, is a tool that
# could not work (no toolchain, no network, a build error), and the builder blames no transaction for it. Each setup step ends the script with 70 if it fails.
setup() { "$@" || { echo "make-input.sh: setup failed: $*" >&2; exit 70; }; }
if [ ! -d "$CHECKOUT/.git" ]; then
  setup git clone --quiet https://github.com/0xPolygonHermez/zisk-eth-client "$CHECKOUT"
fi
setup git -C "$CHECKOUT" checkout --quiet "$ZISK_ETH_CLIENT_COMMIT"
[ -f "$TOOL/Cargo.lock" ] || setup cp "$CHECKOUT/Cargo.lock" "$TOOL/Cargo.lock"

setup command -v cargo > /dev/null
setup cargo build --release --quiet --manifest-path "$TOOL/Cargo.toml"
[ -x "$TOOL/target/release/cze-make-input" ] || { echo "make-input.sh: setup failed: the tool was not built" >&2; exit 70; }
"$TOOL/target/release/cze-make-input" "$@"
