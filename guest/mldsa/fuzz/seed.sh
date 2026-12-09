#!/usr/bin/env bash
# Writes the seed corpus of the verify target from vectors/mldsa.json: each vector's input, behind the byte that picks its parameter set.
# Usage: fuzz/seed.sh <corpus folder>. Needs jq and xxd.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
OUT=${1:?usage: seed.sh <corpus folder>}
mkdir -p "$OUT"
jq -r '.vectors[] | "\(.addr) \(.input)"' "$HERE/../vectors/mldsa.json" | {
  n=0
  while read -r addr input; do
    case $addr in 0x12) pick=00 ;; 0x13) pick=01 ;; *) pick=02 ;; esac
    printf '%s%s' "$pick" "$input" | xxd -r -p > "$OUT/vector-$n"
    n=$((n + 1))
  done
  echo "$n seeds in $OUT"
}
