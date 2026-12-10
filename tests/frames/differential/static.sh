#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
# The differential run starts a node, so it carries the check of the flags: run.sh starts reth only through network/reth/launch.sh (which refuses a command line without
# peer discovery off and no peers), follows every start with network/reth/check.sh, and the command that launch.sh builds for the environment run.sh gives it has discovery
# off, no peers, no published p2p port and every published port on the loopback. No Docker needed: launch.sh's dry run prints the command.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
fail() { echo "FAIL: $*" >&2; exit 1; }

# 1. The script itself: nothing that starts a node or lets peers in, except launch.sh.
for f in "$HERE/run.sh" "$HERE/prove.sh" "$HERE/diff.py"; do
  if grep -nE 'docker run|reth node|--bootnodes|--trusted-peers|--max-peers|--network[ =]host|--net=host|30303|--privileged|--cap-add|publish-all' "$f" | grep -v '^[0-9]*:[[:space:]]*#'; then
    fail "$f starts a node or opens it to peers by itself"
  fi
done
grep -q 'network/reth/launch.sh' "$HERE/run.sh" || fail "run.sh does not start the node through launch.sh"
grep -q 'network/reth/check.sh' "$HERE/run.sh" || fail "run.sh does not check the node with check.sh"
# Every call of launch.sh is in the function that calls check.sh right after it.
[ "$(grep -v '^[[:space:]]*#' "$HERE/run.sh" | grep -c 'network/reth/launch.sh')" = 1 ] || fail "run.sh must call launch.sh in one place, the launch function"
grep -E '^[[:space:]]*launch\(\)' "$HERE/run.sh" | grep -q 'check.sh' || fail "the launch function of run.sh does not call check.sh"
# The pool-less cases need no extra flag of the node: the run uses launch.sh's own command line, with no fee cap (the fee of a transaction of the last blocks is far above reth's default).
grep -q 'CZE_RETH_TXFEECAP=0' "$HERE/run.sh" || fail "run.sh does not lift the fee cap"

# 1b. The usage header names only settings the script reads, and the real-block run neither links the copy of a chain's state in as the node's state folder (its jwt.hex would be the node's)
# nor shares the exported blocks between its two chain configs.
while read -r name; do
  grep -v '^[[:space:]]*#' "$HERE/run.sh" | grep -q "$name" || fail "the usage header of run.sh names $name, which the script never reads"
done < <(grep -E '^#' "$HERE/run.sh" | grep -oE 'FRAMES_[A-Z0-9_]+' | sort -u)
if grep -v '^[[:space:]]*#' "$HERE/run.sh" | grep -nE 'ln -s'; then
  fail "run.sh links a folder in: the scratch node's state folder is made by diff.py scratch (a new jwt.hex), and each chain config checks its own copy of the blocks"
fi
grep -v '^[[:space:]]*#' "$HERE/run.sh" | grep -q 'diffpy scratch' || fail "run.sh does not make the scratch node's state folder with diff.py scratch"
[ "$(grep -v '^[[:space:]]*#' "$HERE/run.sh" | grep -c -- '--blocks-from')" = 1 ] || fail "run.sh must check each chain config on a copy of the blocks (--blocks-from)"
grep -v '^[[:space:]]*#' "$HERE/run.sh" | grep -q 'diffpy pins' || fail "run.sh does not put the run's gas cap into its copy of PINS"

# 2. The command launch.sh builds for that environment.
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
mkdir "$WORK/bin"
printf '#!/bin/sh\necho "docker was called" >&2\nexit 99\n' > "$WORK/bin/docker"
chmod +x "$WORK/bin/docker"
# shellcheck disable=SC1091
. "$ROOT/PINS"
out=$(PATH="$WORK/bin:$PATH" CZE_STATE_DIR="$WORK/state" CZE_PERSIST=1 CZE_RETH_TXFEECAP=0 RETH_CONTAINER=cze-reth-frames-diff RETH_HTTP_PORT=18945 RETH_WS_PORT=18946 RETH_ENGINE_PORT=18951 \
  LAUNCH_DRY_RUN=1 "$ROOT/network/reth/launch.sh")
