#!/usr/bin/env bash
# The public RPC's estimate on a real reth: starts reth only through network/reth/launch.sh (peer discovery off), checks it with network/reth/check.sh,
# runs explorer/test/real-reth/public-rpc-estimate.test.ts (which also pays a Quantum Safe account's real code through the faucet) against it (in the pinned Node image), and stops it.
# Needs Docker, curl, jq and openssl. The caller's key is made for this run, kept in a throwaway folder (mode 0600) and deleted at the end.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
set -a
# shellcheck disable=SC1091
. "$ROOT/PINS"
set +a
STATE=$(mktemp -d)
export CZE_STATE_DIR=$STATE/reth
export RETH_CONTAINER=${RETH_CONTAINER:-cze-reth-estimate}
export RETH_HTTP_PORT=${RETH_HTTP_PORT:-19045}
export RETH_WS_PORT=${RETH_WS_PORT:-19046}
export RETH_ENGINE_PORT=${RETH_ENGINE_PORT:-19051}

cleanup() {
  local status=$?
  [ "$status" = 0 ] || docker logs --tail 40 "$RETH_CONTAINER" >&2 2>&1 || true
  "$ROOT/network/reth/stop.sh" || true
  rm -rf "$STATE"
  return 0
}
trap cleanup EXIT

rpc() { curl -sf -H 'content-type: application/json' \
  --data "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"$1\",\"params\":[${2:-}]}" "http://127.0.0.1:$RETH_HTTP_PORT"; }
node_image() {
  docker run --rm --user "$(id -u):$(id -g)" -e HOME=/tmp --network host -v "$ROOT:/repo" -v "$STATE:/state" -w /repo/explorer "$EXPLORER_NODE_IMAGE" "$@"
}

node_image sh -c "npm ci --ignore-scripts --no-audit --no-fund && node test/real-reth/genesis.ts /state"
CZE_GENESIS_FILE=$STATE/genesis.json "$ROOT/network/reth/launch.sh"
for _ in $(seq 1 60); do rpc eth_chainId >/dev/null 2>&1 && break; sleep 1; done
rpc eth_chainId >/dev/null || { echo "FAIL: reth does not answer" >&2; exit 1; }
"$ROOT/network/reth/check.sh"
node_image env \
  EXPLORER_TEST_EST_HTTP="http://127.0.0.1:$RETH_HTTP_PORT" EXPLORER_TEST_EST_WS="ws://127.0.0.1:$RETH_WS_PORT" EXPLORER_TEST_EST_ENGINE="http://127.0.0.1:$RETH_ENGINE_PORT" \
  EXPLORER_TEST_EST_JWT=/state/reth/jwt.hex EXPLORER_TEST_EST_KEY=/state/caller.key EXPLORER_TEST_EST_FAUCET_KEY=/state/faucet.key \
  npx vitest run test/real-reth/public-rpc-estimate.test.ts
