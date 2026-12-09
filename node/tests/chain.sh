#!/usr/bin/env bash
# The node image on a local chain, started only through network/reth/launch.sh (peer discovery off, no peers) and checked with network/reth/check.sh.
# OSTIA_NODE_IMAGE names the image (a local tag or a digest); the script copies launch.sh's folder and gives the copy's PINS that image as RETH_IMAGE.
#   1. the chain starts on the genesis without ostiaMlDsa, two blocks follow, and 0x12, 0x13 and 0x14 are plain accounts (a call succeeds and returns nothing);
#   1b. the node's pool takes a type 2 transaction (eth_sendRawTransaction);
#   2. the genesis gets ostiaMlDsa (time T) and the node restarts on the old data through launch.sh (CZE_PERSIST=1 CZE_RESUME=1): the head and the genesis
#      hash are the same;
#   3. a block at T-1: the three addresses are still plain accounts, in a call and in a transaction, and every vector's call costs what a call to 0x15 costs
#      (all cold, nothing warm);
#   4. a block at T (the block time is the switch): every vector of 0x12 and 0x13 in the core crate's file gives its word, its gas is the least that passes
#      (one less fails the call) and the call costs exactly its gas plus the warm access, 0x14 is not served (its vectors meet a plain account), and a transaction
#      in that block gets the same answer;
#   5. time87 and base87 are added (T87 above T) and the node restarts on the old data: the head and the genesis hash are the same, and 0x14 is still a plain
#      account at the head and in a block at T87-1, in a call and in a transaction;
#   6. a block at T87: every vector of all three addresses gives its word and its gas, and a transaction in that block gets the answer of a valid -87 signature;
#      the same after a restart;
#   6b. ostiaFrames is added (TF above T87) and the node restarts on the old data: the head and the genesis hash are the same; a block at TF-1 that is offered an ML-DSA-65
#      send (a type 0x06 transaction through the test account, tests/frame-send.json) holds no transaction; a block at TF holds it, and the RPC's transaction, receipt
#      (type 0x6, the payer, the frames' own receipts, the cumulative gas the node's own executor gives) and block, the sender's nonce and the app's storage are as
#      expected; the same after a restart, from the database.
#   6b2. the pool: before the rule set's time it refuses a type 0x06 send; from it the pool takes one through eth_sendRawTransaction (a broken signature and a second pending
#      nonce are refused, and so are a send whose VERIFY frame cannot run in the gas it declares and a fresh sender's send that names an account with a balance as its sponsor:
#      the pool simulates the validation prefix), the node's payload builder (a forkchoice update with attributes, engine_getPayloadV5) builds a block that holds it, and the RPC's
#      transaction, receipt and block are as expected, the same after a restart. Two sends with an expiry frame are taken: the builder's call (testing_buildBlockV1 with the list
#      of transactions) leaves the first out of three blocks after its deadline and the pool drops it; the second is dropped when a block after its deadline becomes the head.
#   6b3. the node's own pool settings apply to a type 0x06 send: with --txpool.minimum-priority-fee above its tip the pool refuses it, with --rpc.txfeecap below its max_fee it
#      refuses it, and with neither it takes it (the node restarts through launch.sh each time).
#   6c. eth_config (EIP-7910) answers on the image, as it does on reth's own.
#   6d. the binary's other commands run on the node: with the node stopped, `re-execute` runs every block on the data (the type 0x06 block, whose rows only the node's own
#      primitives decode, and the blocks with the ML-DSA precompiles) and succeeds (tests/offline.sh: no network, no port).
#   7. a genesis with a partial ostiaMlDsa, with time87 and no base87, with base87 and no time87, with time87 below time, or with an ostiaFrames rule set that lacks a
#      key, stops the node at its start.
# Every start goes through launch.sh and network/reth/check.sh, which fails unless the node runs with peer discovery off and no peers (the flags of the hard rule).
# Needs Docker, curl, jq and Python 3 with the packages in demo/requirements.txt (eth-account, websockets): PYTHON names that Python.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck disable=SC1091
. "$ROOT/PINS"
: "${OSTIA_NODE_IMAGE:?set OSTIA_NODE_IMAGE to the image to test}"
PY=${PYTHON:-python3}
WORK=$(mktemp -d)
export RETH_CONTAINER=${RETH_CONTAINER:-cze-reth-node}
export RETH_HTTP_PORT=${RETH_HTTP_PORT:-18845}
export RETH_WS_PORT=${RETH_WS_PORT:-18846}
export RETH_ENGINE_PORT=${RETH_ENGINE_PORT:-18851}
STATE=$WORK/state
VECTORS=${VECTORS:-$HERE/../../guest/mldsa/vectors/mldsa.json}
# The vectors are the core crate's file, the one the guest adapter replays too: use no other.
have=$(sha256sum "$VECTORS" | cut -d' ' -f1)
[ "$have" = "$MLDSA_VECTORS_SHA256" ] || { echo "FAIL: $VECTORS is not the file PINS records (MLDSA_VECTORS_SHA256): $have" >&2; exit 1; }
T=2000
T87=3000
TF=4000

