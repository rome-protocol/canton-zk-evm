#!/usr/bin/env bash
# The switch from the PLONK proof to the STARK proof, on the real network (the local one: the pinned Canton with three participants, the real reth through
# network/reth/launch.sh with discovery off, the real builder, the real sidecar). What is real and what is not:
#   real:      reth, Canton, the Daml packages 0.8.0 and 0.9.0 (each rebuilt from its commit), the builder (both pools, the archive put, the push, the shadow job),
#              the sidecar for `legs`, and the sidecar's proof store (the put route the builder pushes to and the read route) in the run beside the chain; and,
#              with no Canton, the sidecar's `verify3` on the REAL Blake3 STARK fixtures of prover/fixtures/stark-blake3 (stage 0).
#   stand-in:  the proofs (no GPU), so the sidecar's cryptographic check: tests/demo_proof_sidecar.py answers `verify2` and `verify3` in front of the real
#              sidecar, with the same key ranges, kinds, reasons and answer line, on the stand-in proofs of tests/demo_proof_prove.sh. Where the real sidecar can
#              be asked the same question with no proof, it is, and the two answers are compared. The sidecar's pull (an HTTPS fetch) cannot run on loopback:
#              the stand-in pulls from the archive folder, and sidecar/tests/fetch.rs covers the real fetch.
#
#   0. The real sidecar on the real block-1 STARK: put, `verify3` ok with every field, the header of another block, the Poseidon1 STARK and a wrapped proof refused
#      (the family guard), old pins (a PLONK key only) refusing, a STARK outside its range, a PLONK proof for a block in a STARK range refused, no source: "the proof is
#      not available".
#   1. The chain on 0.8.0 (the DAR of its commit): blocks commit under the PLONK key A.
#   2. 0.9.0 is vetted on every participant (check, upload, vet with a dry run first); the builder is pinned to it (with the archive settings and no --stark-from):
#      a block commits under 0.9.0 with PLONK, no hash chain, nothing archived.
#   3. T3's way back: the builder pinned to 0.8.0 commits the next block, and forward again to 0.9.0.
#   4. The switch to the STARK key at block 6, rehearsed and rolled back before block 6: sidecars with the PLONK range and the STARK range, the program changed to the
#      STARK pair B and back to A, the sidecars back; the chain holds A and has no hash chain.
#   5. A shadow run beside the live blocks (the builder's `run` with --shadow-prover): block 6 commits with PLONK, the shadow proves it as a STARK, puts it, pushes it to
#      a scratch sidecar and verifies it there; no Advance goes for it, the live sidecars are not asked verify3, the chain has no hash chain.
#   6. The switch at N = 8: block 7 (N-1) proven through the PLONK pool's stand-in; the program changes to B with the sidecars still on the old pins: block 8
#      is refused (a delay, never a wrong commit), the archive and the chain unchanged; with the new pins block 8 commits through the STARK pool, its proof hash on
#      Canton, its proof put to the archive folder and pushed to the sidecar's store, the hash chain set, the checkpoint log made.
#   7. After N: a PLONK block is refused by Daml (a builder that sends one); the sidecar refuses a PLONK proof for a block in the STARK range (the stand-in and the
#      real sidecar agree); verify3 with no source says "the proof is not available" (the stand-in and the real sidecar agree); the line Canton sent for block 8 is
#      read by the real sidecar as far as the cryptographic check; a missed push is recovered by the pull; blocks go on and the hash chain is checked from the seed.
#   8. The checkpoint log's change delay: SetChangeDelay and AcceptChangeDelay take the log from N (network/external/setup.py names it), and the accept without it
#      is refused by Daml.
# Needs Docker, Java 21, Rust, Python 3.12, jq, curl, git and network access. No GPU.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
# shellcheck disable=SC1091
. "$ROOT/PINS"
WORK=$(mktemp -d)
export CZE_STATE_DIR=$WORK/state FAKE_LOG=$WORK/calls DEMO_PROVE_LOG=$WORK/prove.log FAKE_ARCHIVE_DIR=$WORK/archive
NET=$CZE_STATE_DIR/net
DEMO=$CZE_STATE_DIR/demo
LINES_DIR=$WORK/lines
umask 077
mkdir -p "$NET/logs" "$FAKE_ARCHIVE_DIR/leaf" "$LINES_DIR"
: > "$FAKE_LOG"; : > "$FAKE_LOG.refused"; : > "$FAKE_LOG.proofs"; : > "$DEMO_PROVE_LOG"
LIVE_PACKAGE_ID_0_8_0=efd42935cf30d390728a79a683e0fca7497ffdd04b92601bb775a4814141c94e   # 0.8.0, as the daml workflow says
REF_V0_8_0=1de83fa9348c6f434fd166cc4d65dde279d2c47f                                         # the commit of 0.8.0 (no tag)
LIVE_PACKAGE_ID_0_9_0=c3064cc5b37d30dd17f2bcff75cce934af15e2f6721fa88ad94c149c9e1b8908   # 0.9.0, as the daml workflow says
REF_V0_9_0=5139c8147863ac9b2b9b5edbfb8e3d13647825b5                                         # the commit of 0.9.0 (no tag)
fail() { echo "FAIL: $*" >&2; exit 1; }
step() { echo "== $* ($(date -u +%T))"; }
is() { [ "$1" = "$2" ] || fail "$3: got $1, expected $2"; }
pids=()
cleanup() {
  local status=$?
  if [ "$status" != 0 ]; then
    echo "--- Canton warnings and errors"; grep -E 'WARN|ERROR' "$NET/logs/canton.log" 2>/dev/null | cut -c1-700 | tail -n 40 || true
    echo "--- reth log (tail)"; docker logs --tail 30 "${RETH_CONTAINER:-cze-reth}" 2>&1 || true
    echo "--- the run builder's log (tail)"; tail -n 30 "$NET/logs/run-builder.log" 2>/dev/null | cut -c1-500 || true
    echo "--- the stand-ins' log and the proofs they were asked for (tail)"; tail -n 10 "$NET/logs/stand-in-8085.log" 2>/dev/null | cut -c1-400 || true; tail -n 10 "$FAKE_LOG.proofs" 2>/dev/null || true
    echo "--- the prover jobs (tail)"; tail -n 10 "$DEMO_PROVE_LOG" 2>/dev/null || true
  fi
  for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done
  "$ROOT/network/reth/stop.sh" || true
  git -C "$ROOT" worktree remove --force "$WORK/v0.8.0" 2>/dev/null || true
  git -C "$ROOT" worktree remove --force "$WORK/v0.9.0" 2>/dev/null || true
  rm -rf "${WORK:?}"
}
trap cleanup EXIT
background() { local name=$1; shift; nohup "$@" > "$NET/logs/$name.log" 2>&1 < /dev/null & pids+=($!); echo $! > "$NET/$name.pid"; }
stop_background() {   # the processes by name, and each one is gone when this returns
  local f pid
  for f in "$@"; do
    [ -f "${NET:?}/${f:?}.pid" ] || continue
    pid=$(cat "$NET/$f.pid"); kill "$pid" 2>/dev/null || true
    for _ in $(seq 1 50); do kill -0 "$pid" 2>/dev/null || break; sleep 0.2; done
    ! kill -0 "$pid" 2>/dev/null || fail "$f (process $pid) did not stop"
    rm -f "${NET:?}/${f:?}.pid"
  done
}
rpc() { curl -sf -H 'content-type: application/json' --data "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"$1\",\"params\":[${2:-}]}" "http://127.0.0.1:${RETH_HTTP_PORT:-8545}" | jq -c .result; }
sha256() { python3 -c 'import hashlib,sys;print(hashlib.sha256(open(sys.argv[1],"rb").read()).hexdigest())' "$1"; }
lines() { python3 "$ROOT/tests/demo_proof_lines.py" "$@"; }
probe() { "$PY" "$ROOT/tests/demo_package_probe.py" "$CZE_STATE_DIR" "$1"; }
proof_probe() { python3 "$ROOT/tests/demo_proof_probe.py" "$CZE_STATE_DIR" "$1"; }
wait_http() {   # <url>: a service answers (up to 30 s)
  for _ in $(seq 1 30); do curl -sf "$1" >/dev/null && return 0; sleep 1; done
  fail "$1 does not answer"
}

