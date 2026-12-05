#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
#
# Checks ZisK's recurser circuit with the fold's two templates on the CPU (fold/SPEC.md section 13).
# It renders the recurser's template, recurser/templates/aggregator.circom.tera of the ZisK checkout
# cargo uses for this crate's zisk-verifier (the commit PINS names as ZISK_COMMIT), with
# ostia_fold.toml, its circuits and the keys of fold/PINS, as ZisK's setup renders it, with a
# stand-in for the two STARK verifiers (tests/circuit/render); compiles it with ZisK's circom and
# its circom library; builds its witness library the way ZisK's setup builds one; and runs the
# ignored tests of tests/recurser.rs against it. Nothing is installed; everything is built in a
# temporary folder.
#
# Usage: fold/tests/recurser_check.sh <ZisK bin folder> [<generated recurser_aggregator.circom>]
#   The folder is the `bin` folder of a ZisK install of the release in PINS (as for
#   tests/circuit_check.sh). Given the circuit a real setup generated (prover/fold-setup.sh leaves
#   it in <out>/run-1/home/recurser/circom/), it also checks that it is this rendering everywhere
#   outside the verifiers' blocks, so the circuit checked here is the one the setup compiled.
# Needs cargo, jq, g++, make, GMP and OpenMP.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
fold=$(cd "$here/.." && pwd)
zisk=${1:?usage: $0 <ZisK bin folder> [<generated circuit>]}
generated=${2:-}
helpers=$zisk/setup/circom
library=$zisk/setup/stark-recurser/stark2circom/circom_verifier/circuits.gl
helper_circuits=$zisk/setup/stark-recurser/stark2circom/circom_verifier/helper_circuits
goldilocks=$zisk/pil2-stark/src/goldilocks/src
for dir in "$helpers" "$library" "$helper_circuits" "$goldilocks"; do
  [ -d "$dir" ] || { echo "not a folder: $dir" >&2; exit 1; }
done

pin() { sed -n "s/^$1=//p" "$fold/PINS"; }
zisk_commit=$(sed -n 's/^ZISK_COMMIT=//p' "$fold/../PINS")
checkout=$(cargo metadata --locked --format-version 1 --manifest-path "$fold/Cargo.toml" |
  jq -r '.packages[] | select(.name == "zisk-verifier") | .manifest_path' | xargs dirname | xargs dirname)
template=$checkout/recurser/templates/aggregator.circom.tera
publics_helpers=$checkout/recurser/circom_helpers/publics_helpers.circom
case $checkout in *"/$(printf %.7s "$zisk_commit")"*) ;; *) echo "the ZisK checkout $checkout is not $zisk_commit" >&2; exit 1 ;; esac

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

echo "The files the check depends on:"
sha256sum "$template" "$publics_helpers" "$fold/ostia_fold.toml" "$fold"/circuits/*.circom
(cd "$zisk" && sha256sum setup/circom/circom setup/circom/main.cpp setup/circom/calcwit.cpp setup/circom/Makefile \
  setup/stark-recurser/stark2circom/circom_verifier/circuits.gl/{mux1,iszero}.circom \
  setup/stark-recurser/stark2circom/circom_verifier/circuits.gl/hash/blake3/*.circom)
"$helpers/circom" --version

words() { cargo run -q --locked --manifest-path "$fold/Cargo.toml" --bin zk-fold -- key "$1" | tr ' ' ','; }
root_c=$(words "$(pin FOLD_LEAF_ROOT_C)")
program_vk=$(words "$(pin FOLD_PROGRAM_VK)")
cargo build -q --locked --release --manifest-path "$here/circuit/render/Cargo.toml"
render=$(cargo metadata --format-version 1 --no-deps --manifest-path "$here/circuit/render/Cargo.toml" |
  jq -r .target_directory)/release/zk-fold-render

if [ -n "$generated" ]; then
  "$render" match "$template" "$fold/ostia_fold.toml" "$root_c" "$program_vk" "$generated"
fi

"$render" stub "$template" "$fold/ostia_fold.toml" "$root_c" "$program_vk" > "$work/recurser.circom"
cp "$publics_helpers" "$work/"
# The stand-in verifier of ZisK's own compile test (recurser/tests/recurser_aggregator_circom_compile.rs).
cat > "$work/stub_verifier.circom" << 'EOF'
pragma circom 2.1.0;
template StubVerifier() {
    signal input publics[69];
    signal input rootC[4];
    signal sink;
    var acc = 0;
    for (var i = 0; i < 69; i++) { acc += publics[i]; }
    for (var i = 0; i < 4; i++) { acc += rootC[i]; }
    sink <== acc;
}
EOF

mkdir "$work/build"
"$helpers/circom" --O2 --r1cs --prime goldilocks --c -l "$work" -l "$helper_circuits" -l "$library" \
  "$work/recurser.circom" -o "$work/build" > "$work/circom.log"
grep -iE "constraints|inputs|outputs" "$work/circom.log" || true

mkdir "$work/lib"
cp -R "$goldilocks"/. "$work/lib/"
cp -R "$helpers"/. "$work/lib/"
cp "$work/build/recurser_cpp/recurser.cpp" "$work/lib/verifier.cpp"
if ! make -C "$work/lib" -j "$(nproc)" witness WITNESS_DIR="$work" WITNESS_FILE=recurser.so > "$work/make.log" 2>&1; then
  tail -n 40 "$work/make.log" >&2
  exit 1
fi
g++ -O1 -std=c++17 -o "$work/run_witness" "$here/circuit/run_witness.cpp" -ldl

# The circuit's inputs: A's 69 public values, B's, A's 4 free inputs, B's, and rootCRecurserAgg.
cat > "$work/run" << EOF
#!/bin/sh
exec "$work/run_witness" "$work/recurser.so" "$work/build/recurser_cpp/recurser.dat" 150 69
EOF
chmod +x "$work/run"

ZK_FOLD_RECURSER="$work/run" ZK_FOLD_RECURSER_CIRCUIT="$work/recurser.circom" cargo test --locked --manifest-path "$fold/Cargo.toml" \
  --test recurser -- --ignored --nocapture --test-threads 4
