#!/usr/bin/env bash
# <image> <state> <command words...>: one of the binary's commands other than `node` (re-execute, db, stage, prune, import) on the data of a node that is stopped
# (<state> holds genesis.json and reth-data, as network/reth/launch.sh leaves them). The container has no network at all (--network none) and publishes no port: it is not
# a node, it has no peer and finds none. It runs as the user that runs this script, with every capability dropped, a read-only root filesystem and a tmpfs for /tmp.
set -euo pipefail
[ $# -ge 3 ] || { echo "usage: $0 <image> <state> <command words...>" >&2; exit 2; }
image=$1
state=$2
shift 2
exec docker run --rm --network none --security-opt no-new-privileges --user "$(id -u):$(id -g)" --cap-drop ALL --read-only --tmpfs /tmp \
  --pids-limit 4096 --memory 8g --memory-swap 8g \
  -v "$state/genesis.json:/genesis.json:ro" -v "$state/reth-data:/data" \
  "$image" --log.file.max-files 0 --color never "$1" "${@:2}" --chain /genesis.json --datadir /data