# The PLONK pair A (the chain's before the switch) and the STARK pair B (the Blake3 pair of the guest: prover/fixtures/blake3-key.txt).
VK_A=$(printf 'cd%.0s' $(seq 32)); RC_A=$(printf 'ef%.0s' $(seq 32)); RULES=$(printf '12%.0s' $(seq 32))
VK_B=$(sed -n 's/^programVK=0x//p' "$ROOT/prover/fixtures/blake3-key.txt"); RC_B=$(sed -n 's/^rootC=0x//p' "$ROOT/prover/fixtures/blake3-key.txt")
[[ $VK_B =~ ^[0-9a-f]{64}$ && $RC_B =~ ^[0-9a-f]{64}$ ]] || fail "no Blake3 pair in prover/fixtures/blake3-key.txt"
export DEMO_STARK_VK=$VK_B DEMO_STARK_ROOT_C=$RC_B
printf 'demo-push-token-%s' "$(date +%s)" > "$WORK/push-token"
PUSH_URL=http://127.0.0.1:9086   # the real sidecar's proof put listener

step "the sidecar, built from this source"
cargo build --release --locked --manifest-path "$ROOT/sidecar/Cargo.toml"
SIDECAR=$ROOT/sidecar/target/release/zk-sidecar
# <name> <extension port> <put port or none> <sidecar arguments...>: a real sidecar; with a put port it has a proof store, the put route and the read route.
real_sidecar() {
  local name=$1 port=$2 put=$3; shift 3
  local store=()
  if [ "$put" != none ]; then
    mkdir -p "$WORK/store-$name"
    store=(--proof-store "$WORK/store-$name" --proof-store-cap 268435456 --proof-put-listen "127.0.0.1:$put" --proof-put-token-file "$WORK/push-token" --serve-proofs)
  fi
  background "$name" "$SIDECAR" "$@" --listen "127.0.0.1:$port" ${store[@]+"${store[@]}"}
  wait_http "http://127.0.0.1:$port/api/v1/version"
}
# <port> <function> <line>: the answer line of an extension call, as Canton would read it.
ask() {
  curl -sf -H "X-Daml-External-Function-Id: $2" --data "$3" "http://127.0.0.1:$1/api/v1/external-call" | python3 -c 'import sys;print(bytes.fromhex(sys.stdin.read().strip()).decode())'
}
# <put port> <file>: the HTTP status of putting a proof to a sidecar's store with the right token.
put_proof() {
  curl -s -o /dev/null -w '%{http_code}' -X PUT -H "authorization: Bearer $(cat "$WORK/push-token")" --data-binary @"$2" "http://127.0.0.1:$1/api/v1/proof/$(sha256 "$2")"
}

