#!/usr/bin/env bash
# A chain that runs is switched to another program key with the ML-DSA precompiles (0x12, 0x13) from a later block time T, on the real network (the local one:
# the pinned Canton with three participants, the real reth through network/reth/launch.sh with discovery off, on OUR node image (node/), the real builder, the
# real sidecar for the legs check). What is not real is the zero-knowledge proof, as in tests/demo_program_switch.sh: a stand-in prover, and a stand-in in front
# of the sidecar for `verify2`. What is real, and is the point, is the guest: it is built from the chain's genesis copy with ostiaMlDsa and run in the ZisK
# emulator on the two blocks around T, and must give the block hashes reth made.
#
#   1. The chain starts on key A with no ostiaMlDsa in its genesis copy, reth on the node image. Blocks commit: the setup block (with three probe contracts, see
#      node/tests/probe.py, one for each of 0x12, 0x13 and 0x14) and a deposit. A call to 0x12 is a call to a plain account.
#   2. The switch to key B, in this order, the producer stopped throughout (the builder is run by hand, one block at a time):
#        a. the operator proposes the program (the chain's genesis copy has no field yet: the old guest stops on any chain settings but its own);
#        b. the producer stops after its block (Canton's head and reth's head are the same);
#        c. the genesis copy gets ostiaMlDsa (T a few minutes ahead, the gas of the design) and nothing else (network/mldsa-fields.py), and reth restarts on its
#           data: its head and the hash of its genesis are what they were;
#        d. both sidecars restart with program key B, and the chain's guest.txt records it;
#        e. the confirmer accepts the program (a dry run first); the chain contract then holds key B;
#        f. the producer starts again.
#   3. A block under key B before T: three transactions call the three probes (a valid ML-DSA-44 signature at 0x12, a valid ML-DSA-65 signature at 0x13,
#      junk at 0x14). 0x12 and 0x13 are plain, cold accounts: success, no return data, and the gas of a call to an account with no code.
#   4. A block at or after T, the same three calls: 0x12 and 0x13 answer with 32 bytes (word 1, the signature is valid) and cost the rule's gas plus the warm
#      access instead of the cold one; 0x14 is not served. A call at the latest block says the same.
#   5. The guest, built from the genesis copy (the same bytes reth reads) and run in the emulator on the input of each of the two blocks, gives the hash
#      reth made for it: the node and the guest agree on the last block before T and the first at or after T.
# The calls carry a vector with a valid signature (CZE_MLDSA_KIND=valid, the default; =invalid for one that fails), so that the guest and the node must both
# verify it and agree on the word 1.
#
# Environment: OSTIA_NODE_IMAGE (required) the node image under test; CZE_MLDSA_VECTORS the core crate's vectors file (default: guest/mldsa/vectors/mldsa.json, whose sha-256 must be PINS' MLDSA_VECTORS_SHA256);
# CZE_GUEST_ELF a guest ELF already built from the same genesis (the demo builds one otherwise, with cargo-zisk); CZE_ZISKEMU the emulator
# (default $ZISK_DIR/bin/ziskemu); CZE_MLDSA_NO_EMULATOR=1 leaves out step 5 (for a machine with no ZisK; CI never sets it);
# CZE_MLDSA_T_SECONDS how far ahead of the switch T is (default 300).
# Needs Docker, Java 21, Rust, Python 3.12, jq, curl, git and network access; step 5 needs ZisK (tests/demo_zisk_cpu_install.sh). No GPU.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
# shellcheck disable=SC1091
. "$ROOT/PINS"
: "${OSTIA_NODE_IMAGE:?set OSTIA_NODE_IMAGE to the node image to test}"
WORK=$(mktemp -d)
export CZE_STATE_DIR=$WORK/state FAKE_LOG=$WORK/calls
export CZE_PERSIST=1   # reth's data stays in the state folder, so that reth can be restarted on it
NET=$CZE_STATE_DIR/net
DEMO=$CZE_STATE_DIR/demo
NETREPO=$WORK/repo   # the scripts of the repository with the node image as reth's image: launch.sh reads it from PINS
VECTORS=${CZE_MLDSA_VECTORS:-$ROOT/guest/mldsa/vectors/mldsa.json}
# The vectors are the core crate's file, the one the node's chain test and the guest adapter replay too: use no other.
have=$(sha256sum "$VECTORS" | cut -d' ' -f1)
[ "$have" = "$MLDSA_VECTORS_SHA256" ] || { echo "FAIL: $VECTORS is not the file PINS records (MLDSA_VECTORS_SHA256): $have" >&2; exit 1; }
KIND=${CZE_MLDSA_KIND:-valid}
T_SECONDS=${CZE_MLDSA_T_SECONDS:-300}
# The gas settings are the vectors file's own, so that a swap of the file cannot leave the demo on other numbers.
SETTINGS=(--base44 "$(jq -er .settings.base44 "$VECTORS")" --base65 "$(jq -er .settings.base65 "$VECTORS")" --per-word "$(jq -er .settings.perWord "$VECTORS")")
ZISK_DIR=${ZISK_DIR:-$HOME/.zisk}
ZISKEMU=${CZE_ZISKEMU:-$ZISK_DIR/bin/ziskemu}
umask 077
mkdir -p "$NET/logs"
: > "$FAKE_LOG"; : > "$FAKE_LOG.refused"
fail() { echo "FAIL: $*" >&2; exit 1; }
step() { echo "== $* ($(date -u +%T))"; }
is() { [ "$1" = "$2" ] || fail "$3: got $1, expected $2"; }
pids=()
cleanup() {
  local status=$?
  if [ "$status" != 0 ]; then
    echo "--- Canton warnings and errors"; grep -E 'WARN|ERROR' "$NET/logs/canton.log" 2>/dev/null | cut -c1-700 | tail -n 40 || true
    echo "--- reth log (tail)"; docker logs --tail 30 "${RETH_CONTAINER:-cze-reth}" 2>&1 || true
    echo "--- the guest build (tail)"; tail -n 30 "$WORK/elf-build.log" 2>/dev/null || true
  fi
  for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done
  "$NETREPO/network/reth/stop.sh" --wipe-persistent || true
  rm -rf "${WORK:?}"
}
trap cleanup EXIT
background() { local name=$1; shift; nohup "$@" > "$NET/logs/$name.log" 2>&1 < /dev/null & pids+=($!); echo $! > "$NET/$name.pid"; }
stop_background() {   # the processes by name, and each one is gone (its port is free) when this returns
  local f pid
  for f in "$@"; do
    [ -f "${NET:?}/${f:?}.pid" ] || continue
    pid=$(cat "$NET/$f.pid"); kill "$pid" 2>/dev/null || true
    for _ in $(seq 1 50); do kill -0 "$pid" 2>/dev/null || break; sleep 0.2; done
    ! kill -0 "$pid" 2>/dev/null || fail "$f (process $pid) did not stop"
    rm -f "${NET:?}/${f:?}.pid"
  done
}
rpc() { curl -sf -H 'content-type: application/json' --data "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"$1\",\"params\":[${2:-}]}" "http://127.0.0.1:${RETH_HTTP_PORT:-8545}" | jq -c .result; }
wait_reth() {
  for _ in $(seq 1 60); do rpc eth_chainId >/dev/null 2>&1 && break; sleep 1; done
  rpc eth_chainId >/dev/null || fail "reth does not answer"
  "$NETREPO/network/reth/check.sh"
  # The container runs the image under test and no other: launch.sh took it from the copy's PINS.
  is "$(docker inspect -f '{{.Image}}' "${RETH_CONTAINER:-cze-reth}")" "$(docker image inspect -f '{{.Id}}' "$OSTIA_NODE_IMAGE")" "the image reth runs"
}
# <number>: the time in the header of that block (or of "latest"), as a decimal number.
block_time() { printf '%d' "$(rpc eth_getBlockByNumber "\"$1\",false" | jq -r .timestamp)"; }
hex() { printf '0x%x' "$1"; }
mldsa() { python3 "$ROOT/tests/demo_mldsa.py" "$@"; }

