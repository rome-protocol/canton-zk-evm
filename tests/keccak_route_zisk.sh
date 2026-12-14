#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
# The Keccak-f routing of the guest's libcrux-sha3 and the SHA-256 routing of its sha2 0.11.0 copy, in ZisK's emulator. Needs ZisK (prover/install.sh) and the Rust of the repository; not run by CI (the emulator is
# not installed there), the build machine runs it.
#
#   tests/keccak_route_zisk.sh [--states N] [--measure]
#
# 1. f1600: the crate's own Keccak-f[1600] (crates.io libcrux-sha3 0.0.12), the same function in the vendored copy, and ZisK's accelerator called directly, on the
#    edge states (all zero, all ones, every single bit, every single bit cleared from all ones, every lane alone) and on N random states (default 100000), in one guest
#    (guest/keccak-route/f1600). The three must agree on every state, and the guest's fold of all outputs must be the one tests/keccak_route_f1600.py works out.
# 2. suite: guest/keccak-route, built twice, once with the crates.io libcrux-sha3 and once with the vendored copy, runs the NIST SHA-3 and SHAKE known answers, the crate's
#    vectors (guest/mldsa/vectors/mldsa.json, every level, valid and invalid), the NIST ACVP ML-DSA vectors (both interfaces) and the edge rows
#    (guest/mldsa/vectors/mldsa-edges.json) through ostia-mldsa's `run`. Both runs must give the answer words that the files give, byte for byte the same,
#    and the routed build must call the accelerator (the report's OP keccak count is above 0) while the plain one must not.
# 3. with --measure: the cost units of one ML-DSA check at 0 B and 32 B of message for -44, -65 and -87 on the routed build (the emulator's -X report, the cost
#    of N = 10 checks less N = 0, over 10), which must be within 1 % of the measurement the gas decision rests on.
# 4. SHA-256 part 1: sha2 0.11.0's compression three ways (crates.io, the vendored copy, the accelerator) on edge and N random pairs, in guest/keccak-route/sha256f; the fold is tests/keccak_route_sha256f.py's.
# 5. SHA-256 part 2: the NIST ACVP SHA2-256 known answers and Monte Carlo test (guest/keccak-route/data/sha256-kat.json), routed and plain build of 2: the same output, and only the routed one calls the accelerator.
# 6. SLH-DSA: every vector of guest/slhdsa/vectors/slhdsa.json and the 3 NIST vectors with an empty context, through ostia-slhdsa's `run`, routed and plain build of 2: each answers as its file says, the same output, and only the routed one calls the accelerator.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
# shellcheck disable=SC1091
. "$ROOT/tests/libcrux_sha3_lib.sh"
STATES=100000
MEASURE=0
while [ $# -gt 0 ]; do
  case $1 in
    --states) STATES=$2; shift 2 ;;
    --measure) MEASURE=1; shift ;;
    *) echo "usage: $0 [--states N] [--measure]" >&2; exit 64 ;;
  esac
done
ZISK_DIR=${ZISK_DIR:-$HOME/.zisk}
EMU=${CZE_ZISKEMU:-$ZISK_DIR/bin/ziskemu}
OUT=${KR_OUT:-$(mktemp -d)}
export PATH=$ZISK_DIR/bin:$HOME/.cargo/bin:$PATH
# libcrux turns its SIMD code on from build.rs on x86_64 and aarch64 unless these are set; the guest has no SIMD code (README, "ostia-mldsa").
export LIBCRUX_DISABLE_SIMD128=1 LIBCRUX_DISABLE_SIMD256=1
VENDOR=${KR_VENDOR:-$ROOT/$LIBCRUX_SHA3_VENDOR}
[ -f "$VENDOR/Cargo.toml" ] || { echo "no vendored libcrux-sha3 at $VENDOR" >&2; exit 1; }
GUEST_LOCK=$ROOT/guest/bin/guests/stateless-validator-reth/Cargo.lock
ELF_DIR=target/elf/riscv64ima-zisk-zkvm-elf/release
fail() { echo "FAIL: $*" >&2; exit 1; }
echo "work folder: $OUT"

# copy_guest DEST SUB: guest/mldsa, guest/slhdsa and guest/keccak-route (no target folders, no generated crates) under DEST/guest, with the guest's lock file in place.
copy_guest() {
  mkdir -p "$1/guest"
  ( cd "$ROOT/guest" && tar -c --exclude target --exclude gen mldsa slhdsa keccak-route ) | tar -x -C "$1/guest"
  cp "$GUEST_LOCK" "$1/guest/$2/Cargo.lock"
}
build() { ( cd "$1" && cargo-zisk build --release > build.log 2>&1 ) || { tail -n 40 "$1/build.log" >&2; fail "the build in $1 failed"; }; }
# report FILE NAME: a number from the emulator's -X report: the TOTAL cost, or the count of an OP keccak row
total() { awk '$1 == "TOTAL" { gsub(/,/, "", $2); print $2; exit }' "$1"; }
keccak_count() { awk '$1 == "OP" && $2 == "keccak" { gsub(/,/, "", $3); n = $3 } END { print n + 0 }' "$1"; }
sha256_count() { awk '$1 == "OP" && $2 == "sha256" { gsub(/,/, "", $3); n = $3 } END { print n + 0 }' "$1"; }