step "stage 0: the real sidecar on the real Blake3 STARK fixtures (no Canton)"
FIX=$ROOT/prover/fixtures/stark-blake3
FVK=$(jq -r .programVK "$FIX/manifest.json"); FRC=$(jq -r .rootC "$FIX/manifest.json")
is "$FVK/$FRC" "$VK_B/$RC_B" "the fixtures' pair and the pair of prover/fixtures/blake3-key.txt"
fx() { jq -r ".cases[] | select(.number == $1) | .$2" "$FIX/manifest.json"; }
fixture_line() { lines verify3 "$(sha256 "$FIX/block$1.stark")" "$(fx "${2:-$1}" header)" "$(fx "${2:-$1}" txs)"; }   # <proof of block> [<header of block>]
expect_ok() { jq -r --arg vk "$FVK" --arg rc "$FRC" '"ok \($vk) \($rc) \(.hash) \(.parentHash) \(.number) \(.stateRoot) \(.timestamp) \(.gasLimit) \(.gasUsed) \(.txCount)"' "$FIX/block$1.json"; }
cp "$FIX/poseidon1-block1.stark" "$WORK/poseidon1.stark"
{ printf 'ZISKPLNK'; head -c 1300 "$FIX/block1.stark"; } > "$WORK/wrapped.stark"
real_sidecar fx-a 9285 9286 --key "$FVK:$FRC:1.4.0-stark"
is "$(ask 9285 verify3 "$(fixture_line 1)")" "no the proof is not available" "verify3 of the real block 1 before its proof is put (no source holds it)"
is "$(curl -s -o /dev/null -w '%{http_code}' -X PUT --data-binary @"$FIX/block1.stark" "http://127.0.0.1:9286/api/v1/proof/$(sha256 "$FIX/block1.stark")")" 401 "a put with no token"
is "$(put_proof 9286 "$FIX/block1.stark")" 201 "the put of the real block-1 STARK"
is "$(put_proof 9286 "$FIX/block1.stark")" 200 "the same put again"
is "$(put_proof 9286 "$FIX/block2.stark")" 201 "the put of the real block-2 STARK"
is "$(ask 9285 verify3 "$(fixture_line 1)")" "$(expect_ok 1)" "verify3 of the real block 1 (every field of the block)"
is "$(ask 9285 verify3 "$(fixture_line 2)")" "$(expect_ok 2)" "verify3 of the real block 2"
is "$(ask 9285 verify3 "$(fixture_line 1 2)")" "no the header does not hash to the proven block hash" "block 1's proof with block 2's header"
curl -sf -H "authorization: Bearer $(cat "$WORK/push-token")" "http://127.0.0.1:9286/api/v1/proof/$(sha256 "$FIX/block1.stark")" | cmp - "$FIX/block1.stark" || fail "the read route does not give the stored bytes"
is "$("$SIDECAR" proof-facts "$FIX/block1.stark" --key "$FVK:$FRC:1.4.0-stark")" "ok $FVK $FRC $(jq -r .hash "$FIX/block1.json")" "proof-facts on the real block-1 STARK"
is "$(put_proof 9286 "$WORK/poseidon1.stark")" 201 "the put of the Poseidon1 STARK (a negative case)"
is "$(ask 9285 verify3 "$(lines verify3 "$(sha256 "$WORK/poseidon1.stark")" "$(fx 1 header)" "$(fx 1 txs)")")" "no the proof does not verify" "the Poseidon1 STARK of block 1 (another hash family: refused)"
is "$(put_proof 9286 "$WORK/wrapped.stark")" 201 "the put of a wrapped proof"
is "$(ask 9285 verify3 "$(lines verify3 "$(sha256 "$WORK/wrapped.stark")" "$(fx 1 header)" "$(fx 1 txs)")")" "no a wrapped proof is not accepted as a block's STARK" "a wrapped proof (refused by name, never a SNARK)"
stop_background fx-a
real_sidecar fx-b 9285 none --key "$FVK:$FRC:1.4.0-stark"
is "$(ask 9285 verify3 "$(fixture_line 1)")" "no the proof is not available" "verify3 on a sidecar with no source at all"
stop_background fx-b
real_sidecar fx-c 9285 9286 --key "$VK_A:$RC_A:1.4.0"   # old pins: a PLONK key only
put_proof 9286 "$FIX/block1.stark" >/dev/null
is "$(ask 9285 verify3 "$(fixture_line 1)")" "no the proof was made by another program or ZisK release" "the real block-1 STARK under old pins (no STARK key)"
stop_background fx-c
real_sidecar fx-d 9285 9286 --key "$FVK:$FRC:1.4.0-stark@2.."
put_proof 9286 "$FIX/block1.stark" >/dev/null
is "$(ask 9285 verify3 "$(fixture_line 1)")" "no the proof's key is not valid for this block number" "the real block-1 STARK for a block under the STARK range's start"
is "$(ask 9285 verify2 "$(lines verify2-plonk "$VK_A" "$RC_A" "$(fx 3 header)" "$(fx 3 txs)")")" "no a PLONK proof is not accepted for a block in a STARK range" "a PLONK block 3 under a STARK range from block 2 (the sidecar, no PLONK key listed)"
stop_background fx-d
real_sidecar fx-e 9285 9286 --key "$VK_A:$RC_A:1.4.0@..2" --key "$FVK:$FRC:1.4.0-stark@2.."
put_proof 9286 "$FIX/block1.stark" >/dev/null; put_proof 9286 "$FIX/block2.stark" >/dev/null
is "$(ask 9285 verify3 "$(fixture_line 2)")" "$(expect_ok 2)" "the real block-2 STARK in the STARK range of a list with a PLONK range before it"
is "$(ask 9285 verify3 "$(fixture_line 1)")" "no a plain proof is not accepted for a block in a PLONK range" "the real block-1 STARK for a block in the PLONK range"
stop_background fx-e

step "reth, through launch.sh (discovery off), and the demo's funded genesis"
"$ROOT/demo/prepare.sh"
export CZE_GENESIS_FILE=$DEMO/genesis.json
PY=$CZE_STATE_DIR/venv/bin/python3
evm() { "$PY" "$ROOT/demo/evm.py" "$@"; }
canton() { "$PY" "$ROOT/demo/canton.py" "$@"; }
"$ROOT/network/reth/launch.sh"
for _ in $(seq 1 60); do rpc eth_chainId >/dev/null 2>&1 && break; sleep 1; done
rpc eth_chainId >/dev/null || fail "reth does not answer"
"$ROOT/network/reth/check.sh"   # the flags test: discovery off, no peers
GENESIS_HASH=$(rpc eth_getBlockByNumber '"0x0",false' | jq -r .hash)
GENESIS_STATE_ROOT=$(rpc eth_getBlockByNumber '"0x0",false' | jq -r .stateRoot)

step "the two DARs: 0.8.0 and 0.9.0, each from its commit, with the pinned Daml compiler"
tools=$("$ROOT/network/canton/fetch.sh")
CANTON_JAR=$(sed -n 's/^CANTON_JAR=//p' <<<"$tools")
export CZE_TOOLS_DIR=${CZE_TOOLS_DIR:-$CZE_STATE_DIR/tools}
git -C "$ROOT" cat-file -e "$REF_V0_8_0^{commit}" 2>/dev/null || git -C "$ROOT" fetch --no-tags --depth=1 origin "$REF_V0_8_0"
git -C "$ROOT" worktree add --detach "$WORK/v0.8.0" "$REF_V0_8_0" >/dev/null 2>&1
grep -qx 'version: 0.8.0' "$WORK/v0.8.0/daml/daml.yaml" || fail "the commit of 0.8.0 is not version 0.8.0"
OLD_DAR=$WORK/old.dar; NEW_DAR=$WORK/new.dar
cp "$("$WORK/v0.8.0/network/canton/build-dar.sh")" "$OLD_DAR"
git -C "$ROOT" cat-file -e "$REF_V0_9_0^{commit}" 2>/dev/null || git -C "$ROOT" fetch --no-tags --depth=1 origin "$REF_V0_9_0"
git -C "$ROOT" worktree add --detach "$WORK/v0.9.0" "$REF_V0_9_0" >/dev/null 2>&1
grep -qx 'version: 0.9.0' "$WORK/v0.9.0/daml/daml.yaml" || fail "the commit of 0.9.0 is not version 0.9.0"
cp "$("$WORK/v0.9.0/network/canton/build-dar.sh")" "$NEW_DAR"
OLD=$("$ROOT/network/canton/dar-id.sh" "$OLD_DAR" | sed -n 's/^package_id=//p')
NEW=$("$ROOT/network/canton/dar-id.sh" "$NEW_DAR" | sed -n 's/^package_id=//p')
is "$OLD" "$LIVE_PACKAGE_ID_0_8_0" "the package id of 0.8.0 as rebuilt from its commit"
is "$NEW" "$LIVE_PACKAGE_ID_0_9_0" "the package id of 0.9.0 as rebuilt from its commit"
[[ $NEW =~ ^[0-9a-f]{64}$ ]] || fail "no package id for the 0.9.0 DAR: $NEW"
[ "$NEW" != "$OLD" ] || fail "0.9.0 has the package id of 0.8.0"
echo "0.8.0 is $OLD, 0.9.0 is $NEW"
{ echo "dar_sha256=$(sha256 "$OLD_DAR")"; echo "package_id=$OLD"; } > "$NET/dar.txt"