# The two program keys: A is the chain's, B is the one it is switched to (the key, the ZisK root and the rules hash of each).
VK_A=$(printf 'cd%.0s' $(seq 32)); RC_A=$(printf 'ef%.0s' $(seq 32)); RULES_A=$(printf '12%.0s' $(seq 32))
VK_B=$(printf 'ab%.0s' $(seq 32)); RC_B=$(printf '34%.0s' $(seq 32)); RULES_B=$(printf '56%.0s' $(seq 32))
PROGRAM_A="$VK_A/$RC_A/$RULES_A"; PROGRAM_B="$VK_B/$RC_B/$RULES_B"

step "the scripts with the node image as reth's image, the demo's keys and funded genesis"
"$ROOT/node/tests/with-image.sh" "$NETREPO" "$OSTIA_NODE_IMAGE"
"$ROOT/demo/prepare.sh"
export CZE_GENESIS_FILE=$DEMO/genesis.json
PY=$CZE_STATE_DIR/venv/bin/python3
evm() { "$PY" "$ROOT/demo/evm.py" "$@"; }
canton() { "$PY" "$ROOT/demo/canton.py" "$@"; }

step "reth on the node image, through launch.sh (persistent, discovery off), on a genesis with no ostiaMlDsa"
"$NETREPO/network/make-state.sh"
FIELDS=$ROOT/network/mldsa-fields.py
"$FIELDS" check "$CZE_STATE_DIR/genesis.json" --absent >/dev/null
cp "$CZE_STATE_DIR/genesis.json" "$WORK/genesis.before-field.json"
mkdir -p "$CZE_STATE_DIR/reth-data"; : > "$CZE_STATE_DIR/reth-data/.keep"
CZE_RESUME=1 "$NETREPO/network/reth/launch.sh"
wait_reth
GENESIS_HASH=$(rpc eth_getBlockByNumber '"0x0",false' | jq -r .hash)
GENESIS_STATE_ROOT=$(rpc eth_getBlockByNumber '"0x0",false' | jq -r .stateRoot)

