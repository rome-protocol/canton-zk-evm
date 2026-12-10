#!/usr/bin/env bash
# The mixed load's runner. Everything runs in the repo's pinned containers; nothing but Docker is needed on the machine.
#
#   run.sh build            install the pinned packages (npm ci) and compile every contract (Foundry, two passes: see scripts/prepare.mjs)
#   run.sh merces-fetch     fetch TACEO's Merces repository at the pinned commit into third_party/ and compile its contracts with Foundry
#   run.sh deploy           deploy the contracts and write addresses.json (idempotent: what exists is skipped)
#   run.sh verify           verify every deployed contract on the explorer
#   run.sh smoke            one action of each kind from the test wallets (writes smoke.json)
#   run.sh load seed|calibrate|run [name]|report <name>   the mixed load (see scripts/load.mjs): wallets, one of each kind, the timed run, its numbers
#   run.sh node <args...>   run any node command in the kit's Node container (the deploy and the driver are scripts/*.mjs)
#
# Controlled load (run.sh load run): LOAD_RATE_FILE=<path> makes the run one open-ended phase whose rate is read every 2 s from that file (a tx/s figure, or the word stop);
#   LOAD_MAX_MINUTES caps it (default 240). The file's folder is mounted read-only into the container (inside RUN_DIR it is reached through the run folder's own mount),
#   so write the file by renaming a new one over it. LOAD_TIP_WEI replaces the chain's tip quote, LOAD_RPC_PER_MIN the RPC calls a minute, LOAD_MAX_INFLIGHT (default 40) the
#   sends in flight. LOAD_DOCKER_NETWORK=host runs the containers on the host network (to reach an RPC on the machine's own loopback).
#
# RUN_DIR (default ./runs/<UTC date>) holds the run's own files: keys/ (0700), addresses.json, txs.json, logs. Keys never leave it and are never printed.
# keys/distributor.key (0600, put there by you) is the funded account that deploys and funds the test wallets.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck disable=SC1091
. "$ROOT/PINS"; . "$HERE/PINS"
cd "$HERE"
RUN_DIR=${RUN_DIR:-$HERE/runs/$(date -u +%F)}
mkdir -p -m 0700 "$RUN_DIR" "$RUN_DIR/keys"
RUN_DIR=$(cd "$RUN_DIR" && pwd)
mkdir -p .home .npm-cache
UA="Rome Protocol rome@romeprotocol.com"
UIDGID="$(id -u):$(id -g)"
CHAIN_ID=$(grep -o '"chainId": *[0-9]*' config.json | grep -o '[0-9]*$')
RPC=${RPC:-$(grep -o '"rpc": *"[^"]*"' config.json | cut -d'"' -f4)}
EXPLORER_API=$(grep -o '"explorerApi": *"[^"]*"' config.json | cut -d'"' -f4)

case ${LOAD_DOCKER_NETWORK:-} in ""|host) ;; *) echo "LOAD_DOCKER_NETWORK must be host (or unset), got: $LOAD_DOCKER_NETWORK" >&2; exit 2 ;; esac