# ---- 1. the permutation itself ----
F=$OUT/f1600
copy_guest "$F" keccak-route
rm -rf "$F/guest/keccak-route/f1600/gen"
mkdir -p "$F/guest/keccak-route/f1600/gen"
libcrux_sha3_pristine "$F/guest/keccak-route/f1600/gen/soft"
cp -R "$VENDOR" "$F/guest/keccak-route/f1600/gen/routed"
# The hook: one more function in each copy, which calls the crate's own keccakf1600 (a method of an impl that is private to its module) on a plain array of 25 words.
hook() {
  local d=$1 name=$2
  cat >> "$d/src/generic_keccak.rs" <<'RS'

/// The test hook of tests/keccak_route_zisk.sh: the crate's own `keccakf1600` on the portable state.
pub(crate) fn keccakf1600_u64(st: &mut [u64; 25]) {
    let mut s = KeccakState::<1, u64> { st: *st };
    s.keccakf1600();
    *st = s.st;
}
RS
  cat >> "$d/src/lib.rs" <<'RS'

/// The test hook of tests/keccak_route_zisk.sh: the crate's own Keccak-f[1600] on 25 lanes.
pub fn keccakf1600_for_test(st: &mut [u64; 25]) {
    generic_keccak::keccakf1600_u64(st)
}
RS
  sed -i.bak -e "s/^name = \"libcrux-sha3\"/name = \"$name\"/" -e "s/^name = \"libcrux_sha3\"/name = \"${name//-/_}\"/" "$d/Cargo.toml"
  rm -f "$d/Cargo.toml.bak"
  if ! grep -q "^name = \"$name\"" "$d/Cargo.toml" || ! grep -q "^name = \"${name//-/_}\"" "$d/Cargo.toml"; then fail "the hook could not rename the package in $d"; fi
}
hook "$F/guest/keccak-route/f1600/gen/soft" libcrux-sha3-soft
hook "$F/guest/keccak-route/f1600/gen/routed" libcrux-sha3-routed
python3 "$ROOT/tests/keccak_route_f1600.py" "$OUT/f1600.in" "$OUT/f1600.expected" "$STATES" 20261209
( cd "$F/guest/keccak-route/f1600" && cargo-zisk build --release > build.log 2>&1 ) || { tail -n 40 "$F/guest/keccak-route/f1600/build.log" >&2; fail "the f1600 guest did not build"; }
"$EMU" -e "$F/guest/keccak-route/f1600/$ELF_DIR/keccak-route-f1600" -i "$OUT/f1600.in" -o "$OUT/f1600.out" -X > "$OUT/f1600.report" 2>&1 \
  || { tail -n 20 "$OUT/f1600.report" >&2; fail "the emulator stopped on the f1600 guest (a state on which the three differ)"; }
cmp -n "$(wc -c < "$OUT/f1600.expected")" "$OUT/f1600.out" "$OUT/f1600.expected" || fail "the guest's fold of the outputs is not the Python reference's"
echo "f1600: the crate's own function, the routed copy and the accelerator agree on every state; the fold is the Python reference's"
rc=$(keccak_count "$OUT/f1600.report")
count=$(od -An -tu4 -N4 "$OUT/f1600.out" | tr -d ' ')
echo "f1600: the accelerator ran $rc times in the guest, for $count states"
[ "$rc" -ge $((count * 2)) ] || fail "the accelerator ran $rc times; the routed copy and the direct call should each run it once per state ($((count * 2)) in all)"