for f in --disable-discovery "--nat none" "--max-outbound-peers 0" "--max-inbound-peers 0" "--addr 127.0.0.1" --ipcdisable "--rpc.txfeecap 0" "--builder.gaslimit $GAS_CAP" --testing.skip-invalid-transactions; do
  grep -q -- " $f " <<<"$out " || fail "the node's command lacks $f"
done
while read -r p; do
  [[ $p == 127.0.0.1:* ]] || fail "a port is published beyond the loopback: $p"
done < <(grep -oE -- '-p [^ ]+' <<<"$out" | cut -d' ' -f2)
! grep -q -- ':30303' <<<"$out" || fail "the p2p port is published"
grep -q -- '-p 127.0.0.1:18945:8545' <<<"$out" || fail "the HTTP port is not the one run.sh uses"
# 3. The run's gas limit reaches the node: with a gas limit of 60,000,000 the run's copy of PINS (diff.py pins, as run.sh makes it) gives reth that gas cap for the builder and for the RPC.
ROOT60="$WORK/root60"
mkdir -p "$ROOT60"
cp -R "$ROOT/network" "$ROOT60/network"
python3 "$HERE/diff.py" pins "$ROOT/PINS" --image "$RETH_IMAGE" --gas-limit 60000000 > "$ROOT60/PINS"
out60=$(PATH="$WORK/bin:$PATH" CZE_STATE_DIR="$WORK/state" CZE_PERSIST=1 CZE_RETH_TXFEECAP=0 RETH_CONTAINER=cze-reth-frames-diff RETH_HTTP_PORT=18945 RETH_WS_PORT=18946 RETH_ENGINE_PORT=18951 \
  LAUNCH_DRY_RUN=1 "$ROOT60/network/reth/launch.sh")
for f in "--builder.gaslimit 60000000" "--rpc.gascap 60000000" --disable-discovery "--max-outbound-peers 0" "--max-inbound-peers 0"; do
  grep -q -- " $f " <<<"$out60 " || fail "the node's command at a gas limit of 60,000,000 lacks $f"
done
# 4. The prices file: run.sh turns FRAMES_PRICES into an absolute path before any step uses it (the corpus test runs in node/, so a path from the directory of the command would name another
# file there) and fails if it is not a file. The command the README gives, with the relative path, names the same file from the repository root and from another directory.
want="$HERE/prices-release.json"
[ -f "$want" ] || fail "prices-release.json is missing"
got=$(cd "$ROOT" && FRAMES_PRICES=tests/frames/differential/prices-release.json "$HERE/run.sh" prices) || fail "run.sh prices failed on the relative path"
[ "$got" = "$want" ] || fail "FRAMES_PRICES from the repository root is '$got', not '$want'"
got=$(cd "$ROOT/node" && FRAMES_PRICES=../tests/frames/differential/prices-release.json "$HERE/run.sh" prices) || fail "run.sh prices failed on a path from node/"
[ "$got" = "$want" ] || fail "FRAMES_PRICES from node/ is '$got', not '$want'"
got=$(cd "$ROOT/node" && FRAMES_PRICES=$want "$HERE/run.sh" prices) || fail "run.sh prices failed on an absolute path"
[ "$got" = "$want" ] || fail "an absolute FRAMES_PRICES changed: '$got'"
got=$(cd "$ROOT/node" && env -u FRAMES_PRICES "$HERE/run.sh" prices) || fail "run.sh prices failed on the default"
[ "$got" = "$HERE/prices.json" ] || fail "the default prices file is '$got'"
# A path that is not a file stops the run before anything starts (the same path from node/ is the case that failed in the corpus step).
if (cd "$ROOT" && FRAMES_PRICES=node/tests/frames/differential/prices-release.json "$HERE/run.sh" prices) > /dev/null 2>&1; then
  fail "run.sh accepts a FRAMES_PRICES that is not a file"
fi
if (cd "$ROOT" && FRAMES_PRICES=tests/frames/differential "$HERE/run.sh" synthetic "$WORK/none") > /dev/null 2>&1; then
  fail "run.sh accepts a folder as FRAMES_PRICES"
fi
[ ! -e "$WORK/none" ] || fail "run.sh made its output folder before it checked the prices file"
# The corpus step is given the absolute path.
# shellcheck disable=SC2016
grep -q 'FRAMES_PRICES=\$PRICES' "$HERE/run.sh" || fail "run.sh does not give the corpus step the resolved prices file"
echo "static: ok"