# The rate file of a controlled load: where the container finds it, and the extra mount when its folder is outside RUN_DIR.
RATE_IN=""; RATE_MOUNT=""
if [ -n "${LOAD_RATE_FILE:-}" ]; then
  rf_dir=$(cd "$(dirname "$LOAD_RATE_FILE")" 2>/dev/null && pwd) || { echo "LOAD_RATE_FILE: the folder of $LOAD_RATE_FILE does not exist" >&2; exit 2; }
  rf_path="$rf_dir/$(basename "$LOAD_RATE_FILE")"
  case $rf_path in
    "$RUN_DIR"/*) RATE_IN="/run-dir/${rf_path#"$RUN_DIR"/}" ;;
    *) RATE_IN="/rate-file-dir/$(basename "$rf_path")"; RATE_MOUNT="$rf_dir:/rate-file-dir:ro" ;;
  esac
fi

node_c() { docker run --rm ${LOAD_DOCKER_NETWORK:+--network "$LOAD_DOCKER_NETWORK"} --user "$UIDGID" -e HOME=/w/.home -e npm_config_cache=/w/.npm-cache -e RUN_DIR=/run-dir -e "RPC=$RPC" ${REDSTONE_WAIT_MIN:+-e REDSTONE_WAIT_MIN} ${ALLOW_PARTIAL:+-e ALLOW_PARTIAL} ${RESUBMIT_PARTIAL:+-e RESUBMIT_PARTIAL} ${LOAD_PHASES:+-e LOAD_PHASES} \
  ${RATE_IN:+-e "LOAD_RATE_FILE=$RATE_IN"} ${LOAD_MAX_MINUTES:+-e LOAD_MAX_MINUTES} ${LOAD_TIP_WEI:+-e LOAD_TIP_WEI} ${LOAD_RPC_PER_MIN:+-e LOAD_RPC_PER_MIN} ${LOAD_MAX_INFLIGHT:+-e LOAD_MAX_INFLIGHT} \
  -e FRAME_ACCOUNT_VECTORS=/frame-account-vectors/frame-account.json -v "$ROOT/accounts/test/vectors:/frame-account-vectors:ro" \
  ${RATE_MOUNT:+-v "$RATE_MOUNT"} -v "$HERE:/w" -v "$RUN_DIR:/run-dir" -w /w "$EXPLORER_NODE_IMAGE" "$@"; }
forge_c() { docker run --rm ${LOAD_DOCKER_NETWORK:+--network "$LOAD_DOCKER_NETWORK"} --user "$UIDGID" -e HOME=/w/.home -e FOUNDRY_PROFILE="${PROFILE:-default}" -v "$HERE:/w" -w /w --entrypoint forge "$FOUNDRY_IMAGE" "$@"; }

forge_c_in() { local wd=$1; shift; docker run --rm ${LOAD_DOCKER_NETWORK:+--network "$LOAD_DOCKER_NETWORK"} --user "$UIDGID" -e HOME=/w/.home -e FOUNDRY_PROFILE="${PROFILE:-default}" -v "$HERE:/w" -w "$wd" --entrypoint forge "$FOUNDRY_IMAGE" "$@"; }

case ${1:-} in
  build)
    node_c npm ci --ignore-scripts --no-audit --no-fund --user-agent="$UA"
    # forge would download its compilers under its own User-Agent: fetch them with the project contact instead, checked against the server's sha256 list
    node_c node scripts/solc-fetch.mjs 0.5.16 0.6.6 0.8.17
    rm -rf contracts/gen
    forge_c build --offline
    node_c node scripts/prepare.mjs
    forge_c build --offline
    node_c node scripts/prepare.mjs check
    ;;
  merces-fetch)
    M=third_party/merces1-x402
    mkdir -p "$M"
    [ -d "$M/.git" ] || { git -C "$M" init -q; git -C "$M" remote add origin "$MERCES_REPO"; }
    git -C "$M" -c http.userAgent="$UA" fetch -q --depth 1 origin "$MERCES_COMMIT"
    git -C "$M" checkout -q --detach FETCH_HEAD
    [ "$(git -C "$M" rev-parse HEAD)" = "$MERCES_COMMIT" ]
    git -C "$M" -c http.userAgent="$UA" submodule update -q --init --depth 1 contracts/lib/openzeppelin-contracts contracts/lib/forge-std contracts/lib/babyjubjub-solidity
    node_c node scripts/solc-fetch.mjs 0.8.37
    docker run --rm --user "$UIDGID" -e HOME=/w/.home -v "$HERE:/w" -w /w/$M/contracts --entrypoint forge "$FOUNDRY_IMAGE" build --offline
    ;;
  deploy) shift; node_c node scripts/deploy.mjs "$@" ;;
  smoke) shift; node_c node scripts/smoke.mjs "$@" ;;
  load) shift; if [ "${1:-}" = report ]; then shift; node_c node scripts/load-report.mjs "$@"; else node_c node scripts/load.mjs "$@"; fi ;;
  verify)
    node_c node scripts/verify.mjs list
    # The explorer takes 30 verifications an hour from one client: a submission that is refused is tried again after the pause it asks for.
    while IFS=$'\t' read -r name addr target compiler evm runs root args; do
      echo "== $name $addr"
      wd=/w; [ "$root" = "-" ] || wd=/w/$root
      # No --libraries: the library addresses would go into the compiler settings and so into the metadata hash, which the contract was not built with (its code has holes where the libraries go; the explorer reads their addresses from the chain).
      for try in 1 2 3 4 5 6 7 8; do
        out=$(forge_c_in "$wd" verify-contract "$addr" "$target" --chain-id "$CHAIN_ID" --verifier etherscan --verifier-url "$EXPLORER_API" --etherscan-api-key any \
          --rpc-url "$RPC" --compiler-version "$compiler" --evm-version "$evm" --num-of-optimizations "$runs" ${args:+--constructor-args "$args"} --watch --retries 60 --delay 5 2>&1) && rc=0 || rc=$?
        echo "$out" | tail -4 | cut -c1-300
        if echo "$out" | grep -q "413 Request Entity Too Large"; then
          # the front proxy refuses forge's body (Merces has 23 source files): send the same JSON to the explorer's JSON route
          echo "413: sending the standard JSON with scripts/verify-large.mjs"
          forge_c_in "$wd" verify-contract "$addr" "$target" --chain-id "$CHAIN_ID" --compiler-version "$compiler" --evm-version "$evm" --num-of-optimizations "$runs" \
            --show-standard-json-input > "$RUN_DIR/std.json" 2>/dev/null
          node_c node scripts/verify-large.mjs "$addr" "$target" /run-dir/std.json "$compiler" "$runs" "$evm" "${args:--}" 2>&1 | tail -4 && break || true
        fi
        if echo "$out" | grep -qi "hour\|limit\|429\|Retry"; then echo "rate limit: waiting 130 s"; sleep 130; else break; fi
      done
      sleep 125
    done < "$RUN_DIR/verify-list.tsv"
    node_c node scripts/verify.mjs check
    ;;
  node) shift; node_c node "$@" ;;
  *) sed -n 2,9p "$0"; exit 2 ;;
esac