cleanup() {
  local status=$?
  [ "$status" = 0 ] || docker logs --tail 40 "$RETH_CONTAINER" >&2 2>&1 || true
  CZE_STATE_DIR=$STATE/reth "$WORK/repo/network/reth/stop.sh" --wipe-persistent >/dev/null 2>&1 || true
  rm -rf "$WORK"
  return 0
}
trap cleanup EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }
rpc() { curl -sf -H 'content-type: application/json' \
  --data "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"$1\",\"params\":[${2:-}]}" "http://127.0.0.1:$RETH_HTTP_PORT" | jq -r .result; }
wait_for_node() { for _ in $(seq 1 90); do rpc eth_chainId >/dev/null 2>&1 && return 0; sleep 1; done; fail "the node does not answer"; }
chain() { "$PY" "$HERE/chain.py" "$@"; }
launch() { env CZE_STATE_DIR="$STATE/reth" CZE_PERSIST=1 "$@" "$WORK/repo/network/reth/launch.sh" >/dev/null; wait_for_node; "$WORK/repo/network/reth/check.sh" "$RETH_CONTAINER"; }

# The scripts of the repository with the image under test as the node's image.
mkdir -p "$WORK/repo"
cp -R "$ROOT/network" "$ROOT/gateway" "$WORK/repo/"
rm -rf "$WORK/repo/gateway/tests"
sed -E "s|^RETH_IMAGE=.*|RETH_IMAGE=$OSTIA_NODE_IMAGE|" "$ROOT/PINS" > "$WORK/repo/PINS"
grep -q "^RETH_IMAGE=$OSTIA_NODE_IMAGE\$" "$WORK/repo/PINS" || fail "could not put the image into PINS"

echo "--- 1. no ostiaMlDsa: stock behaviour"
chain genesis "$STATE"
# make-state.sh takes the genesis from CZE_GENESIS_FILE and refuses one whose chain settings differ from network/genesis.json's.
launch CZE_GENESIS_FILE="$STATE/genesis.json"
[ "$(rpc eth_chainId)" = "$(printf '0x%x' "$CHAIN_ID")" ] || fail "wrong chain id"
chain build "$STATE" 100
chain build "$STATE" 1000
chain vectors "$VECTORS" inactive
echo "--- 1b. the pool takes a stock transaction"
chain pool-check "$STATE"
GEN=$(rpc eth_getBlockByNumber '"0x0",false' | jq -r .hash)
HEAD=$(rpc eth_getBlockByNumber '"latest",false' | jq -r '.number + " " + .hash')
echo "genesis $GEN, head $HEAD"

echo "--- 2. the field is added and the node restarts on the old data"
CZE_STATE_DIR=$STATE/reth "$WORK/repo/network/reth/stop.sh" --keep-data
chain add-field "$STATE/reth/genesis.json" "$T"
launch CZE_RESUME=1
[ "$(rpc eth_getBlockByNumber '"0x0",false' | jq -r .hash)" = "$GEN" ] || fail "the genesis hash changed"
[ "$(rpc eth_getBlockByNumber '"latest",false' | jq -r '.number + " " + .hash')" = "$HEAD" ] || fail "the head changed"

echo "--- 3. a block at T-1: still stock"
D13=$("$PY" -c 'import sys; sys.path.insert(0, sys.argv[1]); import probe; print(probe.calldata(0x13, 10_000_000, bytes(6000)).hex())' "$HERE")
chain build "$STATE" $((T - 1)) "$D13" | tee "$WORK/b1.txt"
grep -qE 'slots \(success, return size, word, gas\) \[1, 0, 0, [0-9]+\]' "$WORK/b1.txt" || fail "0x13 was not a plain account in a transaction at T-1"
chain vectors "$VECTORS" inactive