step "the Daml package, and the sidecars on key A: the real one for legs, the stand-in in front of it for verify2"
tools=$("$ROOT/network/canton/fetch.sh")
CANTON_JAR=$(sed -n 's/^CANTON_JAR=//p' <<<"$tools")
export CZE_TOOLS_DIR=${CZE_TOOLS_DIR:-$CZE_STATE_DIR/tools}
CZE_DAR=$("$ROOT/network/canton/build-dar.sh"); export CZE_DAR
"$ROOT/network/canton/dar-id.sh" "$CZE_DAR" > "$NET/dar.txt"
cargo build --release --locked --manifest-path "$ROOT/sidecar/Cargo.toml"
# <vk> <root> <zisk release>: the three sidecar processes of a chain with that key (the real one, and a stand-in on each port Canton calls).
start_sidecars() {
  local vk=$1 rc=$2 release=$3 proof port
  proof=$(printf 'ee%.0s' $(seq 768))$vk$rc
  background real-sidecar "$ROOT/sidecar/target/release/zk-sidecar" --program-vk "$vk" --root-c "$rc" --zisk-release "$release" --listen 127.0.0.1:9085
  for port in 8085 8086; do
    background "stand-in-$port" python3 "$ROOT/tests/demo_sidecar.py" "$port" 9085 "$vk" "$rc" "$proof"
  done
  for _ in $(seq 1 30); do curl -sf http://127.0.0.1:9085/api/v1/version >/dev/null && break; sleep 1; done
  curl -sf http://127.0.0.1:9085/api/v1/version >/dev/null || fail "the real sidecar does not answer"
  for port in 8085 8086; do
    for _ in $(seq 1 30); do curl -sf "http://127.0.0.1:$port/" >/dev/null && break; sleep 1; done
    curl -sf "http://127.0.0.1:$port/" >/dev/null || fail "the stand-in on $port does not answer"
  done
  # The fake prover writes proofs of this key, which the stand-ins accept.
  export DEMO_PROOF_PROGRAM_VK=$vk DEMO_PROOF_ROOT_C=$rc
}
start_sidecars "$VK_A" "$RC_A" 1.4.0

step "Canton, and the chain under key A"
background canton java -Xmx3g -jar "$CANTON_JAR" daemon -c "$ROOT/network/canton/canton.conf" --bootstrap "$ROOT/network/canton/bootstrap.canton" --no-tty
for _ in $(seq 1 600); do
  grep -q "BOOTSTRAP DONE" "$NET/logs/canton.log" && break
  kill -0 "$(cat "$NET/canton.pid")" 2>/dev/null || fail "Canton stopped"
  sleep 1
done
grep -q "BOOTSTRAP DONE" "$NET/logs/canton.log" || fail "the bootstrap did not finish"
python3 "$ROOT/network/canton/propose.py" --genesis-hash "${GENESIS_HASH#0x}" --genesis-state-root "${GENESIS_STATE_ROOT#0x}" --program-vk "$VK_A" --root-c "$RC_A" --rules-hash "$RULES_A" | tee "$NET/chain.json"
# The chain's record of its guest, as network/up.sh writes it.
write_guest() {   # <vk> <root> <rules> <zisk release>
  printf 'elf_sha256=%s\nprogramVK=0x%s\nrootC=0x%s\nrulesHash=%s\nzisk=%s\n' "$(printf '00%.0s' $(seq 32))" "$1" "$2" "$3" "$4" > "$NET/guest.txt"
}
write_guest "$VK_A" "$RC_A" "$RULES_A" 1.4.0
# shellcheck disable=SC1091
. "$CZE_STATE_DIR/canton/parties.env"
export CZE_MAKE_INPUT_CMD=$ROOT/builder/tests/fake-make-input.sh CZE_PROVE_CMD=$ROOT/tests/demo_fake_prove.sh

