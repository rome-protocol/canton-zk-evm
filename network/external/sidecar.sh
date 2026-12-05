#!/usr/bin/env bash
# Runs one sidecar on its own, without a local Canton, the way network/up.sh builds and starts it: the release build of sidecar/, pinned
# to the program key, root key and ZisK release of a record: CZE_SESSION_FILE if set, else prover/fixtures/session.txt, which is a NEW
# chain's record (ZisK 1.4.0). For a chain that already runs, set CZE_SESSION_FILE to a copy of that chain's state/net/guest.txt
# (network/restart.sh does this); a record with no zisk= line is refused.
#   sidecar.sh start [address:port]   builds, starts and waits until it answers; default CZE_SIDECAR_LISTEN, else 127.0.0.1:8085.
#                                     One that runs already with the same keys on the same address is left as it is (success).
#   sidecar.sh stop [address:port]    stops it
#   sidecar.sh keys                   prints the key arguments the record gives, one argument per line (--key, then its text, and so on), and starts nothing
#                                     (to compare two hosts' key lines as text)
# The record's zisk= line may carry a kind (zisk=1.4.0-alpha-stark), and its key= lines give a list of keys with ranges: see network/sidecar-keys.sh.
# The proof settings of a sidecar that checks STARK or fold proofs (the proof store and its cap, the put listener and the PATH of its token file, the
# sources) are taken from the shell, as network/sidecar-keys.sh lists (CZE_PROOF_STORE, CZE_PROOF_STORE_CAP, CZE_PROOF_PUT_LISTEN, CZE_PROOF_PUT_TOKEN_FILE,
# CZE_PROOF_SOURCES, ...), and given to the sidecar after --listen. A record with a STARK or fold key and no store, or no put listener and no source, is refused:
# the sidecar would answer "no the proof is not available" for every block. A sidecar that runs already is the same only with the same proof settings too.
# The sidecar has no login: whoever can reach its port can ask it to check a proof. Listen on 127.0.0.1, or on the one address that only the
# participant can reach (the participant's own container network), never on a public one. The pid goes to $CZE_STATE_DIR/net/sidecar-<port>.pid
# (network/down.sh stops it), the log to $CZE_STATE_DIR/net/logs/sidecar-<port>.log.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
export CZE_STATE_DIR=${CZE_STATE_DIR:-$ROOT/state}
NET=$CZE_STATE_DIR/net
fail() { echo "FAIL: $*" >&2; exit 1; }
action=${1:-}
case $action in start | stop | keys) ;; *) echo "usage: sidecar.sh start|stop [address:port] | keys" >&2; exit 2 ;; esac
listen=${2:-${CZE_SIDECAR_LISTEN:-127.0.0.1:8085}}
[[ $listen =~ ^[0-9A-Za-z.:-]+:[0-9]{2,5}$ ]] || fail "not an address:port: '$listen'"
port=${listen##*:}
pidfile=$NET/sidecar-$port.pid
if [ "$action" = stop ]; then
  [ -f "$pidfile" ] || { echo "no sidecar on port $port here"; exit 0; }
  pid=$(cat "$pidfile")
  if kill -0 "$pid" 2>/dev/null && ps -p "$pid" -o args= 2>/dev/null | grep -q 'zk-sidecar'; then kill "$pid"; fi
  rm -f "$pidfile"
  echo "stopped the sidecar on port $port"
  exit 0
fi
rec=${CZE_SESSION_FILE:-$ROOT/prover/fixtures/session.txt}
# shellcheck disable=SC1091
. "$ROOT/network/sidecar-keys.sh"
sidecar_key_args "$rec"
if [ "$action" = keys ]; then printf '%s\n' "${SIDECAR_KEY_ARGS[@]}"; exit 0; fi
sidecar_proof_args
# What follows --listen: the address, then the proof settings (nothing, for a PLONK sidecar with none).
tail_args="--listen $listen"; proof_note=""
[ "${#SIDECAR_PROOF_ARGS[@]}" = 0 ] || { tail_args+=" ${SIDECAR_PROOF_ARGS[*]}"; proof_note=", proof settings: ${SIDECAR_PROOF_ARGS[*]}"; }
if [ -f "$pidfile" ] && kill -0 "$(cat "$pidfile")" 2>/dev/null; then
  # One that runs already with these very keys and proof settings on this very address is what start would make: say so and succeed (up.sh after a manual start). Another is an error.
  # A sidecar started without --zisk-release (before the option existed) checks as ZisK 1.3.1 does.
  args=$(ps -p "$(cat "$pidfile")" -o args= 2>/dev/null || true)
  want="${SIDECAR_KEY_ARGS[*]}"
  if { [[ $args == *"$want $tail_args" ]] || { [ "${SIDECAR_KEY_ARGS[0]}" = --program-vk ] && [ "${SIDECAR_KEY_ARGS[5]}" = 1.3.1 ] && [[ $args == *"${SIDECAR_KEY_ARGS[*]:0:4} $tail_args" ]]; }; } \
    && curl -sf "http://${listen/#0.0.0.0:/127.0.0.1:}/api/v1/version" >/dev/null; then
    echo "the sidecar answers on $listen already (pid $(cat "$pidfile"), keys: ${SIDECAR_KEY_ARGS[*]}$proof_note)"
    exit 0
  fi
  fail "a sidecar runs on port $port already (pid $(cat "$pidfile")) and is not this one: sidecar.sh stop $listen first"
fi
umask 077
mkdir -p "$NET/logs"
cargo build --release --locked --manifest-path "$ROOT/sidecar/Cargo.toml"
nohup "$ROOT/sidecar/target/release/zk-sidecar" "${SIDECAR_KEY_ARGS[@]}" --listen "$listen" ${SIDECAR_PROOF_ARGS[@]+"${SIDECAR_PROOF_ARGS[@]}"} > "$NET/logs/sidecar-$port.log" 2>&1 < /dev/null &
echo $! > "$pidfile"
# The version call goes to the address the sidecar listens on; 0.0.0.0 is reached on loopback.
probe=${listen/#0.0.0.0:/127.0.0.1:}
for _ in $(seq 1 60); do curl -sf "http://$probe/api/v1/version" >/dev/null && break; sleep 0.5; done
curl -sf "http://$probe/api/v1/version" >/dev/null || fail "the sidecar on $listen does not answer (see $NET/logs/sidecar-$port.log)"
echo "the sidecar answers on $listen (keys: ${SIDECAR_KEY_ARGS[*]}$proof_note)"
