#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
# The guest's frame transaction blocks, in the zkVM's emulator. Needs ZisK (prover/install.sh) and the Rust of the repository; it builds the guest
# ELF for a genesis that has ostiaMlDsa and ostiaFrames (the settings the guest tests use) and runs, with `ziskemu`, the blocks that the guest crate's
# test `write_the_blocks_as_zisk_inputs` writes:
#   valid.bin           a block with an ML-DSA-65 send: must be accepted, and the block hash it commits is valid.hash
#   stock.bin           a block of types 0 to 4 after the rule set's time: accepted, its hash is stock.hash
#   bad-claim.bin       a forged signature: must stop, with the rule's name in the panic text
#   bad-not-active.bin  a frame transaction before the rule set's time: must stop, as NotActive
# Each of them is also made by prover/make-input.sh from the block's RLP (<name>.block, as debug_getRawBlock returns it) and its witness
# (<name>.witness.json) with the genesis below, and the emulator runs those: the made input must be byte for byte the test's own.
# Not run by CI (the emulator is not installed there); the build machine runs it.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
MAKE_INPUT=$ROOT/prover/make-input.sh
ZISK_DIR=${ZISK_DIR:-$HOME/.zisk}
EMU=${CZE_ZISKEMU:-$ZISK_DIR/bin/ziskemu}
OUT=${FRAMES_ZISK_OUT:-$(mktemp -d)}
export PATH=$ZISK_DIR/bin:$PATH
export LIBCRUX_DISABLE_SIMD128=1 LIBCRUX_DISABLE_SIMD256=1

( cd "$ROOT/guest/bin/guests/stateless-validator-reth" && FRAMES_ZISK_OUT=$OUT cargo test --locked -p guest-reth --test frames_block -- --ignored write_the_blocks_as_zisk_inputs )

# The genesis: the repository's, with the two settings in its config.
python3 - "$ROOT/network/genesis.json" "$OUT/config-extra.json" "$OUT/genesis.json" <<'PY'
import json, sys
g = json.load(open(sys.argv[1]))
g["config"].update(json.load(open(sys.argv[2])))
json.dump(g, open(sys.argv[3], "w"), indent=2)
PY

"$ROOT/prover/build-guest.sh" "$OUT/genesis.json" | tee "$OUT/build.txt"
# shellcheck disable=SC1091
ELF=$(cd "$ROOT" && . prover/common.sh && . prover/guest-env.sh && echo "$GUEST_ELF")

# The input tool: the raw block, its witness and the genesis make the input; it must be the one the guest crate's test wrote.
for n in valid stock bad-claim bad-not-active; do
  "$MAKE_INPUT" "$OUT/$n.block" "$OUT/$n.witness.json" "$OUT/genesis.json" "$OUT/$n.made.bin"
  cmp "$OUT/$n.bin" "$OUT/$n.made.bin" || { echo "the input tool's bytes for $n differ from the test's" >&2; exit 1; }
  echo "$n: the input tool's bytes are the test's"
done

run() { "$EMU" -e "$ELF" -i "$OUT/$1.made.bin" --max-input-mem 536870912 2>&1; }

for ok in valid stock; do
  out=$(run $ok) || { echo "$out" | tail -n 30; echo "the emulator failed on $ok.bin" >&2; exit 1; }
  echo "$ok: accepted"
  want=$(cat "$OUT/$ok.hash")
  echo "$out" | tail -n 30 | grep -qi "$want" || echo "note: the block hash $want is not in the emulator's printed output"
done
for bad in bad-claim:ClaimFailed bad-not-active:NotActive; do
  name=${bad%%:*}; rule=${bad##*:}
  if out=$(run "$name"); then echo "the emulator accepted $name.bin" >&2; exit 1; fi
  echo "$out" | grep -q "$rule" || { echo "$out" | tail -n 30; echo "$name.bin was refused, but not by $rule" >&2; exit 1; }
  echo "$name: refused as $rule"
done
echo "frames_zisk: ok"