step "the sidecars: the real one for legs and the proof store, the scratch one for the shadow, the stand-ins in front of them"
real_sidecar real-sidecar 9085 9086 --program-vk "$VK_A" --root-c "$RC_A" --zisk-release 1.4.0
real_sidecar scratch-sidecar 9185 9186 --key "$VK_B:$RC_B:1.4.0-stark"
# <key arguments...>: the stand-ins of the two confirming participants (8085, 8086) restart with these pins; the real sidecar and the store stay.
stand_ins() {
  local port
  stop_background stand-in-8085 stand-in-8086
  for port in 8085 8086; do
    background "stand-in-$port" python3 "$ROOT/tests/demo_proof_sidecar.py" "$port" 9085 --store-url "$PUSH_URL" --archive-dir "$FAKE_ARCHIVE_DIR" --lines-dir "$LINES_DIR" "$@"
  done
  for port in 8085 8086; do wait_http "http://127.0.0.1:$port/"; done
}
stand_ins --key "$VK_A:$RC_A:plonk"
background stand-in-7011 python3 "$ROOT/tests/demo_proof_sidecar.py" 7011 9185 --store-url http://127.0.0.1:9186 --key "$VK_B:$RC_B:stark"
wait_http http://127.0.0.1:7011/

step "Canton, with 0.8.0 on every participant, and the chain"
export CZE_DAR=$OLD_DAR
background canton java -Xmx3g -jar "$CANTON_JAR" daemon -c "$ROOT/network/canton/canton.conf" --bootstrap "$ROOT/network/canton/bootstrap.canton" --no-tty
for _ in $(seq 1 600); do
  grep -q "BOOTSTRAP DONE" "$NET/logs/canton.log" && break
  kill -0 "$(cat "$NET/canton.pid")" 2>/dev/null || fail "Canton stopped"
  sleep 1
done
grep -q "BOOTSTRAP DONE" "$NET/logs/canton.log" || fail "the bootstrap did not finish"
python3 "$ROOT/network/canton/propose.py" --genesis-hash "${GENESIS_HASH#0x}" --genesis-state-root "${GENESIS_STATE_ROOT#0x}" --program-vk "$VK_A" --root-c "$RC_A" --rules-hash "$RULES" | tee "$NET/chain.json"
printf 'elf_sha256=%s\nprogramVK=0x%s\nrootC=0x%s\nrulesHash=%s\nzisk=1.4.0\n' "$(printf '00%.0s' $(seq 32))" "$VK_A" "$RC_A" "$RULES" > "$NET/guest.txt"
# shellcheck disable=SC1091
. "$CZE_STATE_DIR/canton/parties.env"
export DEMO_PROOF_PROGRAM_VK=$VK_A DEMO_PROOF_ROOT_C=$RC_A
export CZE_MAKE_INPUT_CMD=$ROOT/builder/tests/fake-make-input.sh CZE_PROVE_CMD=$ROOT/tests/demo_proof_prove.sh

