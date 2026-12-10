#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
# The differential run and the load run, on the build machine. See README.md.
#
#   tests/frames/differential/run.sh synthetic OUT    the corpus (the test account's CI cases, generated frame transactions, 100 load blocks and the pre-check's blocks) on the node image
#   tests/frames/differential/run.sh prices           print the absolute path of the prices file the run would use (a relative FRAMES_PRICES is taken from the directory the command is run in)
#   tests/frames/differential/run.sh real OUT         blocks of a scratch node that holds a copy of a chain's data (read-only calls): FRAMES_REAL_STATE (the copy: its genesis.json and its
#                                                     reth-data are used, nothing else), FRAMES_REAL_FROM, FRAMES_REAL_TO and FRAMES_REAL_FRAMES_TIME
#
# Environment:
#   OSTIA_NODE_IMAGE   the node image: under test (synthetic), or the one that runs the copy (real; default: the pinned one): a local tag or a digest
#   FRAMES_KEEP_STATE  1: the synthetic run leaves its state folder (a chain to read with `real`)
#   FRAMES_GAS_LIMIT   the block gas limit of the run (default 60000000, TestNet's): the corpus, the genesis, the node's gas cap (GAS_CAP of the run's copy of PINS) and the 0x14 blocks follow it
#   FRAMES_PRICES      a prices file, a path from the directory the command is run in or an absolute one, which must be a file (default: prices.json here, today's; prices-release.json is the release's shape);
#                      the final load run names the release prices
#   FRAMES_LOAD_BLOCKS blocks of each load class (default 25), FRAMES_GEN_BLOCKS generated blocks (20), FRAMES_CALL14_BLOCKS blocks of direct calls to 0x14 (25)
#   FRAMES_CUT=1       end the run with the pre-check's blocks (default 1); FRAMES_CUT_CONTROL=1 also cuts a candidate that is within the real budget, under a lowered one (default 1)
#   PYTHON             a Python with eth-account and websockets (demo/requirements.txt)
#   ZISK_DIR           the ZisK install (default ~/.zisk)
#
# The node is started only through network/reth/launch.sh, which always runs reth with peer discovery off and no peers (and refuses a command line that does not), and each start is
# followed by network/reth/check.sh, which fails unless the running container has those flags and no peer, no UDP socket and no published p2p port.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
# shellcheck disable=SC1091
. "$ROOT/PINS"
fail() { echo "FAIL: $*" >&2; exit 1; }
MODE=${1:?usage: run.sh synthetic|real OUT}
# The prices file as an absolute path, before any step uses it: the corpus test runs in node/, where a path from the directory of the command would name another file.
PRICES=${FRAMES_PRICES:-$HERE/prices.json}
[ -f "$PRICES" ] || fail "FRAMES_PRICES is not a file: '$PRICES'"
PRICES=$(cd "$(dirname "$PRICES")" && pwd)/$(basename "$PRICES")
if [ "$MODE" = prices ]; then echo "$PRICES"; exit 0; fi
OUT=$(mkdir -p "${2:?usage: run.sh synthetic|real OUT}" && cd "$2" && pwd)
PY=${PYTHON:-python3}
GAS_LIMIT=${FRAMES_GAS_LIMIT:-60000000}
[[ $GAS_LIMIT =~ ^[1-9][0-9]*$ ]] || { echo "FAIL: FRAMES_GAS_LIMIT is a number, not '$GAS_LIMIT'" >&2; exit 1; }
export ZISK_DIR=${ZISK_DIR:-$HOME/.zisk}
export PATH=$ZISK_DIR/bin:$HOME/.cargo/bin:$PATH
export LIBCRUX_DISABLE_SIMD128=1 LIBCRUX_DISABLE_SIMD256=1
step() { echo "--- $*"; }
diffpy() { "$PY" "$HERE/diff.py" "$@"; }

# The guest ELF for a genesis: one ELF for each chain config, because the program refuses any other (cze-rules).
# The ELF depends on the chain config only (the accounts of the genesis are not in it), so a build is kept by the hash of the config and used again by a run with the same config
# (FRAMES_ELF_CACHE, default ~/.cache/frames-diff-elf; the key also holds the git hashes of guest/, prover/ and PINS).
build_elf() { # GENESIS ELF
  local cache=${FRAMES_ELF_CACHE:-$HOME/.cache/frames-diff-elf} key
  key=$( { jq -S .config "$1"; git -C "$ROOT" rev-parse HEAD:guest HEAD:prover HEAD:PINS; } | sha256sum | cut -d' ' -f1)
  mkdir -p "$cache"
  if [ -s "$cache/$key.elf" ]; then
    cp "$cache/$key.elf" "$2"
    echo "guest ELF for $1 from the cache: $(sha256sum "$2" | cut -d' ' -f1)"
    return 0
  fi
  "$ROOT/prover/build-guest.sh" "$1" > "$2.build.txt" < /dev/null || { tail -n 20 "$2.build.txt" >&2; fail "the guest did not build for $1"; }
  # shellcheck source=/dev/null
  built=$(cd "$ROOT" && . prover/common.sh && . prover/guest-env.sh && echo "$GUEST_ELF")
  cp "$built" "$2"
  cp "$built" "$cache/$key.elf"
  echo "guest ELF for $1: $(sha256sum "$2" | cut -d' ' -f1)"
}

