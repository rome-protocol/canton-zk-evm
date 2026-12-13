#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
# What one SLH-DSA-SHA2 check costs in ZisK's emulator, for fips205 and for slh-dsa, with SHA-256 on the accelerator. Needs ZisK (prover/install.sh) and the Rust of the
# repository; not run by CI, the build machine runs it. Then run tests/slhdsa_cost/fit.py. Each crate's program is built from a copy of this folder, with the crate's sha2
# (crates.io, at the checksum of Cargo.lock) patched by patch/sha2-<version>-sha256f.patch, the routing that ships. Every input of data/inputs (made again by inputs.rs when
# missing, and checked against data/inputs.sha256) runs at n = 0 and n = 1 in both crates' modes; mode 2 (the accelerator 1,000 times) runs at n = 0 and n = 1; one input
# runs twice. data/runs.csv gets set,mode,n,msg_len,input,units,sha256f. If slh-dsa does not build, modes 0 and 2 still run.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
ZISK_DIR=${ZISK_DIR:-$HOME/.zisk}
EMU=${CZE_ZISKEMU:-$ZISK_DIR/bin/ziskemu}
OUT=${SC_OUT:-$(mktemp -d)}; mkdir -p "$OUT"
export PATH=$ZISK_DIR/bin:$HOME/.cargo/bin:$PATH
ELF=guest/target/elf/riscv64ima-zisk-zkvm-elf/release/slhdsa-cost-guest
CSV=$HERE/data/runs.csv
fail() { echo "FAIL: $*" >&2; exit 1; }
echo "work folder: $OUT"

if [ ! -d "$HERE/data/inputs" ]; then
  cp "$HERE/data/inputs.sha256" "$OUT/inputs.want"
  ( cd "$HERE" && CARGO_TARGET_DIR=$OUT/inputs-target cargo run -q --release --bin inputs )
  cmp "$OUT/inputs.want" "$HERE/data/inputs.sha256" || fail "inputs.rs made other inputs than data/inputs.sha256 lists"
fi
( cd "$HERE/data" && sha256sum -c --quiet inputs.sha256 ) || fail "data/inputs is not what data/inputs.sha256 lists"

# pristine CRATE VERSION DEST: the crates.io file, at the checksum that Cargo.lock records for it, unpacked into DEST
pristine() {
  local want
  want=$(awk -v c="$1" -v v="$2" '/^\[\[package\]\]/ {n = ""; ver = ""} /^name = / {gsub(/"/, "", $3); n = $3} /^version = / {gsub(/"/, "", $3); ver = $3}
    /^checksum = / {gsub(/"/, "", $3); if (n == c && ver == v) print $3}' "$HERE/Cargo.lock")
  curl -sSfL -o "$OUT/$1-$2.crate" "https://static.crates.io/crates/$1/$1-$2.crate"
  [ "${#want}" = 64 ] && [ "$(sha256sum "$OUT/$1-$2.crate" | cut -d' ' -f1)" = "$want" ] || fail "the crates.io file of $1 $2 is not the one Cargo.lock records"
  mkdir -p "$3"
  tar -xzf "$OUT/$1-$2.crate" -C "$3" --strip-components=1
}
# build FEATURE SHA2_VERSION: the routed program of one crate, in $OUT/FEATURE
build() {
  local d=$OUT/$1
  mkdir -p "$d"
  pristine sha2 "$2" "$OUT/sha2-$2"
  patch -s -p1 -d "$OUT/sha2-$2" < "$HERE/patch/sha2-$2-sha256f.patch" || fail "patch/sha2-$2-sha256f.patch does not apply"
  ( cd "$HERE" && tar -c --exclude target --exclude data . ) | tar -x -C "$d"
  printf '\n[patch.crates-io]\nsha2 = { path = "%s" }\n' "$OUT/sha2-$2" >> "$d/Cargo.toml"
  ( cd "$d/guest" && cargo-zisk build --release --no-default-features --features "$1" > "$d/build.log" 2>&1 ) || { tail -n 40 "$d/build.log" >&2; return 1; }
}
# run ELF SET SETBYTE MODE N NAME [FILE]: one emulator run on one input; one row of runs.csv
run() {
  python3 -c 'import sys; sys.path.insert(0, sys.argv[1]); from keccak_route_input import zisk_input
sys.stdout.buffer.write(zisk_input(bytes(int(x, 0) for x in sys.argv[2:5]) + (open(sys.argv[5], "rb").read() if sys.argv[5] else b"")))' \
    "$ROOT/tests" "$3" "$4" "$5" "${7:-}" > "$OUT/in.bin"
  "$EMU" -e "$1" -i "$OUT/in.bin" -o "$OUT/out.bin" -X > "$OUT/report.txt" 2>&1 || { tail -n 20 "$OUT/report.txt" >&2; fail "the emulator stopped on $2 $4 $5 $6"; }
  [ "$5" = 0 ] || [ "$(od -An -tu4 -N4 "$OUT/out.bin" | tr -d ' ')" = 1 ] || fail "the check refused a valid input: $2 mode $4 $6"
  local len=0
  case $6 in *-m*) len=${6##*-m} ;; esac
  awk -v row="$2,$4,$5,$len,$6" '$1 == "TOTAL" { gsub(/,/, "", $2); t = $2 } $1 == "OP" && $2 == "sha256" { gsub(/,/, "", $3); c = $3 } END { print row "," t "," c + 0 }' "$OUT/report.txt" >> "$CSV"
}

build fips205 0.10.9 || fail "the fips205 program did not build"
ELF0=$OUT/fips205/$ELF ELF1=
if build slh-dsa 0.11.0; then ELF1=$OUT/slh-dsa/$ELF; else echo "slh-dsa did not build: mode 1 is not measured"; fi
echo "set,mode,n,msg_len,input,units,sha256f" > "$CSV"
for mode in 0 1; do
  elf=$ELF0
  if [ "$mode" = 1 ]; then elf=$ELF1; fi
  [ -n "$elf" ] || continue
  for pair in "128s 0x15" "192s 0x16" "256s 0x17"; do
    read -r set byte <<< "$pair"
    for f in "$HERE/data/inputs/$set"/*.bin; do
      for n in 0 1; do run "$elf" "$set" "$byte" "$mode" "$n" "$(basename "$f" .bin)" "$f"; done
    done
  done
done
for n in 0 1; do run "$ELF0" 128s 0x15 2 "$n" sha256f1000; done
run "$ELF0" 128s 0x15 0 1 e00 "$HERE/data/inputs/128s/e00.bin"
echo "measure: ok; now run tests/slhdsa_cost/fit.py"
