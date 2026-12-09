#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
# Proves every block of a differential run (OUT/prove/, made by `diff.py check`) with the running prover, one after the other, and records each block's proof time.
#
#   tests/frames/differential/prove.sh OUT [FIRST_LINE]
#
# Needs a machine with the prover installed and started (prover/install.sh, prover/start.sh: a coordinator and a GPU worker), and ZISK_COORDINATOR_URL if the coordinator is not on
# this machine. It starts nothing and creates no machine. The guest ELF is the one the run was made for (OUT/guest.elf); its SHA-256 must be the one the run recorded.
# CZE_PROOF_KIND (plonk by default, or stark) is prove-one.sh's. A block whose proof fails stops the run, with the block named; FIRST_LINE continues from a line of index.tsv.
# Writes OUT/prove/results.tsv: the file, the block number, the block hash, the class, the seconds and the exit code of each proof.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
OUT=$(cd "${1:?usage: prove.sh OUT [FIRST_LINE]}" && pwd)
FIRST=${2:-1}
INDEX=$OUT/prove/index.tsv
[ -s "$INDEX" ] || { echo "FAIL: no $INDEX: run diff.py check first" >&2; exit 1; }
[ -s "$OUT/guest.elf" ] || { echo "FAIL: no $OUT/guest.elf" >&2; exit 1; }
want=$(tr -d '[:space:]' < "$OUT/prove/ELF.sha256")
have=$(sha256sum "$OUT/guest.elf" | cut -d' ' -f1)
[ "$want" = "$have" ] || { echo "FAIL: guest.elf is not the ELF the run was made for ($have, expected $want)" >&2; exit 1; }
export CZE_GUEST_ELF=$OUT/guest.elf
n=0
while IFS=$'\t' read -r file number hash class; do
  n=$((n + 1))
  [ "$n" -ge "$FIRST" ] || continue
  started=$(date +%s)
  rc=0
  "$ROOT/prover/prove-one.sh" "$OUT/prove/$file" "$OUT/prove/proofs/$file" > "$OUT/prove/$file.log" 2>&1 || rc=$?
  printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$file" "$number" "$hash" "$class" "$(( $(date +%s) - started ))" "$rc" >> "$OUT/prove/results.tsv"
  if [ "$rc" != 0 ]; then
    tail -n 20 "$OUT/prove/$file.log" >&2
    echo "FAIL: the proof of line $n ($file, block $number, $class) failed with $rc: continue with prove.sh $OUT $n" >&2
    exit "$rc"
  fi
  echo "line $n: $file proven in $(( $(date +%s) - started )) s"
done < "$INDEX"
echo "all blocks of $INDEX proven: $OUT/prove/results.tsv"