# ---- 2. the suite, plain and routed ----
python3 "$ROOT/tests/keccak_route_input.py" suite "$OUT/suite.in" "$OUT/suite.expected"
for kind in plain routed; do
  D=$OUT/$kind
  copy_guest "$D" keccak-route
  if [ $kind = routed ]; then printf '\n[patch.crates-io]\nlibcrux-sha3 = { path = "%s" }\nsha2 = { path = "%s" }\n' "$VENDOR" "$ROOT/$SHA2_VENDOR" >> "$D/guest/keccak-route/Cargo.toml"; fi
  build "$D/guest/keccak-route"
  elf=$D/guest/keccak-route/$ELF_DIR/keccak-route-guest
  "$EMU" -e "$elf" -i "$OUT/suite.in" -o "$OUT/suite.$kind.out" -X > "$OUT/suite.$kind.report" 2>&1 \
    || { tail -n 30 "$OUT/suite.$kind.report" >&2; fail "the $kind build stopped in the emulator"; }
  cmp -n "$(wc -c < "$OUT/suite.expected")" "$OUT/suite.$kind.out" "$OUT/suite.expected" || fail "the $kind build's answer words are not the ones the vector files give"
  echo "suite ($kind): every record answered as its file says (the digest of the answer words is the one worked out from the files); OP keccak count $(keccak_count "$OUT/suite.$kind.report"), total cost $(total "$OUT/suite.$kind.report")"
done
cmp "$OUT/suite.plain.out" "$OUT/suite.routed.out" || fail "the routed build's answer words differ from the plain build's"
echo "suite: the plain and the routed build give identical public output (and each asserted every answer word against its file)"
[ "$(keccak_count "$OUT/suite.plain.report")" = 0 ] || fail "the plain build calls the accelerator"
[ "$(keccak_count "$OUT/suite.routed.report")" -gt 0 ] || fail "the routed build never calls the accelerator: the routing is not in this build"

# ---- 4. SHA-256 part 1: the compression itself ----
H=$OUT/sha256f
copy_guest "$H" keccak-route
rm -rf "$H/guest/keccak-route/sha256f/gen"
sha2_pristine "$H/guest/keccak-route/sha256f/gen/soft"
cp -R "$ROOT/$SHA2_VENDOR" "$H/guest/keccak-route/sha256f/gen/routed"
# The two copies get their own package and library names (sha2-soft, sha2_soft; sha2-routed, sha2_routed), so that one guest links both; each keeps its public `block_api::compress256`.
rename_sha2() {
  awk -v pkg="$2" -v lib="${2//-/_}" '/^name = "sha2"$/ { n++; print "name = \"" (n == 1 ? pkg : lib) "\""; next } { print }' "$1/Cargo.toml" > "$1/Cargo.toml.new" && mv "$1/Cargo.toml.new" "$1/Cargo.toml"
}
rename_sha2 "$H/guest/keccak-route/sha256f/gen/soft" sha2-soft
rename_sha2 "$H/guest/keccak-route/sha256f/gen/routed" sha2-routed
python3 "$ROOT/tests/keccak_route_sha256f.py" "$OUT/sha256f.in" "$OUT/sha256f.expected" "$STATES" 20261213
( cd "$H/guest/keccak-route/sha256f" && cargo-zisk build --release > build.log 2>&1 ) || { tail -n 40 "$H/guest/keccak-route/sha256f/build.log" >&2; fail "the sha256f guest did not build"; }
"$EMU" -e "$H/guest/keccak-route/sha256f/$ELF_DIR/keccak-route-sha256f" -i "$OUT/sha256f.in" -o "$OUT/sha256f.out" -X > "$OUT/sha256f.report" 2>&1 \
  || { tail -n 20 "$OUT/sha256f.report" >&2; fail "the emulator stopped on the sha256f guest (a pair on which the three differ)"; }
cmp -n "$(wc -c < "$OUT/sha256f.expected")" "$OUT/sha256f.out" "$OUT/sha256f.expected" || fail "the guest's fold of the outputs is not the Python reference's"
echo "sha256f: the crate's own compression, the routed copy and the accelerator agree on every pair; the fold is the Python reference's"
rc=$(sha256_count "$OUT/sha256f.report")
count=$(od -An -tu4 -N4 "$OUT/sha256f.out" | tr -d ' ')
echo "sha256f: the accelerator ran $rc times in the guest, for $count pairs"
[ "$rc" -ge $((count * 2)) ] || fail "the accelerator ran $rc times; the routed copy and the direct call should each run it once per pair ($((count * 2)) in all)"

# ---- 5. SHA-256 part 2: the known answers, plain and routed (the builds of 2) ----
python3 "$ROOT/tests/keccak_route_input.py" sha256 "$OUT/sha256.in" "$OUT/sha256.expected"
for kind in plain routed; do
  elf=$OUT/$kind/guest/keccak-route/$ELF_DIR/keccak-route-guest
  "$EMU" -e "$elf" -i "$OUT/sha256.in" -o "$OUT/sha256.$kind.out" -X > "$OUT/sha256.$kind.report" 2>&1 \
    || { tail -n 30 "$OUT/sha256.$kind.report" >&2; fail "the $kind build stopped in the emulator on the SHA-256 known answers"; }
  cmp -n "$(wc -c < "$OUT/sha256.expected")" "$OUT/sha256.$kind.out" "$OUT/sha256.expected" || fail "the $kind build's SHA-256 digests are not the ones the vector file gives"
  echo "sha256 ($kind): every known answer and the Monte Carlo digests as NIST gives them; OP sha256 count $(sha256_count "$OUT/sha256.$kind.report"), total cost $(total "$OUT/sha256.$kind.report")"