chain() { proof_probe chain; }
head_number() { canton status | jq -r '.chain[0].headNumber'; }
# <pin> [builder arguments...]: one builder run pinned to that package; prints the builder's JSON line, the exit status is the builder's.
BUILDER=("$ROOT/builder/builder.py")
build() {
  local pin=$1; shift
  CZE_GENESIS=$CZE_STATE_DIR/genesis.json CZE_LEDGER_USER=builder CZE_BUILDER_PARTY=$BUILDER_PARTY CZE_FEE_RECIPIENT=0x0000000000000000000000000000000000000fee \
    "$PY" "${BUILDER[@]}" once --package-id "$pin" "$@" --read-as "$OPERATOR_PARTY" --read-as "$GATEWAY_PARTY" --disclosed "$DEMO/disclosed.json"
}
# The settings of a builder that archives and pushes STARK blocks (T3: given to the builder pinned to 0.9.0 before any switch), with the push URL of the real
# sidecar's store; and the two pools (the PLONK pool's and the STARK pool's coordinators are stand-ins here: the prover command only notes its URL and kind).
ARCHIVE_CMDS=(--archive-put-cmd "$ROOT/builder/tests/fake-archive-put.sh" --proof-check-cmd "$ROOT/tests/demo_proof_facts.sh")
ARCHIVE_ARGS=("${ARCHIVE_CMDS[@]}" --proof-push-url "$PUSH_URL" --proof-push-token-file "$WORK/push-token")
DEAD_PUSH_ARGS=("${ARCHIVE_CMDS[@]}" --proof-push-url http://127.0.0.1:9 --proof-push-token-file "$WORK/push-token")   # a push to an address nothing listens on
POOLS=(--prover plonk=http://plonk-pool.invalid:7001 --stark-prover stark=http://stark-pool.invalid:7002)
# <pin> <number> <legs> <what> [builder arguments...]: one block commits, Canton's head is that block, reth's finalized block is the builder's, the chain contract is under the pin.
block_under() {
  local pin=$1 n=$2 legs=$3 what=$4 out status
  shift 4
  set +e; out=$(build "$pin" "$@"); status=$?; set -e
  echo "$out" | jq -c .
  BLOCK_OUT=$out
  is "$status" 0 "the builder's exit status for $what ($out)"
  is "$(jq -r .committed <<<"$out")" true "$what committed"
  is "$(jq -r .number <<<"$out")" "$n" "$what's block number"
  is "$(jq -r .legs <<<"$out")" "$legs" "$what's legs"
  is "$(head_number)" "$n" "Canton's head after $what"
  is "$(rpc eth_getBlockByNumber '"finalized",false' | jq -r .hash)" "$(jq -r .blockHash <<<"$out")" "reth's finalized block after $what"
  is "$(chain | jq -r .package)" "$pin" "the package the chain contract is under after $what"
}
# <pin> <head> <what> <reason> [builder arguments...]: the block is refused by Canton with this text in its reason; the chain stays at <head> and reth goes back.
refused() {
  local pin=$1 head=$2 what=$3 reason=$4 out status
  shift 4
  set +e; out=$(build "$pin" "$@"); status=$?; set -e
  # The refused block was cut before this moment. The builder stamps a block max(now, parent+1) seconds, so a rebuild in the same wall-clock second has
  # the same hash, and its new stand-in proof (another nonce) would meet the create-only manifest name of the refused one and never be stored. Wait for
  # the next second, so every rebuild after a refusal is cut in a later second than the refused cut.
  cut_end=$(date +%s)
  while [ "$(date +%s)" -le "$cut_end" ]; do sleep 0.2; done
  echo "$out" | jq -c '{committed, rejected, reason: (.reason // "" | .[0:300])}'
  is "$status" 2 "the builder's exit status for $what"
  is "$(jq -r .committed <<<"$out")" false "$what committed"
  jq -e --arg r "$reason" '.rejected == true and (.reason | contains($r))' <<<"$out" >/dev/null || fail "$what was not refused with \"$reason\": $out"
  is "$(head_number)" "$head" "Canton's head after $what"
  is "$(rpc eth_getBlockByNumber '"latest",false' | jq -r .number)" "$(printf '0x%x' "$head")" "reth's head after $what (it went back)"
}
DEPOSITED=0
# <label>: U deposits 10 TKB and claims 10 wTKB.
deposit() {
  local made id before new=""
  before=$(probe DepositRequest | jq -c '.contracts | keys')
  made=$(canton deposit "$1" "$U_ADDR" 10); id=$(jq -r .depositId <<<"$made")
  evm claim u "$id" "$WTKB" 10 | jq -r .tx > /dev/null
  DEPOSITED=$((DEPOSITED + 1))
  for _ in $(seq 1 30); do   # the request reaches the operator's participant a moment after the depositor's commit
    new=$(probe DepositRequest | jq -c --argjson b "$before" '.contracts | keys - $b')
    [ "$new" = "[]" ] || break
    sleep 1
  done
  [ "$new" != "[]" ] || fail "the request of $1 did not reach the operator's participant"
}
U_ADDR=$(jq -r .u "$DEMO/addresses.json")
CHAIN_ID=$(chain | jq -r .chainId)

step "stage 1: the chain on 0.8.0, under the PLONK key A"
is "$(chain | jq -r .package)" "$OLD" "the package the chain contract was made under"
canton upload-dars >/dev/null
canton setup >/dev/null
evm deploy | jq -r .tx > /dev/null
made=$(evm register v "Wrapped TKB" wTKB); WTKB=$(jq -r .token <<<"$made")
block_under "$OLD" 1 0 "the setup block under 0.8.0"
canton register-token "$WTKB" >/dev/null
canton accept u >/dev/null
deposit dep-1
block_under "$OLD" 2 1 "the first deposit's block under 0.8.0"
is "$(chain | jq -r .hashChain)" null "the hash chain under 0.8.0 (it has none)"

step "stage 2: 0.9.0 on every participant (check, upload not vetted, vet with a dry run first); the builder pinned to it, with PLONK"
step_on() {   # <participant port> <step> [--dry-run]: network/external/setup.py --package-step on one participant, which has no login here
  local port=$1; shift
  CZE_LEDGER_NO_AUTH=1 python3 "$ROOT/network/external/setup.py" --ledger-url "http://127.0.0.1:$port" --dar "$NEW_DAR" --package-step "$@" 2> "$WORK/setup.err" \
    || { cat "$WORK/setup.err" >&2; fail "setup.py --package-step $* on $port failed"; }
}
for port in 7575 7576 7577; do   # operator, confirmer, users
  r=$(step_on "$port" check); jq -e --arg p "$NEW" '.step == "check" and .valid == true and .packageId == $p' <<<"$r" >/dev/null || fail "check on $port: $r"
  r=$(step_on "$port" upload); jq -e '.uploaded == true and .vetted == false' <<<"$r" >/dev/null || fail "upload on $port: $r"
  r=$(step_on "$port" vet --dry-run); jq -e '.dryRun == true' <<<"$r" >/dev/null || fail "dry run on $port: $r"
  r=$(step_on "$port" upload); jq -e '.vetted == false' <<<"$r" >/dev/null || fail "the dry run vetted the package on $port: $r"
  r=$(step_on "$port" vet); jq -e '.dryRun == false and (.synchronizers | to_entries | all(.value == "vetted"))' <<<"$r" >/dev/null || fail "vet on $port: $r"
done
vetted_by() {
  curl -sf -H 'content-type: application/json' --data "{\"packageMetadataFilter\":{\"packageIds\":[\"$NEW\"],\"packageNamePrefixes\":[]},\"topologyStateFilter\":{\"participantIds\":[],\"synchronizerIds\":[]}}" \
    "http://127.0.0.1:7575/v2/package-vetting/list" \
    | jq -r --arg p "$NEW" '[.vettedPackages[]? | select(any(.packages[]?; .packageId == $p)) | .participantId] | unique | length'
}
seen=0
for _ in $(seq 1 30); do seen=$(vetted_by || echo 0); [ "$seen" = 3 ] && break; sleep 1; done
[ "$seen" = 3 ] || fail "after 30 s only $seen of 3 participants list 0.9.0 as vetted"
is "$(chain | jq -r .package)" "$OLD" "the package the chain contract is under after 0.9.0 was vetted (nothing switched)"
deposit dep-2
block_under "$NEW" 3 1 "the block pinned to 0.9.0 (PLONK)" "${ARCHIVE_ARGS[@]}"
is "$(chain | jq -r .hashChain)" null "the hash chain under 0.9.0 with PLONK (none: 0.9.0 behaves as 0.8.0)"
is "$(proof_probe records | jq -r '."3".proofSha256')" null "block 3's proof hash (a PLONK block has none)"
is "$(proof_probe records | jq -r '."3".proofHexLength')" 2688 "block 3's proof in the record (the PLONK proof, as before)"
is "$(find "$FAKE_ARCHIVE_DIR" -type f | wc -l | tr -d ' ')" 0 "the files in the archive after a PLONK block (nothing is archived for it)"
is "$(proof_probe logs)" "[]" "the checkpoint logs before block N"

step "stage 3: T3's way back: the builder pinned to 0.8.0 commits the next block, and forward again"
deposit dep-3
block_under "$OLD" 4 1 "the block pinned back to 0.8.0"
deposit dep-4
block_under "$NEW" 5 1 "the block pinned to 0.9.0 again (PLONK)" "${ARCHIVE_ARGS[@]}"
is "$(proof_probe records | jq -r '[.[] | select(.proofSha256 != null)] | length')" 0 "the records with a proof hash before the switch"

program_step() {   # <participant port> <propose|accept> [--dry-run]: network/external/setup.py --program-step on one participant (the program of P_VK and P_RC)
  local port=$1 step=$2; shift 2
  CZE_LEDGER_NO_AUTH=1 python3 "$ROOT/network/external/setup.py" --ledger-url "http://127.0.0.1:$port" --program-step "$step" --program-vk "$P_VK" --root-c "$P_RC" --rules-hash "$RULES" "$@" 2> "$WORK/setup.err" \
    || { cat "$WORK/setup.err" >&2; fail "setup.py --program-step $step on $port failed"; }
}
# <vk> <root>: the chain's program becomes this one (the operator proposes, the confirmer accepts after a dry run; the chain has no change delay yet).
switch_program() {
  local r=""
  P_VK=$1; P_RC=$2
  r=$(program_step 7575 propose); jq -e '.submitted == true' <<<"$r" >/dev/null || fail "the program proposal: $r"
  for _ in $(seq 1 30); do   # the proposal reaches the confirmer's participant a moment after the operator's commit
    r=$(program_step 7576 accept --dry-run 2>/dev/null) && break
    r=""; sleep 1
  done
  jq -e '.step == "accept" and .dryRun == true and .submitted == false' <<<"$r" >/dev/null || fail "the dry run of the program acceptance: $r"
  r=$(program_step 7576 accept); jq -e '.submitted == true' <<<"$r" >/dev/null || fail "the program acceptance: $r"
  is "$(chain | jq -r '.programVK + "/" + .rootC')" "$1/$2" "the program the chain holds after the acceptance"
}

step "stage 4: the switch at block 6 rehearsed and rolled back before block 6 (the PLONK range and the STARK range, the program B, then A again)"
stand_ins --key "$VK_A:$RC_A:plonk@..6" --key "$VK_B:$RC_B:stark@6.."
switch_program "$VK_B" "$RC_B"
is "$(head_number)" 5 "Canton's head at the rehearsal (no block was made)"
stand_ins --key "$VK_A:$RC_A:plonk"
switch_program "$VK_A" "$RC_A"
is "$(chain | jq -r .hashChain)" null "the hash chain after the rollback"
is "$(head_number)" 5 "Canton's head after the rollback"

step "stage 5: a shadow run beside the live blocks: the builder's run with --shadow-prover (the scratch sidecar's put route and verify3), block 6 with PLONK"
deposit dep-5
background run-builder env CZE_GENESIS="$CZE_STATE_DIR/genesis.json" CZE_LEDGER_USER=builder CZE_BUILDER_PARTY="$BUILDER_PARTY" CZE_FEE_RECIPIENT=0x0000000000000000000000000000000000000fee \
  "$PY" "$ROOT/builder/builder.py" run --package-id "$NEW" --read-as "$OPERATOR_PARTY" --read-as "$GATEWAY_PARTY" --disclosed "$DEMO/disclosed.json" "${ARCHIVE_ARGS[@]}" \
  --shadow-prover shadow=http://shadow-pool.invalid:7003 --shadow-every 1 --shadow-sidecar-put-url http://127.0.0.1:9186 --shadow-sidecar-verify-url http://127.0.0.1:7011
journal() { cat "$CZE_STATE_DIR"/builder/journal/*.jsonl 2>/dev/null || true; }
for _ in $(seq 1 180); do
  [ "$(head_number)" = 6 ] && [ "$(journal | jq -c 'select(.event == "shadow_ok" or .event == "shadow_fail")' | wc -l | tr -d ' ')" -ge 1 ] && break
  kill -0 "$(cat "$NET/run-builder.pid")" 2>/dev/null || fail "the run builder stopped"
  sleep 1
done
stop_background run-builder
is "$(head_number)" 6 "Canton's head after the run builder's block"
is "$(journal | jq -c 'select(.event == "shadow_fail")' | wc -l | tr -d ' ')" 0 "the shadow failures ($(journal | jq -c 'select(.event == "shadow_fail")' | head -n 1))"
shadow_ok=$(journal | jq -c 'select(.event == "shadow_ok")' | head -n 1)
jq -e '.number == 6 and (.sha256 | length) == 64' <<<"$shadow_ok" >/dev/null || fail "the shadow did not verify block 6: $shadow_ok"
SHADOW_SHA=$(jq -r .sha256 <<<"$shadow_ok")
[ -f "$FAKE_ARCHIVE_DIR/shadow/${SHADOW_SHA:0:2}/$SHADOW_SHA" ] || fail "the shadow proof is not in the archive's shadow location"
[ ! -e "$FAKE_ARCHIVE_DIR/leaf/${SHADOW_SHA:0:2}/$SHADOW_SHA" ] || fail "the shadow proof is in the archive's leaf location"
curl -sf "http://127.0.0.1:9186/api/v1/proof/$SHADOW_SHA" | cmp - "$FAKE_ARCHIVE_DIR/shadow/${SHADOW_SHA:0:2}/$SHADOW_SHA" || fail "the scratch sidecar does not hold the shadow proof"
is "$(grep -c '^7011 verify3 ' "$FAKE_LOG" || true)" 1 "the verify3 calls on the scratch sidecar"
is "$(grep -cE '^80(85|86) verify3 ' "$FAKE_LOG" || true)" 0 "the verify3 calls on the live sidecars (the shadow is nothing Canton checks)"
is "$(proof_probe records | jq 'length')" 6 "the block records (one per block: the shadow sent no Advance)"
is "$(proof_probe records | jq -r '."6".proofSha256')" null "block 6's proof hash (it is a PLONK block)"
is "$(chain | jq -r .hashChain)" null "the hash chain after the shadow run"

step "stage 6: the switch at N = 8: block 7 through the PLONK pool, then block 8 through the STARK pool, first refused on old pins, then committed"
deposit dep-6
block_under "$NEW" 7 1 "block 7 (N-1), PLONK" "${ARCHIVE_ARGS[@]}" "${POOLS[@]}"
is "$(tail -n 1 "$DEMO_PROVE_LOG")" "http___plonk_pool_invalid_7001 plonk" "the prover job of block 7 (the PLONK pool's coordinator, kind plonk)"
HEAD7=$(rpc eth_getBlockByNumber '"latest",false' | jq -r .hash)
deposit dep-7
switch_program "$VK_B" "$RC_B"   # the chain's program is the STARK pair from here; the sidecars are still on the old pins
is "$(head_number)" 7 "Canton's head at the program change"
LEAVES_BEFORE=$(find "$FAKE_ARCHIVE_DIR/leaf" -type f | wc -l | tr -d ' ')
refused "$NEW" 7 "block 8 with the sidecars on the old pins" "the proof was made by another program or ZisK release" "${ARCHIVE_ARGS[@]}" "${POOLS[@]}" --stark-from 8
is "$(chain | jq -r .hashChain)" null "the hash chain after the refused block 8 (a delay, no wrong commit)"
is "$(proof_probe logs)" "[]" "the checkpoint logs after the refused block 8"
is "$(( $(find "$FAKE_ARCHIVE_DIR/leaf" -type f | wc -l | tr -d ' ') - LEAVES_BEFORE ))" 1 "the proofs the refused block put in the archive (the put comes before the Advance)"
sleep 2   # the block is built again a moment later: its hash is another, so its archive names are new
stand_ins --key "$VK_A:$RC_A:plonk@..8" --key "$VK_B:$RC_B:stark@8.."
block_under "$NEW" 8 1 "block 8 (N), STARK" "${ARCHIVE_ARGS[@]}" "${POOLS[@]}" --stark-from 8
is "$(tail -n 1 "$DEMO_PROVE_LOG")" "http___stark_pool_invalid_7002 stark" "the prover job of block 8 (the STARK pool's coordinator, kind stark)"
[ "$(grep -c 'plonk_pool_invalid_7001 stark' "$DEMO_PROVE_LOG" || true)" = 0 ] || fail "a STARK block was proven through the PLONK pool"
[ "$(grep -c 'stark_pool_invalid_7002 plonk' "$DEMO_PROVE_LOG" || true)" = 0 ] || fail "a PLONK block was proven through the STARK pool"
HASH8=$(jq -r .blockHash <<<"$BLOCK_OUT"); HASH8=${HASH8#0x}
r=$(proof_probe records | jq -c '."8"')
SHA8=$(jq -r .proofSha256 <<<"$r")
jq -e '.proofSha256 != null and .proofHexLength == 0' <<<"$r" >/dev/null || fail "the record of block 8 has no proof hash or has a proof: $r"
is "$(sha256 "$FAKE_ARCHIVE_DIR/leaf/${SHA8:0:2}/$SHA8")" "$SHA8" "the archived proof's SHA-256 against the hash on Canton"
manifest=$FAKE_ARCHIVE_DIR/blocks/$CHAIN_ID/8-$HASH8.json
[ -f "$manifest" ] || fail "no manifest $manifest"
jq -e --arg s "$SHA8" --arg v "$VK_B" --arg r "$RC_B" '.proofSha256 == $s and .kind == "leaf" and .programVK == $v and .rootC == $r' "$manifest" >/dev/null || fail "the manifest of block 8: $(cat "$manifest")"
SEED=$(lines chain-seed "$CHAIN_ID" "${HEAD7#0x}")
LINK8=$(lines chain-link "$SEED" "$HASH8")
is "$(chain | jq -r .hashChain)" "$LINK8" "the chain's hash chain after block 8 (the seed from block 7's hash, then block 8's hash)"
is "$(jq -r .hashChain <<<"$r")" "$LINK8" "the hash chain in the record of block 8"
is "$(chain | jq -r '.programVK + "/" + .rootC')" "$VK_B/$RC_B" "the program the chain holds after block 8"
logs=$(proof_probe logs)
jq -e --arg seed "$SEED" 'length == 1 and .[0].startNumber == "8" and .[0].lastNumber == "7" and .[0].lastHashChain == $seed and (.[0].foldKeys | length) == 0' <<<"$logs" >/dev/null || fail "the checkpoint log after block 8: $logs"
grep -q " store $SHA8\$" "$FAKE_LOG.proofs" || fail "verify3 of block 8 did not find the proof in the sidecar's store (the builder's push)"

step "stage 7: after N: a PLONK block refused by Daml and by the sidecar, verify3 with no source, Canton's line read by the real sidecar, a missed push, and the hash chain"
deposit dep-8
BUILDER=("$ROOT/tests/demo_proof_plonk_builder.py")
refused "$NEW" 8 "a PLONK block 9 from a builder that sends one" "a block after the switch must carry its proof's hash" "${ARCHIVE_ARGS[@]}"
BUILDER=("$ROOT/builder/builder.py")
# The sidecar side: the same block as a PLONK block, to the stand-in and to the real sidecar (which lists only the STARK range, so it needs no proof to say so).
[ -s "$LINES_DIR/verify3-8.line" ] || fail "no verify3 line of block 8 was kept"
{ read -r HEADER8; read -r TXS8; } < <(lines header-of "$(cat "$LINES_DIR/verify3-8.line")")
PLONK_LINE=$(lines verify2-plonk "$VK_A" "$RC_A" "$HEADER8" "$TXS8")
WANT="no a PLONK proof is not accepted for a block in a STARK range"
is "$(ask 8085 verify2 "$PLONK_LINE")" "$WANT" "a PLONK proof of block 8 asked of the stand-in (PLONK range to 8, STARK range from 8)"
real_sidecar fx-f 9285 none --key "$VK_B:$RC_B:1.4.0-stark@8.."
is "$(ask 9285 verify2 "$PLONK_LINE")" "$WANT" "a PLONK proof of block 8 asked of the real sidecar (a STARK range from 8)"
stop_background fx-f
# verify3 with no source: a proof hash that nothing holds.
NOSRC=$(lines verify3 "$(printf 'ab%.0s' $(seq 32))" "$HEADER8" "$TXS8")
is "$(ask 8085 verify3 "$NOSRC")" "no the proof is not available" "verify3 of a proof nothing holds, asked of the stand-in"
is "$(ask 9085 verify3 "$NOSRC")" "no the proof is not available" "verify3 of a proof nothing holds, asked of the real sidecar"
# Canton's own line for block 8 on the real sidecar: it reads the line, finds the proof in its store by the hash (the builder pushed it), and stops at the
# cryptographic check, which a stand-in proof cannot pass.
is "$(ask 9085 verify3 "$(cat "$LINES_DIR/verify3-8.line")")" "no the proof does not verify" "the line Canton sent for block 8, on the real sidecar (found by its hash, refused as a stand-in proof)"
# A missed push: the push URL answers nothing, so the sidecar's store has not the proof and the sidecar pulls it from the archive.
block_under "$NEW" 9 1 "block 9 with the push missed" "${DEAD_PUSH_ARGS[@]}" "${POOLS[@]}"
SHA9=$(proof_probe records | jq -r '."9".proofSha256')
grep -q " pull $SHA9\$" "$FAKE_LOG.proofs" || fail "verify3 of block 9 did not pull the proof from the archive"
[ "$(grep -c " store $SHA9\$" "$FAKE_LOG.proofs" || true)" = 0 ] || fail "block 9's proof was in the store though its push was missed"
# Block 10 with its push, and the hash chain from the seed through blocks 8 to 10.
deposit dep-9
block_under "$NEW" 10 1 "block 10" "${ARCHIVE_ARGS[@]}" "${POOLS[@]}"
records=$(proof_probe records)
LINK=$LINK8
for n in 9 10; do
  hash=$(rpc eth_getBlockByNumber "\"$(printf '0x%x' "$n")\",false" | jq -r .hash); LINK=$(lines chain-link "$LINK" "${hash#0x}")
  is "$(jq -r --arg n "$n" '.[$n].hashChain' <<<"$records")" "$LINK" "the hash chain in the record of block $n"
  sha=$(jq -r --arg n "$n" '.[$n].proofSha256' <<<"$records")
  is "$(sha256 "$FAKE_ARCHIVE_DIR/leaf/${sha:0:2}/$sha")" "$sha" "the archived proof of block $n against the hash on Canton"
done
is "$(chain | jq -r .hashChain)" "$LINK" "the chain's hash chain after block 10"
is "$(jq -r '[.[] | select(.proofSha256 != null)] | length' <<<"$records")" 3 "the records with a proof hash (blocks 8 to 10)"
is "$(jq -r '[.[] | select(.proofSha256 == null and .proofHexLength == 2688)] | length' <<<"$records")" 7 "the records with a PLONK proof (blocks 1 to 7)"

step "stage 8: the checkpoint log's change delay: the accept names the log from block N, and the accept without it is refused"
PARTICIPANT_CONFIRMER=http://127.0.0.1:7576
delay_step() {   # <participant port> <propose|accept> <seconds> [--dry-run]: network/external/setup.py --change-delay-step on one participant
  local port=$1 step=$2 seconds=$3; shift 3
  CZE_LEDGER_NO_AUTH=1 python3 "$ROOT/network/external/setup.py" --ledger-url "http://127.0.0.1:$port" --change-delay-step "$step" --delay-seconds "$seconds" "$@" 2> "$WORK/setup.err" \
    || { cat "$WORK/setup.err" >&2; fail "setup.py --change-delay-step $step $seconds $* on $port failed"; }
}
accept_when_ready() {   # <setup.py arguments>: an accept on the confirmer's participant, tried again each second while the proposal has not reached it or its wait is not over (60 s at most)
  local out
  for _ in $(seq 1 60); do
    if out=$(CZE_LEDGER_NO_AUTH=1 python3 "$ROOT/network/external/setup.py" --ledger-url "$PARTICIPANT_CONFIRMER" "$@" 2> "$WORK/setup.err"); then echo "$out"; return 0; fi
    grep -q "may be accepted from\|is on this participant\|no proposal" "$WORK/setup.err" || { cat "$WORK/setup.err" >&2; return 1; }
    sleep 1
  done
  cat "$WORK/setup.err" >&2; return 1
}
r=$(delay_step 7575 propose 3); jq -e '.submitted == true' <<<"$r" >/dev/null || fail "the delay proposal: $r"
r=$(accept_when_ready --change-delay-step accept --delay-seconds 3); jq -e '.submitted == true' <<<"$r" >/dev/null || fail "the delay acceptance (with the log): $r"
is "$(chain | jq -r .changeDelay)" 3000000 "the chain's change delay after the accept that names the log"
is "$(proof_probe logs | jq -r '.[0].changeDelay')" 3000000 "the log's copy of the delay, set in the same transaction"
r=$(delay_step 7575 propose 0); jq -e '.submitted == true and .changeDelaySeconds == 3' <<<"$r" >/dev/null || fail "the proposal that takes the delay away: $r"
sleep 4   # the 3 s wait of the proposal is over, so a refusal below is the missing log's and not the wait's
r=$(proof_probe accept-no-log)
jq -e '.refused != null and (.refused | contains("the chain has a checkpoint log: name it"))' <<<"$r" >/dev/null || fail "the accept with no log was not refused for it: $r"
is "$(chain | jq -r .changeDelay)" 3000000 "the chain's change delay after the refused accept"
r=$(accept_when_ready --change-delay-step accept --delay-seconds 0); jq -e '.submitted == true' <<<"$r" >/dev/null || fail "the acceptance that takes the delay away: $r"
is "$(chain | jq -r .changeDelay)" null "the chain's change delay after it was taken away"
is "$(proof_probe logs | jq -r '.[0].changeDelay')" null "the log's copy of the delay after it was taken away"
deposit dep-10
block_under "$NEW" 11 1 "block 11, after the delay changes" "${ARCHIVE_ARGS[@]}" "${POOLS[@]}"
LINK=$(lines chain-link "$LINK" "$(jq -r .blockHash <<<"$BLOCK_OUT" | sed 's/^0x//')")
is "$(chain | jq -r .hashChain)" "$LINK" "the chain's hash chain after block 11"
is "$(evm wrapped "$WTKB" "$U_ADDR" finalized | jq -c .)" "{\"balance\":\"$((DEPOSITED * 10)).0\",\"supply\":\"$((DEPOSITED * 10)).0\"}" "U's wTKB after block 11 (every deposit settled once)"
echo "PASS: 0.9.0 was vetted and run with PLONK, the way back to 0.8.0 and forward worked; the switch was rehearsed and rolled back, a shadow ran with no Advance, and the switch at block 8 refused block 8 on old pins and committed it under the STARK pair through the STARK pool with its proof hash on Canton, the hash chain and the checkpoint log set; a PLONK block was refused by Daml and by the sidecar, verify3 with no source said the proof is not available, a missed push was pulled, and the checkpoint log's change delay named the log from N and refused the accept without it; the real sidecar checked the real Blake3 STARKs"