# <ZkChain|BlockRecord|DepositRequest|ProgramProposal>: the active contracts of that template, as tests/demo_package_probe.py prints them.
probe() { "$PY" "$ROOT/tests/demo_package_probe.py" "$CZE_STATE_DIR" "$1"; }
chain_programs() { local one; one=$(probe ZkChain | jq -c '.programs'); [ "$(jq length <<<"$one")" = 1 ] || fail "not exactly one ZkChain: $one"; jq -r '.[0]' <<<"$one"; }
head_number() { canton status | jq -r '.chain[0].headNumber'; }
# One builder run: prints the builder's JSON line; the exit status is the builder's.
build() {
  CZE_GENESIS=$CZE_STATE_DIR/genesis.json CZE_LEDGER_USER=builder CZE_BUILDER_PARTY=$BUILDER_PARTY CZE_FEE_RECIPIENT=0x0000000000000000000000000000000000000fee \
    "$PY" "$ROOT/builder/builder.py" once --read-as "$OPERATOR_PARTY" --read-as "$GATEWAY_PARTY" --disclosed "$DEMO/disclosed.json"
}
CUR_T=none   # ostiaMlDsa.time of the chain's genesis copy at this stage
# <lines of $FAKE_LOG before the builder ran>: every input the builder made since was made from the chain's own genesis copy (the file reth reads), and that
# file has the ostiaMlDsa of the current stage (none: no field). The guest stops on any config but the one it was built from.
check_inputs() {
  local gen=$CZE_STATE_DIR/genesis.json n=0 line file
  while read -r line; do
    read -r _ _ _ file _ <<<"$line"
    [ "$file" = "$gen" ] || fail "make-input got $file, not the chain's genesis copy $gen"
    n=$((n + 1))
  done < <(tail -n +$(( $1 + 1 )) "$FAKE_LOG" | grep '^make-input ')
  [ "$n" -ge 1 ] || fail "the builder made no input"
  if [ "$CUR_T" = none ]; then "$FIELDS" check "$gen" --absent >/dev/null || fail "the genesis copy has ostiaMlDsa, the stage has none"
  else "$FIELDS" check "$gen" --present --time "$CUR_T" "${SETTINGS[@]}" --base "$WORK/genesis.before-field.json" >/dev/null || fail "the genesis copy's ostiaMlDsa is not the stage's (time $CUR_T)"; fi
}
# <block number> <legs> <what>: one block commits, Canton's head is that block, and reth's finalized block is the builder's.
block() {
  local out status lines
  lines=$(wc -l < "$FAKE_LOG")
  set +e; out=$(build); status=$?; set -e
  echo "$out" | jq -c .
  check_inputs "$lines"
  is "$status" 0 "the builder's exit status for $3 ($out)"
  is "$(jq -r .committed <<<"$out")" true "$3 committed"
  is "$(jq -r .number <<<"$out")" "$1" "$3's block number"
  is "$(jq -r .legs <<<"$out")" "$2" "$3's legs"
  is "$(head_number)" "$1" "Canton's head after $3"
  is "$(rpc eth_getBlockByNumber '"finalized",false' | jq -r .hash)" "$(jq -r .blockHash <<<"$out")" "reth's finalized block after $3"
}
# <label>: U deposits 10 TKB and claims 10 wTKB.
deposit() {
  local made id before after=""
  before=$(probe DepositRequest | jq '.contracts | length')
  made=$(canton deposit "$1" "$U_ADDR" 10); id=$(jq -r .depositId <<<"$made")
  evm claim u "$id" "$WTKB" 10 | jq -r .tx > /dev/null
  for _ in $(seq 1 30); do   # the request reaches the operator's participant a moment after the depositor's commit
    after=$(probe DepositRequest | jq '.contracts | length')
    [ "$after" -gt "$before" ] && break
    sleep 1
  done
  [ "$after" -gt "$before" ] || fail "the request of $1 did not reach the operator's participant"
}
U_ADDR=$(jq -r .u "$DEMO/addresses.json")

