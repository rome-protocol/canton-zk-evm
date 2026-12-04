#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
#
# Checks one candidate family's in-circuit hash against the reference, on the CPU (fold/SPEC.md
# section 13). It compiles tests/circuit/step_<family>.circom (one step of the accumulator, with the
# circom library's own LinearHash of that family) with ZisK's circom, builds its witness library the
# way ZisK's setup builds one (the Goldilocks sources and ZisK's witness helpers in one folder, the
# circuit's C++ as verifier.cpp, then `make witness`), and runs the ignored test in tests/circuit.rs
# against it. It fixes no family: it is run for each candidate. Nothing is installed; everything is
# built in a temporary folder.
#
# Usage: fold/tests/circuit_check.sh <ZisK bin folder> poseidon1|blake3
#   The folder is the `bin` folder of a ZisK install of the release in PINS, which holds
#   setup/circom (ZisK's circom and its witness helpers),
#   setup/stark-recurser/stark2circom/circom_verifier/circuits.gl (the circom library) and
#   pil2-stark/src/goldilocks/src (the Goldilocks sources).
# Needs cargo, g++, make, GMP and OpenMP.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
zisk=${1:?usage: $0 <ZisK bin folder> poseidon1|blake3}
family=${2:?usage: $0 <ZisK bin folder> poseidon1|blake3}
case $family in
  poseidon1) name=Poseidon1 ;;
  blake3) name=blake3 ;;
  *) echo "no candidate family named $family" >&2; exit 2 ;;
esac
helpers=$zisk/setup/circom
library=$zisk/setup/stark-recurser/stark2circom/circom_verifier/circuits.gl
goldilocks=$zisk/pil2-stark/src/goldilocks/src
for dir in "$helpers" "$library" "$library/hash/$family" "$goldilocks"; do
  [ -d "$dir" ] || { echo "not a folder: $dir" >&2; exit 1; }
done

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

echo "The files the check depends on:"
(cd "$zisk" && sha256sum \
  setup/circom/circom \
  setup/circom/main.cpp \
  setup/circom/calcwit.cpp \
  setup/circom/Makefile \
  setup/stark-recurser/stark2circom/circom_verifier/circuits.gl/hash/"$family"/*.circom)
"$helpers/circom" --version

"$helpers/circom" --O2 --r1cs --prime goldilocks --c -l "$library" \
  "$here/circuit/step_$family.circom" -o "$work" > "$work/circom.log"

mkdir "$work/lib"
cp -R "$goldilocks"/. "$work/lib/"
cp -R "$helpers"/. "$work/lib/"
cp "$work/step_${family}_cpp/step_$family.cpp" "$work/lib/verifier.cpp"
if ! make -C "$work/lib" -j "$(nproc)" witness WITNESS_DIR="$work" WITNESS_FILE=step.so > "$work/make.log" 2>&1; then
  tail -n 40 "$work/make.log" >&2
  exit 1
fi
g++ -O1 -std=c++17 -o "$work/run_witness" "$here/circuit/run_witness.cpp" -ldl

cat > "$work/run" << EOF
#!/bin/sh
exec "$work/run_witness" "$work/step.so" "$work/step_${family}_cpp/step_$family.dat" 68 4
EOF
chmod +x "$work/run"

ZK_FOLD_CIRCUIT="$work/run" ZK_FOLD_FAMILY="$name" cargo test --locked --manifest-path "$here/../Cargo.toml" \
  --test circuit -- --ignored --nocapture
