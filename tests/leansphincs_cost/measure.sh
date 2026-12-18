#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
# What one leanSPHINCS (160-bit) claim check costs in ZisK's emulator, with leanVM's Keccak-f on the accelerator (the routing that ships: guest/bin/guests/stateless-validator-reth/vendor/keccak256).
# Needs ZisK (prover/install.sh) and the Rust of the repository; not run by CI, the build machine runs it. Builds guest/ (its manifest patches keccak256), then runs every vector of
# guest/leansphincs/tests/data at n = 0 and n = 1 and writes data/runs.csv (vector,expect,n,got,units,keccakf). Then run tests/leansphincs_cost/check.py.
# It refuses an emulator other than PINS's ZISK_COMMIT: the cost units, and the band check.py holds them to, are that emulator's.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
ZISK_DIR=${ZISK_DIR:-$HOME/.zisk}
EMU=${CZE_ZISKEMU:-$ZISK_DIR/bin/ziskemu}
OUT=${LSC_OUT:-$(mktemp -d)}; mkdir -p "$OUT"
export PATH=$ZISK_DIR/bin:$HOME/.cargo/bin:$PATH
ELF=$HERE/guest/target/elf/riscv64ima-zisk-zkvm-elf/release/leansphincs-cost-guest
CSV=$HERE/data/runs.csv
fail() { echo "FAIL: $*" >&2; exit 1; }
echo "work folder: $OUT"

commit=$(sed -n 's/^ZISK_COMMIT=//p' "$ROOT/PINS")
[ -n "$commit" ] || fail "no ZISK_COMMIT in PINS"
"$EMU" --version | grep -q "(${commit:0:7} " || fail "$EMU is not the emulator of PINS's ZISK_COMMIT ${commit:0:7}: $("$EMU" --version)"

python3 -I "$HERE/check.py" vectors "$OUT/vectors"
cp "$HERE/guest/Cargo.lock" "$OUT/Cargo.lock.before"
( cd "$HERE/guest" && cargo-zisk build --release > "$OUT/build.log" 2>&1 ) || { tail -n 40 "$OUT/build.log" >&2; fail "the guest did not build"; }
cmp "$OUT/Cargo.lock.before" "$HERE/guest/Cargo.lock" || fail "the build changed guest/Cargo.lock (cargo-zisk takes no --locked)"
[ -f "$ELF" ] || fail "no ELF at $ELF"

echo "vector,expect,n,got,units,keccakf" > "$CSV"
while IFS=$'\t' read -r name expect; do
  for n in 0 1; do
    "$EMU" -e "$ELF" -i "$OUT/vectors/$name.n$n.in" -o "$OUT/out.bin" -X > "$OUT/report.txt" 2>&1 || { tail -n 20 "$OUT/report.txt" >&2; fail "the emulator stopped on $name n=$n"; }
    got=$(od -An -tu4 -N4 "$OUT/out.bin" | tr -d ' ')
    awk -v row="$name,$expect,$n,$got" '$1 == "TOTAL" { gsub(/,/, "", $2); t = $2 } tolower($0) ~ /^op +keccak/ { gsub(/,/, "", $3); c = $3 } END { print row "," t "," c + 0 }' "$OUT/report.txt" >> "$CSV"
  done
done < "$OUT/vectors/vectors.tsv"
echo "measure: ok; now run tests/leansphincs_cost/check.py"