# The probe contracts (node/tests/probe.py): PROBE12, PROBE13 and PROBE14 each call one address and keep what came back in their storage slots 0 to 3:
# success, the size of the return data, its first word and the gas between the two GAS readings that surround the call.
send_tx() { "$PY" "$ROOT/tests/demo_mldsa.py" send "$DEMO" "$@"; }   # <to|create> <data> <gas>: prints {"sent": hash} or {"refused": reason}
CREATE_GAS=400000
create_probe() { local r; r=$(send_tx create "$(mldsa initcode)" $CREATE_GAS); jq -e 'has("sent")' <<<"$r" >/dev/null || fail "the probe's creation was refused: $r"; jq -r .sent <<<"$r"; }
address_of_creation() { local a; a=$(rpc eth_getTransactionReceipt "\"$1\"" | jq -r '.contractAddress // empty'); [ -n "$a" ] || fail "no contract address in the receipt of $1"; echo "$a"; }
# <probe> <slot> <block number or tag>: a storage slot of the probe as a decimal number.
slot() { printf '%d' "$(rpc eth_getStorageAt "\"$1\",\"$(hex "$2")\",\"$(hex "$3")\"" | jq -r .)"; }
call_gas=1000000
TX_GAS=1500000
# The vectors the demo calls with, the same before T and at T: the first valid (or invalid, CZE_MLDSA_KIND) one of each size, a message of 32 bytes.
V12=$(mldsa vector "$VECTORS" 0x12 "$KIND" 32); V13=$(mldsa vector "$VECTORS" 0x13 "$KIND" 32)
CALL12=$(mldsa call 0x12 $call_gas "$(jq -r .input <<<"$V12")")
CALL13=$(mldsa call 0x13 $call_gas "$(jq -r .input <<<"$V13")")
CALL14=$(mldsa call 0x14 $call_gas "$(mldsa junk 5300)")
GAS12=$(jq -r .gas <<<"$V12"); GAS13=$(jq -r .gas <<<"$V13")
WORD12=$([ "$KIND" = valid ] && echo 1 || echo 0)
COLD=2600; WARM=100   # EIP-2929: what a call to an account costs when it is not in the access set, and when it is (a precompile is)
# <block> <description>: the three calls in a block; the transactions are in it and all succeeded.
send_calls() {
  local h
  for pair in "$PROBE12:$CALL12" "$PROBE13:$CALL13" "$PROBE14:$CALL14"; do
    h=$(send_tx "${pair%%:*}" "${pair#*:}" $TX_GAS); jq -e 'has("sent")' <<<"$h" >/dev/null || fail "the pool refused a call to ${pair%%:*}: $h"
    CALL_TXS+=("$(jq -r .sent <<<"$h")")
  done
}
check_receipts() {   # <block number>
  for h in "${CALL_TXS[@]}"; do
    is "$(rpc eth_getTransactionReceipt "\"$h\"" | jq -r '.status + " " + .blockNumber')" "0x1 $(hex "$1")" "the receipt of the call $h"
  done
  CALL_TXS=()
}
CALL_TXS=()

step "stage 1: the chain under key A, reth on the node image, no ostiaMlDsa"
is "$(chain_programs)" "$PROGRAM_A" "the program the chain holds at the start"
canton upload-dars >/dev/null
canton setup >/dev/null
evm deploy | jq -r .tx > /dev/null
made=$(evm register v "Wrapped TKB" wTKB); WTKB=$(jq -r .token <<<"$made")
T1=$(create_probe); T2=$(create_probe); T3=$(create_probe)
block 1 0 "the setup block under key A (with the three probes)"
PROBE12=$(address_of_creation "$T1"); PROBE13=$(address_of_creation "$T2"); PROBE14=$(address_of_creation "$T3")
[ "$PROBE12" != "$PROBE13" ] && [ "$PROBE13" != "$PROBE14" ] || fail "the probes share an address"
canton register-token "$WTKB" >/dev/null
canton accept u >/dev/null
deposit dep-1
block 2 1 "the first deposit's block under key A"
# No field: a call to 0x12 is a call to an account with no code (success, nothing returned, the cold access cost).
send_calls
block 3 0 "a block of calls to 0x12, 0x13 and 0x14 under key A, before any switch"
check_receipts 3
for p in "$PROBE12" "$PROBE13" "$PROBE14"; do
  is "$(slot "$p" 0 3)/$(slot "$p" 1 3)/$(slot "$p" 2 3)" "1/0/0" "the success, return size and word of $p before the switch"
done
GAS12_PLAIN=$(slot "$PROBE12" 3 3); GAS13_PLAIN=$(slot "$PROBE13" 3 3); GAS14_PLAIN=$(slot "$PROBE14" 3 3)

