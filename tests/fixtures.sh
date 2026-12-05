#!/usr/bin/env bash
# The recorded proof of the one-transfer block is consistent: the checksums hold, the 1,344-byte
# hex is the four fields of the JSON one after the other, and the facts in session.txt agree with
# the JSON, with PINS and with the recorded rules hash. The Blake3 STARK fixtures (prover/fixtures/stark-blake3/) are checked the same way at the end:
# their checksums, the manifest's pins against prover/fixtures/blake3-key.txt, each case against its block file and its input, and the files' shape. This needs no GPU.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
F=$ROOT/prover/fixtures
fail() { echo "FAIL: $*" >&2; exit 1; }

if command -v sha256sum >/dev/null; then sums="sha256sum -c"; else sums="shasum -a 256 -c"; fi
( cd "$F" && $sums SHA256SUMS >/dev/null ) || fail "a fixture does not match SHA256SUMS"

hex=$(tr -d '\n' < "$F/wrapped-proof.hex")
{ [[ $hex =~ ^[0-9a-f]+$ ]] && [ "${#hex}" = 2688 ]; } || fail "wrapped-proof.hex is not 1,344 bytes of lower-case hex"
joined=$(jq -j '[.proofBytes, .programVK, .rootCVadcopFinal, .publicValues] | map(ltrimstr("0x")) | join("")' "$F/transfer-proof.json")
[ "$hex" = "$joined" ] || fail "wrapped-proof.hex is not the four fields of transfer-proof.json"

fact() { grep -E "^$1=" "$F/session.txt" | cut -d= -f2-; }
[ "$(fact programVK)" = "$(jq -r .programVK "$F/transfer-proof.json")" ] || fail "programVK differs between session.txt and the proof"
[ "$(fact rootC)" = "$(jq -r .rootCVadcopFinal "$F/transfer-proof.json")" ] || fail "rootC differs between session.txt and the proof"
[ "$(fact rulesHash)" = "$(tr -d '\n' < "$ROOT/guest/fixtures/rules-hash.txt")" ] || fail "rulesHash differs from guest/fixtures/rules-hash.txt"
# shellcheck disable=SC1091
ZISK_VERSION=$(. "$ROOT/PINS"; echo "$ZISK_VERSION")
[ "$(fact zisk)" = "$ZISK_VERSION" ] || fail "session.txt is for another ZisK release than PINS"
# block1.json is the block the proof is for: its hash, number and gas are the session's.
[ "0x$(jq -r .hash "$F/block1.json")" = "$(fact block_hash)" ] || fail "block1.json is not the block of session.txt (hash)"
[ "$(jq -r .number "$F/block1.json")" = "$(fact block)" ] || fail "block1.json is not the block of session.txt (number)"
[ "$(jq -r .gasUsed "$F/block1.json")" = "$(fact gas_used)" ] || fail "block1.json is not the block of session.txt (gas used)"
[ "$(jq -r .txCount "$F/block1.json")" = "$(fact transactions)" ] || fail "block1.json is not the block of session.txt (transactions)"
for k in elf_sha256 input_sha256; do
  [[ $(fact $k) =~ ^[0-9a-f]{64}$ ]] || fail "$k in session.txt is not a SHA-256"
done

# The Blake3 STARKs of three consecutive blocks. The STARK itself is verified by sidecar/tests/stark_real.rs; here the record around it is checked.
S=$F/stark-blake3
( cd "$S" && $sums SHA256SUMS >/dev/null ) || fail "a stark-blake3 fixture does not match its SHA256SUMS"
for f in "$S"/*; do
  case "$(basename "$f")" in SHA256SUMS | README.md) continue ;; esac
  grep -q "  $(basename "$f")\$" "$S/SHA256SUMS" || fail "$(basename "$f") is not in stark-blake3/SHA256SUMS"
done
bfact() { grep -E "^$1=" "$F/blake3-key.txt" | cut -d= -f2-; }
[ "0x$(jq -r .programVK "$S/manifest.json")" = "$(bfact programVK)" ] || fail "stark-blake3/manifest.json programVK is not programVK of blake3-key.txt"
[ "0x$(jq -r .rootC "$S/manifest.json")" = "$(bfact rootC)" ] || fail "stark-blake3/manifest.json rootC is not rootC of blake3-key.txt"
[ "$(jq -r .guestElfSha256 "$S/manifest.json")" = "$(bfact elf_sha256)" ] || fail "stark-blake3/manifest.json guestElfSha256 is not elf_sha256 of blake3-key.txt"
[ "$(jq -r '.cases | length' "$S/manifest.json")" = 3 ] || fail "stark-blake3/manifest.json does not have three cases"
prev_hash=
for n in 1 2 3; do
  b=$S/block$n.json
  [ "$(jq -r ".cases[$((n - 1))].name" "$S/manifest.json")" = "block$n" ] || fail "stark-blake3 case $n is not block$n"
  [ "$(jq -r ".cases[$((n - 1))].proof" "$S/manifest.json")" = "block$n.stark" ] || fail "stark-blake3 case $n names another proof file"
  [ "$(jq -r ".cases[$((n - 1))].number" "$S/manifest.json")" = "$(jq -r .number "$b")" ] || fail "stark-blake3 case $n: number differs from block$n.json"
  [ "$(jq -r ".cases[$((n - 1))].blockHash" "$S/manifest.json")" = "$(jq -r .hash "$b")" ] || fail "stark-blake3 case $n: blockHash differs from block$n.json"
  [ "$(jq -r ".cases[$((n - 1))].header" "$S/manifest.json")" = "$(jq -r .header "$b")" ] || fail "stark-blake3 case $n: header differs from block$n.json"
  [ "$(jq -r ".cases[$((n - 1))].txs" "$S/manifest.json")" = "$(jq -r .txs "$b")" ] || fail "stark-blake3 case $n: txs differ from block$n.json"
  [ "$(jq -r .number "$b")" = "$n" ] || fail "block$n.json is not block number $n"
  if [ -n "$prev_hash" ]; then [ "$(jq -r .parentHash "$b")" = "$prev_hash" ] || fail "block$n.json is not the child of block$((n - 1)).json"; fi
  prev_hash=$(jq -r .hash "$b")
  # The input holds the block's header.
  od -An -tx1 -v "$S/input$n.bin" | tr -d ' \n' | grep -qF "$(jq -r .header "$b")" || fail "input$n.bin does not hold the header of block$n.json"
  # A plain STARK: not a saved SNARK (ZISKPLNK in front), and all three have one size.
  [ "$(head -c 8 "$S/block$n.stark" | tr -d '\000')" != ZISKPLNK ] || fail "block$n.stark is a wrapped proof"
  [ "$(wc -c < "$S/block$n.stark" | tr -d ' ')" = 412800 ] || fail "block$n.stark is not 412,800 bytes"
done
[ "$(wc -c < "$S/poseidon1-block1.stark" | tr -d ' ')" = 369776 ] || fail "poseidon1-block1.stark is not 369,776 bytes"
[ "$(head -c 8 "$S/poseidon1-block1.stark" | tr -d '\000')" != ZISKPLNK ] || fail "poseidon1-block1.stark is a wrapped proof"
echo "fixtures consistent"
