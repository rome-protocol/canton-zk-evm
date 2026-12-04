#!/usr/bin/env bash
# The held deposit on the pinned Canton (the atomic entry design). Rome's participant hosts the chain's parties and the builder, and has the chain package; the sender is on a participant
# of its own with the token packages only. The chain package is the stub form (its sidecar answers from a table, as in the Daml Script tests), so the real checks and the real settlement run.
#   1. The chain starts on 0.7.0, with an intake, an open receipt and an open deposit request, all made under 0.7.0. Then 0.8.0 goes onto Rome's participant only, and one block settles a held
#      deposit (noted by 0.8.0 on the 0.7.0 intake), the 0.7.0 receipt and the 0.7.0 request together: 0.7.0 contracts used under 0.8.0, and the accept inside the block commits
#      with the sender's participant, which has no package of Rome's, confirming it.
#   2. The sender withdraws a transfer that Rome holds, and the block that carries its claim is refused, with the head unchanged and the coin back with the sender: once straight away
#      (Rome's participant may not have seen the withdraw yet), once after it has. The held deposit is still there and the gateway drops it. A later block with a good held deposit commits.
# Needs Java 21, network access to the registries in PINS, git, and PYTHON (default python3). No GPU, no reth, no ZisK.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
# shellcheck disable=SC1091
. "$ROOT/PINS"
# The commit that built 0.7.0: the last to change the package before 0.8.0. And the commit of 0.8.0 (the source has moved on since): this test is the move from 0.7.0 to 0.8.0.
REF_V0_7_0=${REF_V0_7_0:-d962ff6302d2b1d7cefcafdea16f3262a91e7e4d}
REF_V0_8_0=${REF_V0_8_0:-1de83fa9348c6f434fd166cc4d65dde279d2c47f}
WORK=$(mktemp -d)
export CZE_STATE_DIR=$WORK/state WORK CANTON_PROTOCOL_VERSION
export CZE_TOOLS_DIR=${CZE_TOOLS_DIR:-$CZE_STATE_DIR/tools}
export DARS=$ROOT/daml/dars
fail() { echo "FAIL: $*" >&2; exit 1; }
pids=()
cleanup() {
  local status=$?
  if [ "$status" != 0 ]; then
    for log in rome users; do
      echo "--- $log node log (errors)"; grep -E 'ERROR|WARN|Exception|rror' "$WORK/$log.log" 2>/dev/null | head -n 15 | cut -c1-400 || true
    done
  fi
  for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done
  git -C "$ROOT" worktree remove --force "$WORK/v070" 2>/dev/null || true
  git -C "$ROOT" worktree remove --force "$WORK/v080" 2>/dev/null || true
  rm -rf "$WORK"
}
trap cleanup EXIT
umask 077

tools=$("$ROOT/network/canton/fetch.sh")
CANTON_JAR=$(sed -n 's/^CANTON_JAR=//p' <<<"$tools")
export DPM_HOME=$CZE_TOOLS_DIR/dpm DPM_REGISTRY PATH="$CZE_TOOLS_DIR/bin:$PATH"

# 0.7.0 and 0.8.0, each from its commit, both in the stub form, on the toolchain the network runs.
for v in 0.7.0 0.8.0; do
  ref_var=REF_V${v//./_}; ref=${!ref_var}; dir=$WORK/v${v//./}
  git -C "$ROOT" cat-file -e "$ref^{tree}" 2>/dev/null || git -C "$ROOT" fetch --no-tags --depth=1 origin "$ref"
  git -C "$ROOT" worktree add --detach "$dir" "$ref" >/dev/null
  grep -qx "version: $v" "$dir/daml/daml.yaml" || fail "$ref is not $v"
  (cd "$dir" && SDK_VERSION=$DAML_SDK_VERSION TARGET=$DAML_TARGET daml/build.sh stub >&2)
done
cp "$WORK/v070/daml/dist/canton-zk-evm-stub.dar" "$WORK/old.dar"
cp "$WORK/v080/daml/dist/canton-zk-evm-stub.dar" "$WORK/new.dar"
OLD_PACKAGE_ID=$("$ROOT/network/canton/dar-id.sh" "$WORK/old.dar" | sed -n 's/^package_id=//p')
NEW_PACKAGE_ID=$("$ROOT/network/canton/dar-id.sh" "$WORK/new.dar" | sed -n 's/^package_id=//p')
export ROME_DAR=$WORK/old.dar NEW_DAR=$WORK/new.dar OLD_PACKAGE_ID NEW_PACKAGE_ID
[ -n "$OLD_PACKAGE_ID" ] && [ "$OLD_PACKAGE_ID" != "$NEW_PACKAGE_ID" ] || fail "the two versions have the same package id"

start() {   # name, last line of its bootstrap: a node in a process of its own
  nohup java -Xmx2g -jar "$CANTON_JAR" daemon -c "$ROOT/tests/canton_held_withdraw/$1.conf" --bootstrap "$ROOT/tests/canton_held_withdraw/$1.canton" --no-tty > "$WORK/$1.log" 2>&1 < /dev/null &
  pids+=("$!")
  for _ in $(seq 1 300); do
    grep -q "$2" "$WORK/$1.log" && return 0
    kill -0 "$!" 2>/dev/null || fail "the $1 node stopped"
    sleep 1
  done
  fail "the $1 node did not finish its bootstrap"
}
start rome "ROME NODE DONE"
start users "USERS NODE DONE"
"${PYTHON:-python3}" "$ROOT/tests/canton_held_withdraw/check.py" "$WORK"
