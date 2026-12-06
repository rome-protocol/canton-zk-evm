#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
#
# Real folds of real leaves with the fold circuit, on a GPU (fold/SPEC.md section 13), one process at a
# time (`cargo-zisk aggregate`). The measurement on live leaves through the resident worker is
# tests/m2b/run.sh. It needs real BLAKE3 block proofs, the setup prover/fold-setup.sh made, and a GPU. It folds windows of 2, 3 and 8 leaves as a chain and as a
# balanced tree, with the free inputs `zk-fold free-inputs` gives, checks that the circuit refuses
# a leaf of another program and a leaf given another accumulator, and leaves the folds where
# tests/real_fold.rs reads them (run it with ZK_FOLD_REAL=<work>/real-chain and <work>/real-balanced).
#
# Usage: fold/tests/real_fold_make.sh <setup out folder> <leaves folder> <work folder>
#   <setup out folder>  what prover/fold-setup.sh left (its run-1 holds the recurser and its home)
#   <leaves folder>     hashes.txt (the window's block hashes in order, one 64-hex hash a line, at
#                       least 8), leaf-<i>.proof for each (`cargo-zisk prove -o` files of the guest of
#                       PINS under the BLAKE3 key), and foreign.proof, a proof of another program
# Needs cargo-zisk of the release in PINS with a GPU, and cargo.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
fold=$(cd "$here/.." && pwd)
setup=$(cd "${1:?usage: $0 <setup out> <leaves> <work>}" && pwd)
leaves=$(cd "${2:?}" && pwd)
mkdir -p "${3:?}"
work=$(cd "$3" && pwd)
fail() { echo "FAIL: $*" >&2; exit 1; }
pin() { sed -n "s/^$1=//p" "$fold/PINS"; }

run=$setup/run-1
toml=$run/programs/aggregations/ostia_fold.toml
[ -f "$toml" ] || fail "no setup in $setup (prover/fold-setup.sh)"
n_have=$(grep -c . "$leaves/hashes.txt")
[ "$n_have" -ge 8 ] || fail "hashes.txt holds $n_have hashes; 8 are needed"
zkfold() { cargo run -q --locked --manifest-path "$fold/Cargo.toml" --bin zk-fold -- "$@"; }
aggregate() { # aggregate OUT A B FREE_A FREE_B
  (cd "$run/programs" && ZISK_HOME=$run/home ZISK_CACHE_DIR=$run/home/cache cargo-zisk aggregate -g \
    -a "$toml" --proof-a "$2" --proof-b "$3" --free-inputs-a "$4" --free-inputs-b "$5" -o "$1") > "$1.log" 2>&1
}

# operand DIR OPERAND: the proof file of a plan's operand (leaf:<i> or fold:<k>).
operand() { case $2 in leaf:*) echo "$leaves/leaf-${2#leaf:}.proof" ;; fold:*) echo "$1/fold-${2#fold:}.proof" ;; *) fail "operand $2" ;; esac; }

for shape in chain balanced; do
  for n in 2 3 8; do
    d=$work/$shape-$n
    mkdir -p "$d"
    head -n "$n" "$leaves/hashes.txt" > "$d/hashes.txt"
    last=""
    while read -r k a b fa fb; do
      start=$(date +%s%N)
      aggregate "$d/fold-$k.proof" "$(operand "$d" "$a")" "$(operand "$d" "$b")" "$fa" "$fb" ||
        fail "$shape $n: fold $k failed (log $d/fold-$k.proof.log)"
      echo "$shape $n fold $k ($a + $b): $((($(date +%s%N) - start) / 1000000)) ms"
      last=$k
    done < <(zkfold free-inputs "$shape" < "$d/hashes.txt")
    cp "$d/fold-$last.proof" "$work/$shape-window-$n.proof"
  done
done

# What the circuit refuses, with real proofs: a leaf of another program, and leaf 2 given another
# accumulator than the one after leaf 1.
d=$work/refused
mkdir -p "$d"
zero=0,0,0,0
if aggregate "$d/foreign.proof" "$leaves/foreign.proof" "$leaves/leaf-1.proof" "$zero" "$zero"; then
  fail "a leaf of another program was folded"
fi
echo "refused: a leaf of another program"
read -r _ _ _ fa fb < <(zkfold free-inputs chain < <(head -n 2 "$leaves/hashes.txt"))
wrong=$(echo "$fb" | awk -F, '{ $1 = ($1 == 0 ? 1 : $1 - 1); print }' OFS=,)
if aggregate "$d/skip.proof" "$leaves/leaf-1.proof" "$leaves/leaf-2.proof" "$fa" "$wrong"; then
  fail "a leaf given another accumulator was folded"
fi
echo "refused: a leaf given another accumulator"

# The folders tests/real_fold.rs reads, one for each shape: the folds of the first k leaves, the
# keys, leaf 1.
for shape in chain balanced; do
  r=$work/real-$shape
  mkdir -p "$r"
  head -n 8 "$leaves/hashes.txt" > "$r/hashes.txt"
  for n in 2 3 8; do cp "$work/$shape-window-$n.proof" "$r/fold-$n.proof"; done
  cp "$leaves/leaf-1.proof" "$r/leaf-1.proof"
  printf 'programVK=%s\nrootC=%s\nfoldRoot=%s\n' "$(pin FOLD_PROGRAM_VK)" "$(pin FOLD_LEAF_ROOT_C)" "$(pin FOLD_ROOT)" > "$r/keys.txt"
  echo "real folds in $r: run ZK_FOLD_REAL=$r cargo test --manifest-path $fold/Cargo.toml --test real_fold -- --ignored"
done