export RETH_CONTAINER=${RETH_CONTAINER:-cze-reth-frames-diff}
export RETH_HTTP_PORT=${RETH_HTTP_PORT:-18945} RETH_WS_PORT=${RETH_WS_PORT:-18946} RETH_ENGINE_PORT=${RETH_ENGINE_PORT:-18951}
# No cap on what one transaction may pay: a full block raises the base fee by an eighth, so the fee of a transaction of the last blocks is far above reth's default cap.
export CZE_RETH_TXFEECAP=0
wait_for_node() { for _ in $(seq 1 90); do curl -sf -H 'content-type: application/json' --data '{"jsonrpc":"2.0","id":1,"method":"eth_chainId","params":[]}' "http://127.0.0.1:$RETH_HTTP_PORT" > /dev/null 2>&1 && return 0; sleep 1; done; fail "the node does not answer"; }
# The one place a node is started: launch.sh (discovery off, no peers), and check.sh on the running container.
launch() { env CZE_STATE_DIR="$STATE/reth" CZE_PERSIST=1 "$@" "$WORK/network/reth/launch.sh" > /dev/null; wait_for_node; "$WORK/network/reth/check.sh" "$RETH_CONTAINER"; }
# The scripts of the repository with the image under test as the node's image.
prepare_repo() { # IMAGE
  mkdir -p "$WORK"
  cp -R "$ROOT/network" "$ROOT/gateway" "$WORK/"
  rm -rf "$WORK/gateway/tests"
  # The node image under test and the gas cap of the run: launch.sh gives reth --builder.gaslimit and --rpc.gascap of GAS_CAP, which is the genesis's gas limit.
  diffpy pins "$ROOT/PINS" --image "$1" --gas-limit "$GAS_LIMIT" > "$WORK/PINS"
  grep -q "^RETH_IMAGE=$1\$" "$WORK/PINS" || fail "could not put the image into PINS"
  grep -q "^GAS_CAP=$GAS_LIMIT\$" "$WORK/PINS" || fail "could not put the gas cap into PINS"
}
cleanup() {
  local status=$?
  [ "$status" = 0 ] || docker logs --tail 40 "$RETH_CONTAINER" >&2 2>&1 || true
  CZE_STATE_DIR=$STATE/reth "$WORK/network/reth/stop.sh" "${STOP_FLAG:---wipe-persistent}" > /dev/null 2>&1 || true
  return 0
}
STATE=$OUT/state
WORK=$OUT/repo

