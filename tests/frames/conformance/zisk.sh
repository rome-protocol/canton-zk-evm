#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
# The replay of the conformance cases in the zkVM's emulator. Needs ZisK (prover/install.sh) and the Rust of the repository.
#
#   tests/frames/conformance/zisk.sh [OUT]
#
# The guest's replay (`frames_conformance`) writes each case as an input of the guest's ELF into OUT (`FRAMES_ZISK_OUT`): the block, the chain
# config and the witness, and `index.tsv` with what each must give. The folders replayed are this repository's own (the sample, the adapter
# vectors, the invalid blocks) or `FRAMES_FIXTURES`. The ELF is built for the chain config of the cases (one for each chain id and first rule set
# time: the program refuses any other config), and each case runs in `ziskemu`:
#
#   a valid block   exits 0 and writes a 256-byte output that starts with the block hash (as a byte string: its length 0x20 first)
#   a refused block exits 1, prints `ExecutionFailed { reason: Trap` and the rule it is refused for, and writes no output
#
# Not run by CI (the emulator is not installed there); the build machine runs it. `ZISK_REUSE=1` keeps the ELFs a previous run built in OUT.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../../.." && pwd)
ZISK_DIR=${ZISK_DIR:-$HOME/.zisk}
EMU=${CZE_ZISKEMU:-$ZISK_DIR/bin/ziskemu}
OUT=${1:-${FRAMES_ZISK_OUT:-$(mktemp -d)}}
export PATH=$ZISK_DIR/bin:$HOME/.cargo/bin:$PATH
export LIBCRUX_DISABLE_SIMD128=1 LIBCRUX_DISABLE_SIMD256=1
mkdir -p "$OUT"
rm -f "$OUT"/index.tsv "$OUT"/n*.bin

echo "writing the inputs into $OUT"
( cd "$ROOT/guest/bin/guests/stateless-validator-reth" \
  && FRAMES_ZISK_OUT=$OUT cargo test --locked -p guest-reth --test frames_conformance the_fixtures_replay_in_the_guest -- --nocapture 2>&1 | tail -n 3 )
[ -s "$OUT/index.tsv" ] || { echo "no input was written" >&2; exit 1; }

# One ELF for each chain config of the cases: the genesis is the repository's, with that config.
while read -r cfg; do
  elf="$OUT/$cfg.elf"
  if [ "${ZISK_REUSE:-}" = 1 ] && [ -s "$elf" ]; then continue; fi
  python3 - "$ROOT/network/genesis.json" "$OUT/$cfg.config.json" "$OUT/$cfg.genesis.json" <<'PY'
import json, sys
g = json.load(open(sys.argv[1]))
g["config"] = json.load(open(sys.argv[2]))
json.dump(g, open(sys.argv[3], "w"), indent=2)
PY
  echo "building the guest for $cfg"
  "$ROOT/prover/build-guest.sh" "$OUT/$cfg.genesis.json" > "$OUT/$cfg.build.txt" < /dev/null
  # shellcheck disable=SC1091
  built=$(cd "$ROOT" && . prover/common.sh && . prover/guest-env.sh && echo "$GUEST_ELF")
  cp "$built" "$elf"
done < <(cut -f2 "$OUT/index.tsv" | sort -u)

ok=0; bad=0
while IFS=$'\t' read -r name cfg expect id; do
  rm -f "$OUT/$name.out"
  set +e
  text=$(timeout 600 "$EMU" -e "$OUT/$cfg.elf" -i "$OUT/$name.bin" -o "$OUT/$name.out" --max-input-mem 536870912 2>&1 < /dev/null)
  rc=$?
  set -e
  kind=${expect%% *}; want=${expect#* }
  why=""
  if [ "$kind" = accept ]; then
    [ $rc -eq 0 ] || why="exit $rc, not 0"
    if [ -z "$why" ]; then
      [ "$(wc -c < "$OUT/$name.out" | tr -d ' ')" = 256 ] || why="the output is not 256 bytes"
    fi
    if [ -z "$why" ]; then
      # The commit is the hash as a length-prefixed byte string: 0x20, then the 32 bytes of the hash.
      got=$(head -c 33 "$OUT/$name.out" | od -An -tx1 | tr -d ' \n')
      [ "$got" = "20$want" ] || why="the output starts with $got, not 20 and the block hash $want"
    fi
  else
    [ $rc -eq 1 ] || why="exit $rc, not 1"
    [ -z "$why" ] && ! echo "$text" | grep -q "ExecutionFailed { reason: Trap" && why="the emulator did not end in a trap"
    [ -z "$why" ] && [ -e "$OUT/$name.out" ] && why="a refused block wrote an output"
    # The panic names the rule: one of the names the case allows.
    pat="invalid transaction \(0x[0-9a-f]+\): ($want)\b"
    case $want in *BlobGasUsedDiff*) pat="$pat|BlobGasUsedDiff" ;; esac
    case $want in *SenderNotEoa*) pat="$pat|invalid transaction \(0x[0-9a-f]+\): reject transactions from senders with deployed code" ;; esac
    [ -z "$why" ] && ! echo "$text" | grep -Eq "$pat" && why="refused, but not for $want"
  fi
  if [ -n "$why" ]; then
    echo "FAIL $name ($id): $why"; echo "$text" | tail -n 5; bad=$((bad+1))
  else
    ok=$((ok+1))
  fi
done < "$OUT/index.tsv"
echo "zisk: $ok cases as expected, $bad not"
[ "$bad" -eq 0 ] && [ "$ok" -gt 0 ]