# The switch of a running chain, in the order the README gives: <label> <vk> <root> <rules> <ZisK release> <ostiaMlDsa.time T> <Canton's head>.
# The producer is stopped throughout (the builder is run by hand, one block at a time, so none runs between the steps).
switch_program() {
  local label=$1 vk=$2 rc=$3 rules=$4 release=$5 t=$6 head=$7 head_hash r
  P_VK=$vk; P_RC=$rc; P_RULES=$rules
  echo "a. the operator proposes the program while the producer still runs; the genesis copy has no ostiaMlDsa yet"
  "$FIELDS" check "$CZE_STATE_DIR/genesis.json" --absent >/dev/null
  r=$(program_step 7575 propose --dry-run); jq -e '.dryRun == true and .submitted == false' <<<"$r" >/dev/null || fail "the dry run of the program proposal: $r"
  is "$(probe ProgramProposal | jq '.contracts | length')" 0 "the program proposals after the dry run"
  r=$(program_step 7575 propose); jq -e '.submitted == true and .alreadyProposed == false' <<<"$r" >/dev/null || fail "the program proposal: $r"
  [ "$(chain_programs)" != "$vk/$rc/$rules" ] || fail "the chain holds the program of $label before the acceptance"
  echo "b. the producer is stopped: no builder runs from here until step f"
  ! pgrep -f "builder/builder.py" >/dev/null || fail "a builder is running"
  head_hash=$(rpc eth_getBlockByNumber '"latest",false' | jq -r .hash)
  is "$(head_number)" "$head" "Canton's head at the switch to $label"
  is "$(printf '%d' "$(rpc eth_blockNumber | jq -r .)")" "$head" "reth's head at the switch to $label"
  echo "c. ostiaMlDsa (time $t) goes into the genesis copy, and reth restarts on its data, on the node image"
  "$FIELDS" add "$CZE_STATE_DIR/genesis.json" --time "$t" "${SETTINGS[@]}" >/dev/null
  CUR_T=$t
  "$FIELDS" check "$CZE_STATE_DIR/genesis.json" --present --time "$t" "${SETTINGS[@]}" --base "$WORK/genesis.before-field.json" >/dev/null
  docker stop -t 60 "${RETH_CONTAINER:-cze-reth}" >/dev/null
  docker rm -f "${RETH_CONTAINER:-cze-reth}" >/dev/null
  CZE_PERSIST=1 CZE_RESUME=1 "$NETREPO/network/reth/launch.sh"
  wait_reth
  is "$(rpc eth_getBlockByNumber '"0x0",false' | jq -r .hash)" "$GENESIS_HASH" "the hash of reth's genesis after the restart for $label"
  is "$(rpc eth_getBlockByNumber '"latest",false' | jq -r .hash)" "$head_hash" "reth's head after the restart for $label"
  is "$(printf '%d' "$(rpc eth_blockNumber | jq -r .)")" "$head" "reth's head number after the restart for $label"
  echo "d. both sidecars restart with the key of $label, and the chain's guest.txt records it"
  stop_background real-sidecar stand-in-8085 stand-in-8086
  sleep 1
  start_sidecars "$vk" "$rc" "$release"
  write_guest "$vk" "$rc" "$rules" "$release"
  echo "e. the confirmer accepts the program the operator proposed before the pause, a dry run first"
  r=""
  for _ in $(seq 1 30); do   # the proposal reaches the confirmer's participant a moment after the operator's commit
    r=$(program_step 7576 accept --dry-run 2>/dev/null) && break
    r=""; sleep 1
  done
  jq -e '.step == "accept" and .dryRun == true and .submitted == false' <<<"$r" >/dev/null || fail "the dry run of the program acceptance: $r"
  r=$(chain_programs); [ "$r" != "$vk/$rc/$rules" ] || fail "the chain holds the program of $label before the acceptance"
  r=$(program_step 7576 accept); jq -e '.submitted == true' <<<"$r" >/dev/null || fail "the program acceptance: $r"
  is "$(chain_programs)" "$vk/$rc/$rules" "the program the chain holds after the acceptance"
  is "$(probe ProgramProposal | jq '.contracts | length')" 0 "the program proposals after the acceptance (it is used up)"
  is "$(head_number)" "$head" "Canton's head after the switch (no block was made in between)"
  echo "f. the producer starts again"
}
program_step() {   # <participant port> <propose|accept> [--dry-run]: network/external/setup.py --program-step on one participant, which has no login here
  local port=$1 step=$2; shift 2
  CZE_LEDGER_NO_AUTH=1 python3 "$ROOT/network/external/setup.py" --ledger-url "http://127.0.0.1:$port" --program-step "$step" --program-vk "$P_VK" --root-c "$P_RC" --rules-hash "$P_RULES" "$@" 2> "$WORK/setup.err" \
    || { cat "$WORK/setup.err" >&2; fail "setup.py --program-step $step on $port failed"; }
}