done
cmp "$OUT/sha256.plain.out" "$OUT/sha256.routed.out" || fail "the routed build's SHA-256 output differs from the plain build's"
[ "$(sha256_count "$OUT/sha256.plain.report")" = 0 ] || fail "the plain build calls the sha256f accelerator"
[ "$(sha256_count "$OUT/sha256.routed.report")" -gt 0 ] || fail "the routed build never calls the sha256f accelerator: the routing is not in this build"
echo "sha256: the plain and the routed build give identical public output; only the routed build calls the accelerator"

# ---- 6. SLH-DSA through run, plain and routed (the builds of 2) ----
python3 "$ROOT/tests/keccak_route_input.py" slhdsa "$OUT/slhdsa.in" "$OUT/slhdsa.expected"
for kind in plain routed; do
  elf=$OUT/$kind/guest/keccak-route/$ELF_DIR/keccak-route-guest
  "$EMU" -e "$elf" -i "$OUT/slhdsa.in" -o "$OUT/slhdsa.$kind.out" -X > "$OUT/slhdsa.$kind.report" 2>&1 \
    || { tail -n 30 "$OUT/slhdsa.$kind.report" >&2; fail "the $kind build stopped in the emulator on the SLH-DSA vectors"; }
  cmp -n "$(wc -c < "$OUT/slhdsa.expected")" "$OUT/slhdsa.$kind.out" "$OUT/slhdsa.expected" || fail "the $kind build's SLH-DSA answers are not the ones the vector files give"
  echo "slhdsa ($kind): every vector and NIST vector answered as its file says (word and gas); OP sha256 count $(sha256_count "$OUT/slhdsa.$kind.report"), total cost $(total "$OUT/slhdsa.$kind.report")"
done
cmp "$OUT/slhdsa.plain.out" "$OUT/slhdsa.routed.out" || fail "the routed build's SLH-DSA output differs from the plain build's"
[ "$(sha256_count "$OUT/slhdsa.plain.report")" = 0 ] || fail "the plain build calls the sha256f accelerator on the SLH-DSA vectors"
[ "$(sha256_count "$OUT/slhdsa.routed.report")" -gt 0 ] || fail "the routed build never calls the sha256f accelerator on the SLH-DSA vectors: the routing is not in this build"
echo "slhdsa: the plain and the routed build give identical public output; only the routed build calls the accelerator"

# ---- 3. the cost of one check ----
if [ $MEASURE = 1 ]; then
  { echo "level,msg_bytes,build,cost_units_per_check"
  for kind in routed plain; do
    elf=$OUT/$kind/guest/keccak-route/$ELF_DIR/keccak-route-guest
    for addr in 0x12 0x13 0x14; do
      for len in 0 32; do
        for n in 0 10; do
          python3 "$ROOT/tests/keccak_route_input.py" measure "$OUT/m.in" $addr $len $n
          "$EMU" -e "$elf" -i "$OUT/m.in" -X > "$OUT/m.$kind.$addr.$len.$n.report" 2>&1 || fail "the measurement run stopped ($kind $addr $len $n)"
        done
        t0=$(total "$OUT/m.$kind.$addr.$len.0.report"); t10=$(total "$OUT/m.$kind.$addr.$len.10.report")
        echo "$((0x${addr#0x} == 18 ? 44 : 0x${addr#0x} == 19 ? 65 : 87)),$len,$kind,$(( (t10 - t0) / 10 ))"
      done
    done
  done; } | tee "$OUT/measure.csv"
  # the measurement of the gas decision (accelerator on, ML-DSA-44 -65 -87 at 0 B and 32 B), within 1 %
  python3 - "$OUT/measure.csv" <<'PY'
import csv, sys
want = {(44, 0): 63627540, (44, 32): 63590687, (65, 0): 99296536, (65, 32): 99271738, (87, 0): 151118532, (87, 32): 151051115}
bad = 0
for r in csv.DictReader(open(sys.argv[1])):
    if r["build"] != "routed":
        continue
    k, got = (int(r["level"]), int(r["msg_bytes"])), int(r["cost_units_per_check"])
    off = (got - want[k]) / want[k] * 100
    print("ML-DSA-%d, %2d B: %d units; the decision's measurement %d; %+.3f %%" % (k[0], k[1], got, want[k], off))
    bad += abs(off) > 1
sys.exit(1 if bad else 0)
PY
fi
echo "keccak_route_zisk: ok"
