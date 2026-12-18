#!/usr/bin/env bash
# Writes the seed corpus of the verify target from tests/data: each vector's key, message and signature one after the other (the known answer's message is derived, m[i] = 7i + 3).
# Usage: fuzz/seed.sh <corpus folder>. Needs awk and xxd.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
DATA=$HERE/../tests/data
OUT=${1:?usage: seed.sh <corpus folder>}
mkdir -p "$OUT"
n=0
message=$(awk 'BEGIN { for (i = 0; i < 40; i++) printf "%02x", (7 * i + 3) % 256 }')
{
  printf '%s %s %s\n' "$(sed -n 1p "$DATA/known_answer.hex")" "$message" "$(sed -n 2p "$DATA/known_answer.hex")"
  awk '{ print $2, $3, $4 }' "$DATA/known_answer_rejects.hex"
  awk '!/^#/ { print $3, $4, $5 }' "$DATA/reference.hex"
} | while read -r key msg sig; do
  printf '%s%s%s' "$key" "$msg" "$sig" | xxd -r -p > "$OUT/vector-$n"
  n=$((n + 1))
done
echo "$(find "$OUT" -name 'vector-*' | wc -l | tr -d ' ') seeds in $OUT"