# The guest, built from the genesis copy that has the field (the bytes reth reads and the input tool is given), in the background while the chain goes on: it only
# has to be there for step 5. The ZisK emulator runs it.
ELF=${CZE_GUEST_ELF:-$WORK/guest.elf}
build_elf() {   # <genesis copy>: cargo-zisk's build, as prover/build-guest.sh does it (the fixed folder, the remapped paths), without the key setup that needs a proving key
  (
    cd "$ROOT"
    # shellcheck disable=SC1091
    . "$ROOT/prover/guest-env.sh"
    export PATH="$ZISK_DIR/bin:$HOME/.cargo/bin:$PATH"
    guest_prepare_build "$1"
    guest_build_env
    export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-2}
    cd "$GUEST_BUILD_PKG" && cargo-zisk build --release
    for c in "$CARGO_TARGET_DIR/elf/riscv64ima-zisk-zkvm-elf/release/zec-reth" "$GUEST_BUILD_PKG/target/elf/riscv64ima-zisk-zkvm-elf/release/zec-reth"; do
      if [ -f "$c" ]; then cp "$c" "$ELF.part" && mv "$ELF.part" "$ELF"; exit 0; fi
    done
    echo "the guest ELF is not under $CARGO_TARGET_DIR or $GUEST_BUILD_PKG/target" >&2; exit 1
  )
}
ELF_PID=""

step "stage 2: the switch to key B, ostiaMlDsa.time = T in the chain's genesis copy"
T=$(( $(date +%s) + T_SECONDS ))
switch_program B "$VK_B" "$RC_B" "$RULES_B" 1.4.0 "$T" 3
if [ "${CZE_MLDSA_NO_EMULATOR:-0}" != 1 ] && [ ! -s "$ELF" ]; then
  [ -x "$ZISKEMU" ] || fail "the emulator $ZISKEMU is not there: install ZisK (tests/demo_zisk_cpu_install.sh) or set CZE_ZISKEMU, or CZE_MLDSA_NO_EMULATOR=1 to leave step 5 out"
  cp "$CZE_STATE_DIR/genesis.json" "$WORK/genesis.with-field.json"
  build_elf "$WORK/genesis.with-field.json" > "$WORK/elf-build.log" 2>&1 &
  ELF_PID=$!; pids+=("$ELF_PID")
fi

# The inputs of the emulator step: the block, its execution witness and the chain's genesis copy, taken as soon as the block is reth's head.
capture() {   # <number> <folder>
  mkdir -p "$2"
  rpc eth_getBlockByNumber "\"$(hex "$1")\",true" > "$2/block.json"
  rpc debug_executionWitness "\"$(hex "$1")\"" > "$2/witness.json"
  jq -e '.hash' "$2/block.json" >/dev/null || fail "block $1 could not be read from reth"
  jq -e '.state' "$2/witness.json" >/dev/null || fail "the witness of block $1 could not be read from reth"
}

step "stage 3: the last block before T, under key B: 0x12 and 0x13 are plain accounts"
send_calls
block 4 0 "the block of calls before T, under key B"
check_receipts 4
BEFORE_TIME=$(block_time latest)
[ "$BEFORE_TIME" -lt "$T" ] || fail "block 4 is at $BEFORE_TIME, not before T = $T: raise CZE_MLDSA_T_SECONDS (it is $T_SECONDS)"
BEFORE_HASH=$(rpc eth_getBlockByNumber '"latest",false' | jq -r .hash)
for p in "$PROBE12" "$PROBE13" "$PROBE14"; do
  is "$(slot "$p" 0 4)/$(slot "$p" 1 4)/$(slot "$p" 2 4)" "1/0/0" "the success, return size and word of $p before T"
done
is "$(slot "$PROBE12" 3 4)" "$GAS12_PLAIN" "the gas of the call to 0x12 before T (a plain account, as before the switch)"
is "$(slot "$PROBE13" 3 4)" "$GAS13_PLAIN" "the gas of the call to 0x13 before T"
capture 4 "$WORK/before"
# At the latest block (before T) the same call through eth_call is a plain one too: the probe answers success, no return data, no word.
ZERO=$(printf '0%.0s' $(seq 64))
latest_call=$(rpc eth_call "{\"to\":\"$PROBE12\",\"data\":\"0x$CALL12\",\"gas\":\"0x1312d00\"},\"latest\"" | jq -r .)
is "${latest_call:2:64}/${latest_call:66:64}/${latest_call:194:64}" "${ZERO:0:63}1/$ZERO/$ZERO" "the probe's answer at the latest block (before T) for 0x12"