echo "--- 4. a block at T: the switch"
# A valid -65 vector of 32 bytes goes in as a transaction in the block at T.
TXVEC=$("$PY" - "$VECTORS" "$HERE" <<'PY'
import json, sys
sys.path.insert(0, sys.argv[2]); import probe
doc = json.load(open(sys.argv[1]))
v = next(v for v in doc["vectors"] if v["addr"] == "0x13" and v["output"].endswith("1") and len(v["input"]) // 2 == 5261 + 32)
print(probe.calldata(0x13, 1_000_000, bytes.fromhex(v["input"])).hex())
PY
)
chain build "$STATE" "$T" "$TXVEC" | tee "$WORK/b2.txt"
grep -qE 'slots \(success, return size, word, gas\) \[1, 32, 1, [0-9]+\]' "$WORK/b2.txt" || fail "0x13 did not answer a valid signature in a transaction at T"
chain vectors "$VECTORS" active
# The same history on the old data again: the node restarts (same image, same genesis) and still answers the same.
CZE_STATE_DIR=$STATE/reth "$WORK/repo/network/reth/stop.sh" --keep-data
launch CZE_RESUME=1
chain vectors "$VECTORS" active
HEAD2=$(rpc eth_getBlockByNumber '"latest",false' | jq -r '.number + " " + .hash')

echo "--- 5. time87 and base87 are added and the node restarts on the old data"
CZE_STATE_DIR=$STATE/reth "$WORK/repo/network/reth/stop.sh" --keep-data
chain add-level87 "$STATE/reth/genesis.json" "$T87"
launch CZE_RESUME=1
[ "$(rpc eth_getBlockByNumber '"0x0",false' | jq -r .hash)" = "$GEN" ] || fail "the genesis hash changed with time87"
[ "$(rpc eth_getBlockByNumber '"latest",false' | jq -r '.number + " " + .hash')" = "$HEAD2" ] || fail "the head changed with time87"
chain vectors "$VECTORS" active
D14=$("$PY" -c 'import sys; sys.path.insert(0, sys.argv[1]); import probe; print(probe.calldata(0x14, 10_000_000, bytes(8000)).hex())' "$HERE")
chain build "$STATE" $((T87 - 1)) "$D14" | tee "$WORK/b3.txt"
grep -qE 'slots \(success, return size, word, gas\) \[1, 0, 0, [0-9]+\]' "$WORK/b3.txt" || fail "0x14 was not a plain account in a transaction at T87-1"
chain vectors "$VECTORS" active

echo "--- 6. a block at T87: 0x14 is served"
# A valid -87 vector of 32 bytes goes in as a transaction in the block at T87.
TX87=$("$PY" - "$VECTORS" "$HERE" <<'PY'
import json, sys
sys.path.insert(0, sys.argv[2]); import probe
doc = json.load(open(sys.argv[1]))
v = next(v for v in doc["vectors"] if v["addr"] == "0x14" and v["output"].endswith("1") and len(v["input"]) // 2 == 7219 + 32)
print(probe.calldata(0x14, 1_000_000, bytes.fromhex(v["input"])).hex())
PY
)
chain build "$STATE" "$T87" "$TX87" | tee "$WORK/b4.txt"
grep -qE 'slots \(success, return size, word, gas\) \[1, 32, 1, [0-9]+\]' "$WORK/b4.txt" || fail "0x14 did not answer a valid signature in a transaction at T87"
chain vectors "$VECTORS" active87
CZE_STATE_DIR=$STATE/reth "$WORK/repo/network/reth/stop.sh" --keep-data
launch CZE_RESUME=1
chain vectors "$VECTORS" active87

echo "--- 6b. ostiaFrames: the type 0x06 is left out before its time and runs from it"
HEAD6=$(rpc eth_getBlockByNumber '"latest",false' | jq -r '.number + " " + .hash')
CZE_STATE_DIR=$STATE/reth "$WORK/repo/network/reth/stop.sh" --keep-data
chain add-frames "$STATE/reth/genesis.json" "$TF"
launch CZE_RESUME=1
[ "$(rpc eth_getBlockByNumber '"0x0",false' | jq -r .hash)" = "$GEN" ] || fail "the genesis hash changed with ostiaFrames"
[ "$(rpc eth_getBlockByNumber '"latest",false' | jq -r '.number + " " + .hash')" = "$HEAD6" ] || fail "the head changed with ostiaFrames"
echo "--- 6b2. the pool refuses the type before its time"
chain pool-refuse
chain frame-block "$STATE" $((TF - 1)) 0
chain frame-block "$STATE" "$TF" 1
echo "--- 6b2. the pool takes a type 0x06 send and the payload builder builds a block with it"
chain pool-block "$STATE" $((TF + 1))
CZE_STATE_DIR=$STATE/reth "$WORK/repo/network/reth/stop.sh" --keep-data
launch CZE_RESUME=1
chain frame-check
chain frame-check pool
chain vectors "$VECTORS" active87
echo "--- 6b3. the node's own pool settings apply to a type 0x06 send"
CZE_STATE_DIR=$STATE/reth "$WORK/repo/network/reth/stop.sh" --keep-data
launch CZE_RESUME=1 CZE_RETH_MIN_TIP_WEI=1000
chain policy-check tip
CZE_STATE_DIR=$STATE/reth "$WORK/repo/network/reth/stop.sh" --keep-data
launch CZE_RESUME=1 CZE_RETH_TXFEECAP=0.001
chain policy-check cap
CZE_STATE_DIR=$STATE/reth "$WORK/repo/network/reth/stop.sh" --keep-data
launch CZE_RESUME=1
chain policy-check none
echo "--- 6c. eth_config answers"
chain config-check

echo "--- 6d. re-execute reads the stored blocks, the frame block too, and runs them on the node's EVM"
CZE_STATE_DIR=$STATE/reth "$WORK/repo/network/reth/stop.sh" --keep-data
REEXEC_LOG=$("$HERE/offline.sh" "$OSTIA_NODE_IMAGE" "$STATE/reth" re-execute --from 1 2>&1) || { echo "$REEXEC_LOG" >&2; fail "re-execute failed on the node's data"; }
grep -q 'Re-executed successfully' <<<"$REEXEC_LOG" || { echo "$REEXEC_LOG" >&2; fail "re-execute did not report success"; }

# A genesis the node must refuse at its start: the file is edited, the node is started on it and must stop, naming the field (ostiaMlDsa unless a second argument says another).
refused() { # what the genesis has, the field the node's stop names
  CZE_STATE_DIR=$STATE/reth CZE_PERSIST=1 CZE_RESUME=1 "$WORK/repo/network/reth/launch.sh" >/dev/null
  sleep 8
  [ "$(docker inspect -f '{{.State.Running}}' "$RETH_CONTAINER")" = false ] || fail "the node runs on $1"
  # Read the logs first: under pipefail, `docker logs | grep -q` fails when grep stops at its first match and docker logs is cut off.
  STOP_LOGS=$(docker logs "$RETH_CONTAINER" 2>&1) || true
  grep -q "${2:-ostiaMlDsa}" <<<"$STOP_LOGS" || fail "the node's stop on $1 does not name ${2:-ostiaMlDsa}"
  CZE_STATE_DIR=$STATE/reth "$WORK/repo/network/reth/stop.sh" --keep-data
}
cp "$STATE/reth/genesis.json" "$WORK/genesis.good.json"

echo "--- 7. a partial ostiaMlDsa, a level alone, or a level before the time stops the node"
CZE_STATE_DIR=$STATE/reth "$WORK/repo/network/reth/stop.sh" --keep-data
chain drop-key "$STATE/reth/genesis.json" perWord
refused "an ostiaMlDsa without perWord"
cp "$WORK/genesis.good.json" "$STATE/reth/genesis.json"
chain drop-key "$STATE/reth/genesis.json" base87
refused "a time87 without base87"
cp "$WORK/genesis.good.json" "$STATE/reth/genesis.json"
chain drop-key "$STATE/reth/genesis.json" time87
refused "a base87 without time87"
cp "$WORK/genesis.good.json" "$STATE/reth/genesis.json"
chain add-level87 "$STATE/reth/genesis.json" $((T - 1))
refused "a time87 below time"
cp "$WORK/genesis.good.json" "$STATE/reth/genesis.json"
chain break-frames "$STATE/reth/genesis.json" mldsa65Gas
refused "an ostiaFrames rule set without mldsa65Gas" ostiaFrames
echo "ok: node chain test"
