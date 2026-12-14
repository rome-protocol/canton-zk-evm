#!/usr/bin/env bash
# End to end, on the build machine, against a scratch node: the load kit's post-quantum frame sends (ML-DSA-65, ML-DSA-87 and SLH-DSA-SHA2-128s) are accepted, run and final in a block, and the explorer's reader accepts each.
#
#   load/mixed/e2e/mldsa-e2e.sh OUT      OSTIA_NODE_IMAGE = the node image (a local tag or a digest); PYTHON = a Python with eth-account and websockets (demo/requirements.txt)
#
# The scratch node is started only through network/reth/launch.sh (peer discovery off, no peers) and network/reth/check.sh runs on it after each start. Its genesis is
# network/genesis.json with one funded key, today's ML-DSA settings at time 1, the frame transaction release (network/mldsa-fields.py release-add) at time 2, so the release is in force from the first block (block times start at 2), and release 2 (release2-add: the SLH-DSA settings and 0x7715)
# at time 3: the seed's own blocks bring the head to time 3 or later before the first send.
# 4 wallets of each kind are seeded and 20 sends of each kind are sent; every receipt must show every frame succeeded. The node image must serve release 2.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
# shellcheck disable=SC1091
. "$ROOT/PINS"
fail() { echo "FAIL: $*" >&2; exit 1; }
: "${OSTIA_NODE_IMAGE:?set OSTIA_NODE_IMAGE to the node image}"
OUT=$(mkdir -p "${1:?usage: mldsa-e2e.sh OUT}" && cd "$1" && pwd)
PY=${PYTHON:-python3}
GAS_LIMIT=30000000
WORK=$OUT/repo STATE=$OUT/state RUN=$OUT/run
export RETH_CONTAINER=cze-reth-lk RETH_HTTP_PORT=18965 RETH_WS_PORT=18966 RETH_ENGINE_PORT=18971 CZE_RETH_TXFEECAP=0
step() { echo "--- $*"; }
wait_for_node() { for _ in $(seq 1 90); do curl -sf -H 'content-type: application/json' --data '{"jsonrpc":"2.0","id":1,"method":"eth_chainId","params":[]}' "http://127.0.0.1:$RETH_HTTP_PORT" > /dev/null 2>&1 && return 0; sleep 1; done; fail "the node does not answer"; }
launch() { env CZE_STATE_DIR="$STATE/reth" CZE_PERSIST=1 "$@" "$WORK/network/reth/launch.sh" > /dev/null; wait_for_node; "$WORK/network/reth/check.sh" "$RETH_CONTAINER"; }
cleanup() {
  local status=$?
  touch "$OUT/STOP"
  [ "$status" = 0 ] || docker logs --tail 40 "$RETH_CONTAINER" >&2 2>&1 || true
  wait 2> /dev/null || true
  CZE_STATE_DIR=$STATE/reth "$WORK/network/reth/stop.sh" --wipe-persistent > /dev/null 2>&1 || true
}
kit() { LOAD_DOCKER_NETWORK=host RUN_DIR=$RUN RPC=http://127.0.0.1:$RETH_HTTP_PORT "$ROOT/load/mixed/run.sh" node "$@"; }

rm -rf "$WORK" "$STATE" "$RUN" "$OUT/STOP"
mkdir -p "$STATE" "$RUN/keys" "$WORK"
trap cleanup EXIT
step "the kit's packages, and a funded key"
docker run --rm --user "$(id -u):$(id -g)" -e HOME=/w/.home -e npm_config_cache=/w/.npm-cache -v "$ROOT/load/mixed:/w" -w /w "$EXPLORER_NODE_IMAGE" npm ci --ignore-scripts --no-audit --no-fund --user-agent="Rome Protocol" > /dev/null
( umask 077; openssl rand -hex 32 > "$RUN/keys/distributor.key" )
FUNDED=$(kit e2e/check.mjs address)
step "the node: first on the repository's own chain config, then with the release at time 2 and release 2 at time 3"
cp -R "$ROOT/network" "$ROOT/gateway" "$WORK/"
rm -rf "$WORK/gateway/tests"
"$PY" "$ROOT/tests/frames/differential/diff.py" pins "$ROOT/PINS" --image "$OSTIA_NODE_IMAGE" --gas-limit "$GAS_LIMIT" > "$WORK/PINS"
jq --arg a "${FUNDED#0x}" '.alloc[$a] = {balance: "0xc9f2c9cd04674edea40000000"}' "$ROOT/network/genesis.json" > "$OUT/genesis.json"
launch CZE_GENESIS_FILE="$OUT/genesis.json"
CZE_STATE_DIR=$STATE/reth "$WORK/network/reth/stop.sh" --keep-data
"$PY" "$ROOT/network/mldsa-fields.py" add "$STATE/reth/genesis.json" --time 1 --base44 39168 --base65 65720 --per-word 42
"$PY" "$ROOT/network/mldsa-fields.py" release-add "$STATE/reth/genesis.json" --time 2
"$PY" "$ROOT/network/mldsa-fields.py" release2-add "$STATE/reth/genesis.json" --time 3
launch CZE_RESUME=1
step "blocks every second or two, and the sends"
"$PY" "$HERE/mine.py" "$STATE" "$OUT/STOP" &
kit e2e/check.mjs send
touch "$OUT/STOP"; wait
step "the explorer's reader on every transaction sent"
docker run --rm --user "$(id -u):$(id -g)" -e HOME=/tmp -e npm_config_cache=/tmp/.npm -v "$ROOT:/repo" -v "$RUN:/run-dir:ro" -w /repo/explorer "$EXPLORER_NODE_IMAGE" \
  sh -c 'npm ci --omit=dev --ignore-scripts --no-audit --no-fund --user-agent="Rome Protocol" > /dev/null && node ../load/mixed/e2e/static.mjs /run-dir/frames.ndjson'
echo "PASS"
