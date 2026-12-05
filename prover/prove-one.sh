#!/usr/bin/env bash
# Proves one block with the running prover and checks the proof.
#
# Usage: prove-one.sh <input.bin> [out-folder]      (default folder: ./state/prover/out)
#
# CZE_PROOF_KIND chooses the proof, and the default is plonk, so that every caller that does not set it, a rollback and a hand run included,
# gets what it always got:
#
#   plonk (the default)  sends the input to the coordinator with a PLONK wrap, verifies the proof with cargo-zisk under our PLONK key's
#                        verification key (cargo-zisk 1.4.0 requires the trusted key, -k, and never uses the one the proof carries; the file
#                        is checked against PINS first), and writes to the folder:
#                          proof.bin         the proof as cargo-zisk saves it
#                          calldata.json     its four fields: proofBytes, programVK, rootCVadcopFinal, publicValues
#                          wrapped-proof.hex the same four, one after the other as hex: 768 + 32 + 32 + 512 = 1,344 bytes
#                        The worker must have been started with CZE_PROVER_SNARK=1 (prover/start.sh).
#   stark                sends the input with no wrap (never a --snark, --plonk or --pilfflonk flag, and a proof the worker returns wrapped anyway, a file
#                        that starts with the SNARK magic ZISKPLNK, is removed and refused), so the proof is the final STARK of the guest (vadcop_final, of the
#                        family of the proving key the worker holds: Blake3 for the STARK range, ZISK_KEY_FAMILY=blake3 in install.sh), and writes to the folder:
#                          proof.stark       the file as cargo-zisk saves it, unchanged
#                          proof.sha256      its SHA-256: 64 lowercase hex characters and a newline, nothing else
#                        It needs no PLONK key and writes none of the plonk files. Whoever holds the bytes of proof.stark holds the proof, and
#                        proofSha256 is the hash in proof.sha256. It is meant to work with a worker started with either value of CZE_PROVER_SNARK;
#                        that a worker with --snark --preload-snark (CZE_PROVER_SNARK=1) returns a plain STARK when asked for no wrap is Unverified.
#
# and prints the proof time. It fails if the prover refuses the input or the proof does not verify.
#
# The guest ELF is the one prover/build-guest.sh made (override with CZE_GUEST_ELF). The
# coordinator is ZISK_COORDINATOR_URL. A proof that takes longer than CZE_PROVE_TIMEOUT seconds
# (default 1800) is given up.
set -euo pipefail
# shellcheck disable=SC1091
. "$(dirname "$0")/common.sh"

INPUT=${1:?usage: prove-one.sh <input.bin> [out-folder]}
OUT=${2:-$STATE/out}
KIND=${CZE_PROOF_KIND:-plonk}
case "$KIND" in
  plonk | stark) ;;
  *) fail "CZE_PROOF_KIND must be plonk or stark, not '$KIND'" ;;
esac
[ -s "$INPUT" ] || fail "no input file: $INPUT"
[ -s "$GUEST_ELF" ] || fail "no guest ELF: $GUEST_ELF (run prover/build-guest.sh)"
mkdir -p "$OUT"
if [ "$KIND" = plonk ]; then
  PLONK_VKEY=${CZE_PLONK_VKEY:-$ZISK_DIR/provingKeySnark/final/final.verkey.json}
  [ -s "$PLONK_VKEY" ] || fail "no PLONK verification key: $PLONK_VKEY (prover/install.sh)"
  echo "$ZISK_PLONK_FINAL_VK_SHA256  $PLONK_VKEY" | sha256sum -c --status - || fail "$PLONK_VKEY is not the pinned PLONK verification key (ZISK_PLONK_FINAL_VK_SHA256 in PINS)"
else
  # A folder that an earlier block used must not hand a caller that block's proof if this run stops early.
  rm -f "$OUT/proof.stark" "$OUT/proof.sha256"
fi

echo "input sha256: $(sha256sum "$INPUT" | cut -d' ' -f1)"

# Registers the program and builds its setup on the prover; quick once it has been done.
cargo-zisk remote setup -e "$GUEST_ELF"

if [ "$KIND" = plonk ]; then
  PROOF=$OUT/proof.bin
  WRAP=(--plonk)
else
  PROOF=$OUT/proof.stark
  WRAP=()
fi
start=$(date +%s.%N)
cargo-zisk remote prove -e "$GUEST_ELF" -i "$INPUT" ${WRAP[@]+"${WRAP[@]}"} --timeout "${CZE_PROVE_TIMEOUT:-1800}" -o "$PROOF"
end=$(date +%s.%N)
echo "prove wall time: $(awk -v s="$start" -v e="$end" 'BEGIN { printf "%.2f", e - s }') s"

if [ "$KIND" = stark ]; then
  [ -s "$PROOF" ] || fail "the prover left no proof in $PROOF"
  # No wrap on the STARK path, whatever the worker did: cargo-zisk saves a SNARK (PLONK or pilfflonk, both over BN254) with the 8-byte magic ZISKPLNK in front
  # (ZisK 64a1f166 common/src/proof.rs, PLONK_FILE_MAGIC, Proof::encode) and a plain STARK as flat words that never start so. A file that starts so is removed and refused.
  if [ "$(head -c 8 "$PROOF" | tr -d '\000')" = ZISKPLNK ]; then
    rm -f "$PROOF"
    fail "the prover returned a SNARK-wrapped proof for CZE_PROOF_KIND=stark: a STARK block takes the plain proof only"
  fi
  # A STARK is checked against the release's own key for its family: cargo-zisk takes no -k for it (-k is for a PLONK proof).
  cargo-zisk verify -p "$PROOF"
  echo "verified with cargo-zisk"
  sha=$(sha256sum "$PROOF" | cut -d' ' -f1)
  [[ $sha =~ ^[0-9a-f]{64}$ ]] || fail "not a SHA-256: $sha"
  printf '%s\n' "$sha" > "$OUT/proof.sha256"
  echo "stark proof: $(wc -c < "$PROOF" | tr -d ' ') bytes, sha256 $sha, in $PROOF"
  exit 0
fi

cargo-zisk verify -p "$PROOF" -k "$PLONK_VKEY"
echo "verified with cargo-zisk"

cargo-zisk-dev export-solidity-calldata -p "$OUT/proof.bin" -o "$OUT/calldata.json"
jq -j '[.proofBytes, .programVK, .rootCVadcopFinal, .publicValues] | map(ltrimstr("0x")) | join("")' \
  "$OUT/calldata.json" > "$OUT/wrapped-proof.hex"
bytes=$(( $(wc -c < "$OUT/wrapped-proof.hex") / 2 ))
[ "$bytes" = 1344 ] || fail "the wrapped proof is $bytes bytes, expected 1344"
echo "wrapped proof: $bytes bytes, in $OUT/wrapped-proof.hex"
