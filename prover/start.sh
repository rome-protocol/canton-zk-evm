#!/usr/bin/env bash
# Starts the prover and leaves it running: the coordinator and one GPU worker. ZisK 1.4.0 names the flags --snark and --preload-snark;
# --plonk and --preload-plonk are deprecated aliases of them. Does nothing if both run already.
#
# CZE_PROVER_SNARK says whether the worker loads the final SNARK key (our PLONK key), so that a PLONK-wrapped proof does not pay for the
# start-up:
#   1 (the default)  the worker starts with --snark --preload-snark, as before: it makes PLONK-wrapped proofs (prove-one.sh with
#                    CZE_PROOF_KIND=plonk). Whether it also returns a plain STARK when asked for no wrap is Unverified (no real run;
#                    the ZisK source suggests it does).
#   0                the worker starts without them. Verified in source (ZisK 64a1f166 worker.rs:313-324, 432-436): with no --snark the
#                    worker resolves and loads no SNARK key, so it reads no PLONK key. Unverified (no real run): that it serves a job
#                    asked for no wrap, and whether it refuses a job asked for a wrap.
# Any other value is refused. A worker that a watch restarts finds the value in that watch's environment file, not on a command line.
#
# Logs and pid files go to the prover state folder (see common.sh).
set -euo pipefail
# shellcheck disable=SC1091
. "$(dirname "$0")/common.sh"

SNARK=${CZE_PROVER_SNARK:-1}
case "$SNARK" in
  1) SNARK_FLAGS=(--snark --preload-snark) ;;
  0) SNARK_FLAGS=() ;;
  *) fail "CZE_PROVER_SNARK must be 0 or 1, not '$SNARK'" ;;
esac

mkdir -p "$STATE/logs"
if pgrep -f '^zisk-coordinator' >/dev/null && pgrep -f '^zisk-worker' >/dev/null; then
  echo "the coordinator and the worker are already running"
  exit 0
fi

nohup zisk-coordinator > "$STATE/logs/coordinator.log" 2>&1 < /dev/null &
echo $! > "$STATE/coordinator.pid"
# The worker joins the coordinator on its own port (50051); proofs are requested on ZISK_COORDINATOR_URL.
nohup zisk-worker --coordinator-url http://127.0.0.1:50051 --gpu ${SNARK_FLAGS[@]+"${SNARK_FLAGS[@]}"} \
  > "$STATE/logs/worker.log" 2>&1 < /dev/null &
echo $! > "$STATE/worker.pid"

# The worker is ready once the coordinator has accepted it, after the keys are loaded.
for _ in $(seq 1 1200); do
  grep -q "Registration accepted" "$STATE/logs/worker.log" 2>/dev/null && { echo "the prover is ready"; exit 0; }
  sleep 0.5
done
tail -n 20 "$STATE/logs/worker.log" >&2
fail "the worker was not accepted by the coordinator within ten minutes"
