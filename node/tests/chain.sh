#!/usr/bin/env bash
# The node image on a local chain, started only through network/reth/launch.sh (peer discovery off, no peers) and checked with network/reth/check.sh.
# OSTIA_NODE_IMAGE names the image (a local tag or a digest); the script copies launch.sh's folder and gives the copy's PINS that image as RETH_IMAGE.
#   1. the chain starts on the genesis without ostiaMlDsa, two blocks follow, and 0x12, 0x13 and 0x14 are plain accounts (a call succeeds and returns nothing);
#   2. the genesis gets ostiaMlDsa (time T) and the node restarts on the old data through launch.sh (CZE_PERSIST=1 CZE_RESUME=1): the head and the genesis
#      hash are the same;
#   3. a block at T-1: the three addresses are still plain accounts, in a call and in a transaction, and every vector's call costs what a call to 0x15 costs
#      (all cold, nothing warm);
#   4. a block at T (the block time is the switch): every vector of the core crate's file gives its word, its gas is the least that passes (one less fails the call)
#      and the call costs exactly its gas plus the warm access, 0x14 is not served, and a transaction in that block gets the same answer;
#   5. a genesis with a partial ostiaMlDsa stops the node at its start.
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

echo "--- 5. a partial ostiaMlDsa stops the node"
CZE_STATE_DIR=$STATE/reth "$WORK/repo/network/reth/stop.sh" --keep-data
jq '.config.ostiaMlDsa |= del(.perWord)' "$STATE/reth/genesis.json" > "$WORK/g.json" && cp "$WORK/g.json" "$STATE/reth/genesis.json"
CZE_STATE_DIR=$STATE/reth CZE_PERSIST=1 CZE_RESUME=1 "$WORK/repo/network/reth/launch.sh" >/dev/null
sleep 8
[ "$(docker inspect -f '{{.State.Running}}' "$RETH_CONTAINER")" = false ] || fail "the node runs on a partial ostiaMlDsa"
# Not `docker logs | grep -q`: grep -q closes the pipe at its first match, and under pipefail the SIGPIPE to docker makes the pipeline fail on a log that does name ostiaMlDsa.
STOP_LOG=$(docker logs "$RETH_CONTAINER" 2>&1)
grep -q 'ostiaMlDsa' <<< "$STOP_LOG" || fail "the node's stop does not name ostiaMlDsa"
echo "ok: node chain test"