step "stage 4: the first block at or after T: 0x12 and 0x13 answer, 0x14 does not"
echo "waiting for T = $T"
while [ "$(date +%s)" -le "$T" ]; do sleep 2; done
send_calls
block 5 0 "the block of calls at or after T, under key B"
check_receipts 5
AFTER_TIME=$(block_time latest)
[ "$AFTER_TIME" -ge "$T" ] || fail "block 5 is at $AFTER_TIME, before T = $T"
AFTER_HASH=$(rpc eth_getBlockByNumber '"latest",false' | jq -r .hash)
# Success, 32 bytes back, the word the signature gives; the gas is the plain call's with the cold access taken out and the warm one and the rule's gas put in.
is "$(slot "$PROBE12" 0 5)/$(slot "$PROBE12" 1 5)/$(slot "$PROBE12" 2 5)" "1/32/$WORD12" "the success, return size and word of 0x12 at T"
is "$(slot "$PROBE13" 0 5)/$(slot "$PROBE13" 1 5)/$(slot "$PROBE13" 2 5)" "1/32/$WORD12" "the success, return size and word of 0x13 at T"
is "$(slot "$PROBE12" 3 5)" "$(( GAS12_PLAIN - COLD + WARM + GAS12 ))" "the gas of the call to 0x12 at T (the rule's $GAS12 and the warm access)"
is "$(slot "$PROBE13" 3 5)" "$(( GAS13_PLAIN - COLD + WARM + GAS13 ))" "the gas of the call to 0x13 at T (the rule's $GAS13 and the warm access)"
is "$(slot "$PROBE14" 0 5)/$(slot "$PROBE14" 1 5)/$(slot "$PROBE14" 2 5)" "1/0/0" "0x14 at T (it is not served)"
is "$(slot "$PROBE14" 3 5)" "$GAS14_PLAIN" "the gas of the call to 0x14 at T (a plain account)"
latest_call=$(rpc eth_call "{\"to\":\"$PROBE12\",\"data\":\"0x$CALL12\",\"gas\":\"0x1312d00\"},\"latest\"" | jq -r .)
is "${latest_call:2:64}/${latest_call:66:64}" "${ZERO:0:63}1/${ZERO:0:62}20" "the probe's answer at the latest block (at or after T) for 0x12: success, 32 bytes back"
capture 5 "$WORK/after"
is "$(chain_programs)" "$PROGRAM_B" "the program the chain holds after T"

step "stage 5: the guest, run in the emulator on the blocks before T and at T, gives reth's block hashes"
if [ "${CZE_MLDSA_NO_EMULATOR:-0}" = 1 ]; then
  echo "(left out: CZE_MLDSA_NO_EMULATOR=1)"
else
  if [ -n "$ELF_PID" ]; then
    wait "$ELF_PID" || fail "the guest build failed (the log is printed below)"
  fi
  [ -s "$ELF" ] || fail "there is no guest ELF at $ELF"
  echo "the guest ELF: $(sha256sum "$ELF" | cut -d' ' -f1)"
  emulated() {   # <folder>: the block hash the guest commits for the block in that folder
    local out hash
    "$ROOT/prover/make-input.sh" "$1/block.json" "$1/witness.json" "$CZE_STATE_DIR/genesis.json" "$1/input.bin" || fail "the input tool failed on $1"
    out=$("$ZISKEMU" -e "$ELF" -i "$1/input.bin" --max-input-mem 536870912 2>&1) || { echo "$out" | tail -n 30 >&2; fail "the emulator failed on $1"; }
    hash=$(grep -aoE 'Block Hash: 0x[0-9a-f]{64}' <<<"$out" | head -n 1 | cut -d' ' -f3 || true)
    [ -n "$hash" ] || { echo "$out" | tail -n 30 >&2; fail "the emulator printed no block hash for $1"; }
    echo "$hash"
  }
  is "$(emulated "$WORK/before")" "$BEFORE_HASH" "the guest's block hash for the last block before T (block 4)"
  is "$(emulated "$WORK/after")" "$AFTER_HASH" "the guest's block hash for the first block at or after T (block 5)"
fi
echo "PASS: the chain was switched from key A to key B at block 3 with ostiaMlDsa.time = T = $T, reth on the node image kept its head and genesis hash; block 4 (time $BEFORE_TIME, before T) had 0x12 and 0x13 as plain accounts and block 5 (time $AFTER_TIME, at or after T) served them with the rule's answer and gas, 0x14 never; the guest in the emulator gave reth's hashes for both"
