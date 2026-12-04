#!/usr/bin/env bash
# The three-participant test of the ostia-seat package, on the pinned Canton and Daml toolchain. It shows that an outside seat's sidecar
# can refuse a block that Rome's sidecar accepts, and that the seat's participant needs this package alone. It runs the real (external-call) form of the package, Rome's participant with a stand-in for Advance and Checkpoint, and two
# outside participants that each hold the seat package ALONE and run a sidecar of their own (a stand-in answering from files). See
# tests/seat_network/check.py for what it asserts. Needs Java 21, network access to the registries in PINS, and python3.
# No GPU, no reth, no ZisK.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
# shellcheck disable=SC1091
. "$ROOT/PINS"
WORK=$(mktemp -d)
export CZE_STATE_DIR=$WORK/state WORK CANTON_PROTOCOL_VERSION FAKE_LOG=$WORK/calls FAKE_ANSWER=$WORK/answer
export CZE_TOOLS_DIR=${CZE_TOOLS_DIR:-$CZE_STATE_DIR/tools}
fail() { echo "FAIL: $*" >&2; exit 1; }
pids=()
cleanup() {
  local status=$?
  [ "$status" = 0 ] || { echo "--- Canton log (errors)"; grep -E 'ERROR|WARN|Exception' "$WORK/canton.log" 2>/dev/null | head -n 30 | cut -c1-400 || true; }
  for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done
  rm -rf "$WORK"
}
trap cleanup EXIT
umask 077

tools=$("$ROOT/network/canton/fetch.sh")
CANTON_JAR=$(sed -n 's/^CANTON_JAR=//p' <<<"$tools")
export DPM_HOME=$CZE_TOOLS_DIR/dpm DPM_REGISTRY PATH="$CZE_TOOLS_DIR/bin:$PATH"
export SDK_VERSION=$DAML_SDK_VERSION TARGET=$DAML_TARGET
"$ROOT/daml-seat/build.sh" external >&2
"$ROOT/daml-seat/build-caller.sh" >&2
export SEAT_DAR=$ROOT/daml-seat/dist/ostia-seat-external.dar CALLER_DAR=$ROOT/daml-seat/dist/ostia-seat-test-caller.dar
SEAT_PACKAGE_ID=$("$ROOT/network/canton/dar-id.sh" "$SEAT_DAR" | sed -n 's/^package_id=//p')
CALLER_PACKAGE_ID=$("$ROOT/network/canton/dar-id.sh" "$CALLER_DAR" | sed -n 's/^package_id=//p')
export SEAT_PACKAGE_ID CALLER_PACKAGE_ID
echo "ostia-seat package id: $SEAT_PACKAGE_ID"

: > "$FAKE_LOG"
for port in 18185 18186 18187; do
  python3 "$ROOT/tests/seat_network/fake_sidecar.py" $port & pids+=($!)
  echo $! > "$WORK/sidecar-$port.pid"
done
sleep 1
for port in 18185 18186 18187; do kill -0 "$(cat "$WORK/sidecar-$port.pid")" 2>/dev/null || fail "the stand-in sidecar on $port did not start (is the port in use?)"; done

java -Xmx3g -jar "$CANTON_JAR" daemon -c "$ROOT/tests/seat_network/canton.conf" --bootstrap "$ROOT/tests/seat_network/bootstrap.canton" --no-tty > "$WORK/canton.log" 2>&1 &
pids+=($!)
for _ in $(seq 1 300); do grep -q "SEAT NETWORK DONE" "$WORK/canton.log" && break; kill -0 "${pids[-1]}" 2>/dev/null || fail "Canton stopped"; sleep 1; done
grep -q "SEAT NETWORK DONE" "$WORK/canton.log" || fail "the bootstrap did not finish"
grep -qxF "SYNCHRONIZER PROTOCOL VERSION $CANTON_PROTOCOL_VERSION" "$WORK/canton.log" || fail "the synchronizer is not on protocol version $CANTON_PROTOCOL_VERSION"

python3 "$ROOT/tests/seat_network/check.py" "$WORK"
