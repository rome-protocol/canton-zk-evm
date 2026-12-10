#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
# Proves every block of a differential run (OUT/prove/, made by `diff.py check`) with the running prover, one after the other, and records each block's proof time.
#
#   tests/frames/differential/prove.sh OUT [FIRST_LINE]
#
# The prover lock. A prover that also serves a live chain is shared through one flock file, the builder's --prover-lock (builder/provers.py ProverLock), and a flock excludes only processes of ONE machine:
# so this script runs on the machine where the builder runs (the chain host), with OSTIA_PROVER_LOCK (or CZE_PROVER_LOCK) naming the builder's lock file, an absolute path of a file that already exists
# (flock makes a missing file, so a wrong path or machine would pass without a word: the script refuses it), and ZISK_COORDINATOR_URL naming the prover's coordinator. Before each block the script waits for
# <lock>.want to be free (a live proof that waits for the lock holds it, and the checkpointer starts no fold while it is held: the same rule), then makes the block's proof while it holds the lock, one block at a
# time, so a live proof waits for the block in hand at most, and the next one is the live proof. The wait for each of the two is OSTIA_PROVER_LOCK_WAIT seconds (default 3600). With no lock named the
# script refuses to start; OSTIA_PROVER_LOCK_NONE=1 says the prover is idle and serves nothing else.
# If OUT/prove/inputs.sha256 exists (tests/frames/differential/pack-prove.sh writes it), every input and the ELF are checked against it before the first proof, and so is the file against inputs.sha256.sha256.
#
# Needs, on the machine it runs on, what prover/prove-one.sh needs: this checkout (PINS), ZisK's client `cargo-zisk` (prover/install.sh with the key family of the prover, which `cargo-zisk verify` reads;
# for CZE_PROOF_KIND=stark no PLONK key, Node or snarkjs), and a coordinator it can reach (ZISK_COORDINATOR_URL; the default is one on the same machine, which a chain host has not). The prover itself (a
# coordinator and a GPU worker: prover/start.sh) is started already, and this script starts nothing and creates no machine. The guest ELF is the one the run was made for (OUT/guest.elf); its SHA-256 must
# be the one the run recorded. CZE_PROOF_KIND (plonk by default, or stark) is prove-one.sh's: a TestNet prover with no PLONK key needs CZE_PROOF_KIND=stark. A block whose proof fails stops the run, with the block named; FIRST_LINE continues from a line of index.tsv.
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
LOCK=${OSTIA_PROVER_LOCK:-${CZE_PROVER_LOCK:-}}
if [ -n "$LOCK" ]; then
  case $LOCK in *[[:space:]]*) echo "FAIL: OSTIA_PROVER_LOCK must be one path with no spaces, not '$LOCK'" >&2; exit 1 ;; /*) ;; *) echo "FAIL: OSTIA_PROVER_LOCK must be an absolute path, not '$LOCK'" >&2; exit 1 ;; esac
  [ -f "$LOCK" ] || { echo "FAIL: the prover lock file $LOCK does not exist on this machine: run this on the machine of the builder whose --prover-lock it is (flock would make a missing file, and exclude nothing)" >&2; exit 1; }
elif [ "${OSTIA_PROVER_LOCK_NONE:-0}" != 1 ]; then
  echo "FAIL: no prover lock named: set OSTIA_PROVER_LOCK to the lock file of the prover (OSTIA_PROVER_LOCK_NONE=1 if the prover is idle)" >&2; exit 1
fi
command -v flock > /dev/null || [ -z "$LOCK" ] || { echo "FAIL: flock is not installed" >&2; exit 1; }
if [ -s "$OUT/prove/inputs.sha256" ]; then
  [ -s "$OUT/prove/inputs.sha256.sha256" ] || { echo "FAIL: no $OUT/prove/inputs.sha256.sha256" >&2; exit 1; }
  [ "$(sha256sum "$OUT/prove/inputs.sha256" | cut -d' ' -f1)" = "$(tr -d '[:space:]' < "$OUT/prove/inputs.sha256.sha256")" ] || { echo "FAIL: inputs.sha256 is not the file whose hash was recorded" >&2; exit 1; }
  (cd "$OUT" && sha256sum --quiet -c prove/inputs.sha256) || { echo "FAIL: an input or the ELF is not the file in inputs.sha256" >&2; exit 1; }
  while IFS=$'\t' read -r file _; do
    grep -q " prove/$file\$" "$OUT/prove/inputs.sha256" || { echo "FAIL: $file is in index.tsv but not in inputs.sha256" >&2; exit 1; }
  done < "$INDEX"
  echo "inputs checked against inputs.sha256"
fi
n=0
while IFS=$'\t' read -r file number hash class; do
  n=$((n + 1))
  [ "$n" -ge "$FIRST" ] || continue
  started=$(date +%s)
  rc=0
  : > "$OUT/prove/$file.log"
  if [ -n "$LOCK" ]; then
    # a live proof that waits holds <lock>.want: let it have the lock before this block takes it
    flock -w "${OSTIA_PROVER_LOCK_WAIT:-3600}" -E 75 "$LOCK.want" true > "$OUT/prove/$file.log" 2>&1 || rc=$?
    if [ "$rc" = 0 ]; then
      flock -w "${OSTIA_PROVER_LOCK_WAIT:-3600}" -E 75 "$LOCK" "$ROOT/prover/prove-one.sh" "$OUT/prove/$file" "$OUT/prove/proofs/$file" > "$OUT/prove/$file.log" 2>&1 || rc=$?
    fi
  else
    "$ROOT/prover/prove-one.sh" "$OUT/prove/$file" "$OUT/prove/proofs/$file" > "$OUT/prove/$file.log" 2>&1 || rc=$?
  fi
  printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$file" "$number" "$hash" "$class" "$(( $(date +%s) - started ))" "$rc" >> "$OUT/prove/results.tsv"
  if [ "$rc" != 0 ]; then
    tail -n 20 "$OUT/prove/$file.log" >&2
    echo "FAIL: the proof of line $n ($file, block $number, $class) failed with $rc: continue with prove.sh $OUT $n" >&2
    exit "$rc"
  fi
  echo "line $n: $file proven in $(( $(date +%s) - started )) s"
done < "$INDEX"
echo "all blocks of $INDEX proven: $OUT/prove/results.tsv"
