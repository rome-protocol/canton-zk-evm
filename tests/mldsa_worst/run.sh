#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
# The worst-case search of the ML-DSA prices (README.md): cases, the directed search, the emulator, the tables. Needs ZisK (prover/install.sh), the Rust of the repository and the
# routed build of the check that tests/keccak_route_zisk.sh leaves in its work folder.
#
#   tests/mldsa_worst/run.sh KR_OUT WORKDIR [KEYS] [DIRECTED_SECONDS] [WORKERS]
#
# KR_OUT is the work folder of `tests/keccak_route_zisk.sh --measure` (KR_OUT=... in its environment). KEYS is the number of random keys per level (default 2500), the directed
# search runs for DIRECTED_SECONDS on each level and each of the two inputs (default 540 and 240) and WORKERS emulator runs go at once (default 14).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
kr=${1:?usage: run.sh KR_OUT WORKDIR [KEYS] [DIRECTED_SECONDS] [WORKERS]}
work=${2:?usage: run.sh KR_OUT WORKDIR [KEYS] [DIRECTED_SECONDS] [WORKERS]}
keys=${3:-2500}
secs=${4:-540}
workers=${5:-14}
export PATH=${ZISK_DIR:-$HOME/.zisk}/bin:$HOME/.cargo/bin:$PATH
elf=$kr/routed/guest/keccak-route/target/elf/riscv64ima-zisk-zkvm-elf/release/keccak-route-guest
[ -f "$elf" ] || { echo "no routed build at $elf (run tests/keccak_route_zisk.sh --measure with KR_OUT=$kr)" >&2; exit 1; }
mkdir -p "$work"
( cd "$here/gen" && cargo build --release --locked --target-dir "$work/gen-target" )
( cd "$here/directed" && cargo build --release --locked --target-dir "$work/directed-target" )
gen=$work/gen-target/release
directed=$work/directed-target/release/mldsa-worst-directed
# 1. keys, signatures and the invalid forms of them: 300 keys with the length list, 80 with invalid forms, 6 with 300 more signatures each
"$gen/mldsa-worst-gen" "$work/cases-keys.bin" 20261211 "$keys" 0 0 6 300
"$gen/mldsa-worst-gen" "$work/cases-forms.bin" 20261210 300 30 80
python3 "$here/search.py" "$work/cases-keys.bin" "$elf" "$work/keys.csv" "$workers"
python3 "$here/search.py" "$work/cases-forms.bin" "$elf" "$work/forms.csv" "$workers"
# 2. the directed search: the key seeds and the challenges that make the check do the most work, counted natively
mkdir -p "$work/directed"
threads=$(nproc)
for level in 44 65 87; do
  for input in rho ctilde; do
    s=$(date +%s)
    "$directed" "$input" "$level" 1048576 "$threads" 1 5 > /dev/null 2>&1
    rate=$(( 1048576 / ( $(date +%s) - s + 1 ) ))
    n=$(( rate * secs / threads * threads ))
    [ "$input" = ctilde ] && n=$(( n / 2 ))
    "$directed" "$input" "$level" "$n" "$threads" 20261210 40 > "$work/directed/$input$level.txt" 2> "$work/directed/$input$level.hist"
  done
done
"$gen/mldsa-worst-gen-directed" "$work/cases-directed.bin" 20261212 "$work/directed" 200
python3 "$here/search.py" "$work/cases-directed.bin" "$elf" "$work/directed.csv" "$workers"
# 3. the tables
python3 "$here/analyze.py" "$work/keys.csv" "$work/forms.csv" "$work/directed.csv"
python3 "$here/analyze_directed.py" "$work/directed.csv"
# 4. the tail allowance: the exact distributions of the two scores taken to 2^40 tries, the histograms of the directed search as their check
python3 "$here/tail.py" "$work/directed"