case $MODE in
  synthetic)
    : "${OSTIA_NODE_IMAGE:?set OSTIA_NODE_IMAGE to the node image to test}"
    LOAD=${FRAMES_LOAD_BLOCKS:-25}
    step "the corpus: the transactions and the accounts, made by the node's own tests"
    ( cd "$ROOT/node" && FRAMES_GAS_LIMIT=$GAS_LIMIT FRAMES_PRICES=$PRICES FRAMES_CORPUS_OUT=$OUT/corpus FRAMES_LOAD_BLOCKS=$LOAD FRAMES_GEN_BLOCKS=${FRAMES_GEN_BLOCKS:-20} \
        cargo test --release --locked --test frames_corpus write_corpus -- --ignored --nocapture 2>&1 | tail -n 3 )
    [ -s "$OUT/corpus/corpus.json" ] || fail "the corpus was not written"
    [ "$(jq .gasLimit "$OUT/corpus/corpus.json")" = "$GAS_LIMIT" ] || fail "the corpus is not for the gas limit $GAS_LIMIT"
    step "the genesis"
    diffpy genesis "$OUT/chain" --corpus "$OUT/corpus" --prices "$PRICES"
    step "the guest ELF for that chain config"
    build_elf "$OUT/chain/genesis.json" "$OUT/guest.elf"

    [ "${FRAMES_KEEP_STATE:-0}" = 1 ] && STOP_FLAG=--keep-data
    trap cleanup EXIT
    rm -rf "$WORK" "$STATE" "$OUT/blocks" "$OUT/prove"
    mkdir -p "$STATE"
    prepare_repo "$OSTIA_NODE_IMAGE"
    cp "$OUT/chain/funding.key" "$STATE/funding.key"

    step "the node: first on the repository's own chain config, then on the config that has the two Ostia fields (the chain test's way)"
    launch CZE_GENESIS_FILE="$OUT/chain/launch-genesis.json"
    CZE_STATE_DIR=$STATE/reth "$WORK/network/reth/stop.sh" --keep-data
    # The node's own copy of the genesis (make-state.sh put the gateway's code into it) gets the config that has the two Ostia fields; the accounts stay as they are.
    jq --slurpfile c "$OUT/chain/config.json" '.config = $c[0]' "$STATE/reth/genesis.json" > "$STATE/reth/genesis.new" && mv "$STATE/reth/genesis.new" "$STATE/reth/genesis.json"
    launch CZE_RESUME=1
    GENESIS_HASH=$(curl -sf -H 'content-type: application/json' --data '{"jsonrpc":"2.0","id":1,"method":"eth_getBlockByNumber","params":["0x0",false]}' "http://127.0.0.1:$RETH_HTTP_PORT" | jq -r .result.hash)
    echo "genesis $GENESIS_HASH"

    step "the blocks: built by the node, exported with their witnesses"
    CUTFLAGS=()
    if [ "${FRAMES_CUT:-1}" = 1 ]; then
      CUTFLAGS=(--cut --genesis "$OUT/chain/genesis.json" --elf "$OUT/guest.elf")
      [ "${FRAMES_CUT_CONTROL:-1}" = 1 ] && CUTFLAGS+=(--cut-control)
    fi
    diffpy run --state "$STATE" --corpus "$OUT/corpus" --out "$OUT" --load "${FRAMES_CALL14_BLOCKS:-25}" "${CUTFLAGS[@]}" | tee "$OUT/run.log"
    CZE_STATE_DIR=$STATE/reth "$WORK/network/reth/stop.sh" "${STOP_FLAG:---wipe-persistent}"
    trap - EXIT

    step "the check: the guest natively and in the emulator on every block"
    diffpy check --out "$OUT" --genesis "$OUT/chain/genesis.json" --elf "$OUT/guest.elf" | tee "$OUT/check.log"
    echo "report: $OUT/REPORT.md; inputs for the prover: $OUT/prove (tests/frames/differential/prove.sh)"
    ;;
  real)
    : "${FRAMES_REAL_STATE:?a copy of the state folder of the chain: its genesis.json and its reth-data (a new jwt.hex is made for the scratch node), never the live folder}" "${FRAMES_REAL_FROM:?first block}" "${FRAMES_REAL_TO:?last block}"
    : "${FRAMES_REAL_FRAMES_TIME:?the time the first rule set is taken to start at, for the second run}"
    IMAGE=${OSTIA_NODE_IMAGE:-$RETH_IMAGE}
    COPY=$(cd "$FRAMES_REAL_STATE" && pwd)
    # The scratch node's state folder, launch.sh's $STATE/reth: the copy's genesis.json and reth-data, and a jwt.hex generated now. The copy's own jwt.hex is not used.
    SCRATCH=$OUT/scratch
    rm -rf "$WORK" "$SCRATCH"
    diffpy scratch --state "$COPY" --out "$SCRATCH"
    STATE=$SCRATCH
    STOP_FLAG=--keep-data
    trap cleanup EXIT
    prepare_repo "$IMAGE"
    step "a scratch node on the copy (launch.sh: discovery off, no peers), read with read-only calls"
    launch CZE_RESUME=1
    diffpy fetch --rpc "http://127.0.0.1:$RETH_HTTP_PORT" --from "$FRAMES_REAL_FROM" --to "$FRAMES_REAL_TO" --out "$OUT"
    CZE_STATE_DIR=$STATE/reth "$WORK/network/reth/stop.sh" --keep-data
    trap - EXIT
    diffpy real-genesis --genesis "$FRAMES_REAL_STATE/genesis.json" --out "$OUT" --prices "$PRICES" --frames-time "$FRAMES_REAL_FRAMES_TIME"
    for variant in real-before-t real-from-t; do
      step "the guest for $variant"
      build_elf "$OUT/$variant/genesis.json" "$OUT/$variant/guest.elf"
      # Each variant checks the same exported blocks under its own chain config, in a copy of them of its own (the check writes each block's input beside it).
      diffpy check --out "$OUT/$variant" --blocks-from "$OUT/blocks" --genesis "$OUT/$variant/genesis.json" --elf "$OUT/$variant/guest.elf" | tee "$OUT/$variant/check.log"
    done
    ;;
  *) fail "usage: run.sh synthetic|real OUT (or run.sh prices)" ;;
esac
