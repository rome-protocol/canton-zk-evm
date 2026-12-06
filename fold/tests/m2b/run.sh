#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
#
# The M2b measurement of the fold circuit on real leaves of the live chain (fold/MEASUREMENTS.md), on a prover machine with a GPU and about 100 GB of
# disk. One stage at a time, or `all`; each stage logs under $W/log and is safe to run again. The summary lines go to stdout, the rest to the logs.
#
# Usage: run.sh <stage>...      install node elf setup start leaves swap beside bits wasm chain folders_chain verify_chain balanced folders_balanced verify_balanced pack
#                               (all = every stage, in this order: the gate rows (swap, beside, bits) come before the long chains, and the chain's folder and
#                               verify rows before the balanced folds, so a cut in the balanced 2,400 does not lose them; `folders` and `verify` = both shapes.
#                               The chain keeps every fold's row and each window's proof as the fold is done, so a cut run still packs what it got to.)
# A stage that fails stops the script for install node elf setup start leaves; the others run on and the exit code is 1.
# Environment (all but W have defaults):
#   W               the work folder (required)
#   M2B_ELF         the live guest's ELF, or M2B_GENESIS: the chain's genesis file, from which prover/build-guest.sh builds it (its SHA-256 is checked)
#   M2B_READ_BASE   the archive's public read address (https), M2B_NAMES: a file with the object names of the block manifests (blocks/<chain>/<n>-<hash>.json)
#   M2B_PROBE       the guest input of one real block, the leaf the "beside" stage proves; M2B_HEAVY the heaviest real input there is, for its leaf right after a fold
#                   (default: the probe)
#   M2B_FIRST, M2B_CHAIN_ID   the first block of the windows (default 138534) and the chain's id (default 770101)
#   M2B_GPU=1       0 for a CPU-only dry run (no --gpu, no GPU sampler)
#   M2B_REAL        how many real leaves to fetch (default 2400, the cap; fewer when the chain has fewer blocks: windows past them repeat the same leaves)
#   M2B_WINDOWS     window sizes (default 2,3,8,260,2400); M2B_BALANCED the sizes folded as a balanced tree (default 8,260,2400); M2B_LEAVES leaves a phase (100)
#   M2B_RESULT      where `pack` leaves the files to bring back (default $W/result)
# The key pins are fold/keys/3e036233.PINS (the live chain's key, its fold root).
# A stage's own failures are returned with `|| return 1` (set -e does not act inside a function called as `if ! stage`); the stages are called by name.
# shellcheck disable=SC2329
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
SRC=$(cd "$here/../../.." && pwd)
: "${W:?W is the work folder}"
mkdir -p "$W/log" "$W/out"
W=$(cd "$W" && pwd)
OUT=$W/out
GPU=${M2B_GPU:-1}
WINDOWS=${M2B_WINDOWS:-2,3,8,260,2400}
BALANCED=${M2B_BALANCED:-8,260,2400}
LEAVES=${M2B_LEAVES:-100}
KP=$SRC/fold/keys/3e036233.PINS
ELF=$W/zec-reth.elf
fail() { echo "FAIL: $*" >&2; exit 1; }
say() { echo "[$(date -u +%H:%M:%S)] $*"; }
# A pin of the key file, else of fold/PINS (the leaves' root and the circuit's settings are not per chain).
pin() { { sed -n "s/^$1=//p" "$KP"; sed -n "s/^$1=//p" "$SRC/fold/PINS"; } | head -n1; }
# shellcheck disable=SC1090,SC1091
. "$SRC/PINS"
export PATH=$W/node/bin:$HOME/.cargo/bin:$HOME/.zisk/bin:$PATH
export CZE_PROVER_STATE=$W/state
FIRST_BLOCK=${M2B_FIRST:-138534}
CHAIN_ID=${M2B_CHAIN_ID:-770101}

setup_home() { echo "$W/setup/run-1/home"; }
progs() { echo "$W/setup/run-1/programs"; }
zk_fold() { echo "$SRC/fold/target/release/zk-fold"; }
m2b() { python3 "$here/m2b.py" "$@"; }
timed() { # timed NAME CMD...: runs the command, logs to $W/log/NAME.log, writes the seconds to $OUT/time-NAME
  local n=$1 t0 rc=0
  shift
  t0=$(date +%s.%N)
  "$@" > "$W/log/$n.log" 2>&1 || rc=$?
  awk -v a="$t0" -v b="$(date +%s.%N)" 'BEGIN { printf "%.2f\n", b - a }' > "$OUT/time-$n"
  say "$n: rc=$rc, $(cat "$OUT/time-$n") s"
  return "$rc"
}

stage_install() {
  local cpu=0
  [ "$GPU" = 1 ] || cpu=1
  ZISK_CPU_ONLY=$cpu ZISK_KEY_FAMILY=blake3 timed install bash "$SRC/prover/install.sh"
}

stage_node() {
  if [ "$(node -v 2> /dev/null || true)" != "v$NODE_VERSION" ]; then
    curl -sSfL -o "$W/node.tar.xz" "https://nodejs.org/dist/v${NODE_VERSION}/node-v${NODE_VERSION}-linux-x64.tar.xz" || return 1
    echo "$NODE_SHA256  $W/node.tar.xz" | sha256sum -c - || return 1
    rm -rf "$W/node"
    mkdir -p "$W/node"
    tar -xJf "$W/node.tar.xz" -C "$W/node" --strip-components=1 || return 1
  fi
  say "node $(node -v)"
}

stage_elf() {
  if [ -n "${M2B_ELF:-}" ]; then
    cp "$M2B_ELF" "$ELF" || return 1
  else
    [ -n "${M2B_GENESIS:-}" ] || fail "M2B_ELF or M2B_GENESIS is needed"
    CZE_GUEST_ELF=$ELF timed elf-build bash "$SRC/prover/build-guest.sh" "$M2B_GENESIS" || return 1
  fi
  [ "$(sha256sum "$ELF" | cut -d' ' -f1)" = "$(pin FOLD_ELF_SHA256)" ] || fail "the ELF is not the guest of the key pins"
  say "elf ok: $(pin FOLD_ELF_SHA256)"
}

stage_setup() {
  # fold-setup.sh runs the setup twice and stops unless both runs agree and match the pins: its failure is the stage's.
  local rc=0
  timed setup env -u ZISK_DIR -u ZISK_HOME FOLD_KEY_PINS="$KP" bash "$SRC/prover/fold-setup.sh" "$ELF" "$HOME/.zisk/provingKey" "$W/setup" || rc=1
  grep -E "root|recurser|identical|same" "$W/log/setup.log" | tail -n 8 || true
  return "$rc"
}

# The call runs from <programs>, as the setup and fold-one.sh do, so the guest's ELF is found where the setup left it.
remote_setup_agg() ( cd "$(progs)" && env -u CARGO_TARGET_DIR -u CARGO_BUILD_TARGET_DIR cargo-zisk remote setup --aggregation "$(progs)/aggregations/ostia_fold.toml" )

stage_start() {
  local home gpu=--gpu t0
  home=$(setup_home)
  [ -d "$home" ] || fail "no setup at $home"
  [ "$GPU" = 1 ] || gpu=
  # Only the processes this script started earlier (pid files), never another run's.
  for p in worker coordinator; do
    [ ! -f "$W/$p.pid" ] || kill "$(cat "$W/$p.pid")" 2> /dev/null || true
  done
  sleep 2
  export ZISK_DIR=$home ZISK_HOME=$home
  export PATH=$home/bin:$PATH
  setsid nohup zisk-coordinator > "$W/log/coordinator.log" 2>&1 < /dev/null &
  echo $! > "$W/coordinator.pid"
  sleep 2
  : > "$W/log/worker.log"
  t0=$(date +%s)
  # shellcheck disable=SC2086
  setsid nohup zisk-worker --coordinator-url http://127.0.0.1:50051 $gpu > "$W/log/worker.log" 2>&1 < /dev/null &
  echo $! > "$W/worker.pid"
  for _ in $(seq 1 2400); do
    grep -q "Registration accepted" "$W/log/worker.log" 2> /dev/null && break
    sleep 0.5
  done
  grep -q "Registration accepted" "$W/log/worker.log" || fail "the worker was not accepted"
  echo "$(($(date +%s) - t0))" > "$OUT/time-worker-ready"
  say "worker ready after $(cat "$OUT/time-worker-ready") s"
  timed remote-setup-aggregation remote_setup_agg || return 1
  if [ -n "$gpu" ]; then nvidia-smi --query-gpu=name,memory.used,memory.total --format=csv,noheader | tee "$OUT/gpu-after-setup.txt"; fi
  return 0
}

env_zisk() {
  ZISK_DIR=$(setup_home)
  export ZISK_DIR ZISK_HOME=$ZISK_DIR
  export PATH=$ZISK_DIR/bin:$PATH
}

fold_common() { echo --src "$SRC" --zk-fold "$(zk_fold)" --agg-toml "$(progs)/aggregations/ostia_fold.toml" --lock "$W/prover.lock" --out "$OUT/m2b"; }

stage_leaves() {
  [ -n "${M2B_READ_BASE:-}" ] && [ -n "${M2B_NAMES:-}" ] || fail "M2B_READ_BASE and M2B_NAMES are needed"
  m2b leaves --base "$M2B_READ_BASE" --names "$M2B_NAMES" --chain-id "$CHAIN_ID" --first "$FIRST_BLOCK" --count "${M2B_REAL:-2400}" --program-vk "$(pin FOLD_PROGRAM_VK)" --out "$OUT/m2b" 2>&1 | tee "$W/log/leaves.log" || return 1
  cargo build --release --locked --bin zk-fold --manifest-path "$SRC/fold/Cargo.toml" > "$W/log/zkfold-build.log" 2>&1 || return 1
}

stage_chain() {
  env_zisk
  # shellcheck disable=SC2046
  m2b folds $(fold_common) --shape chain --windows "$WINDOWS" 2>&1 | tee "$W/log/chain.log" | cut -c1-600
}

stage_balanced() {
  env_zisk
  # shellcheck disable=SC2046
  m2b folds $(fold_common) --shape balanced --windows "$BALANCED" 2>&1 | tee "$W/log/balanced.log" | cut -c1-600
}

stage_swap() {
  env_zisk
  # shellcheck disable=SC2046
  m2b swap $(fold_common) 2>&1 | tee "$W/log/swap.log"
}

stage_beside() {
  env_zisk
  # The guest's own setup on the worker (what the builder's first leaf needs); a leaf proof is then a plain `remote prove`.
  timed remote-setup-guest cargo-zisk remote setup -e "$ELF" || return 1
  [ -n "${M2B_PROBE:-}" ] || fail "M2B_PROBE (the input of one real block) is needed"
  # shellcheck disable=SC2046
  m2b beside $(fold_common) --elf "$ELF" --input "$M2B_PROBE" --heavy-input "${M2B_HEAVY:-$M2B_PROBE}" --leaves "$LEAVES" 2>&1 | tee "$W/log/beside.log"
}

stage_bits() {
  # The fold's level is vadcop_final's (the verifier's choice, text in m2b.py) unless the setup left starkinfo of its own in the recurser's folder; the stage checks that.
  m2b bits --proving-key "$HOME/.zisk/provingKey" --setup-home "$(setup_home)" --out "$OUT/m2b" 2>&1 | tee "$W/log/bits.log"
}

folders_of() { # folders_of SHAPE WINDOWS DIR
  local sizes
  sizes=$(echo "$2" | tr ',' '\n' | sort -n | tail -n1)
  m2b folder --out "$OUT/m2b" --dest "$OUT/$3" --shape "$1" --windows "$2" --hashes "$sizes" \
    --program-vk "$(pin FOLD_PROGRAM_VK)" --root-c "$(pin FOLD_LEAF_ROOT_C)" --fold-root "$(pin FOLD_ROOT)"
}

stage_folders_chain() { folders_of chain "$WINDOWS" real-chain; }
stage_folders_balanced() { folders_of balanced "$BALANCED" real-balanced; }
stage_folders() {
  local rc=0
  stage_folders_chain || rc=1
  stage_folders_balanced || rc=1
  return "$rc"
}

# wasm: builds the explorer's WebAssembly module with the STARK check (explorer/verify/build.sh) where verify_of looks for it. A failed build fails the stage, and
# the end of its log goes to the output (the log is also packed).
WASM=$SRC/explorer/public/verify/zk_explorer_verify_stark.wasm
stage_wasm() {
  # from the checkout, where rust-toolchain.toml picks the toolchain the module is built with (the driver itself runs from the work folder)
  ( cd "$SRC" && rustup target add wasm32-unknown-unknown ) > "$W/log/wasm-build.log" 2>&1 || true
  if ( cd "$SRC/explorer/verify" && sh build.sh ) >> "$W/log/wasm-build.log" 2>&1 && [ -f "$WASM" ]; then
    say "wasm: $(wc -c < "$WASM" | tr -d ' ') bytes"
  else
    tail -n 30 "$W/log/wasm-build.log"
    return 1
  fi
}

# verify_of SHAPE DIR WINDOWS: the three Rust suites on the folder (ZisK's verifier, the sidecar's verifyFold, the explorer module's export), ZisK's own check of
# each window's proof under the setup's fold key, and the explorer's WebAssembly module run in Node (the module's own runtime, not a browser).
verify_of() {
  local shape=$1 d=$2 k vk rc=0
  env_zisk
  say "native tests on $d"
  ( cd "$SRC/fold" && ZK_FOLD_REAL=$OUT/$d cargo test --release --locked --test real_fold -- --nocapture ) > "$W/log/native-fold-$d.log" 2>&1 || rc=1
  ( cd "$SRC/sidecar" && ZK_FOLD_REAL=$OUT/$d cargo test --release --locked --test fold_real -- --nocapture ) > "$W/log/native-sidecar-$d.log" 2>&1 || rc=1
  ( cd "$SRC/explorer/verify" && ZK_FOLD_REAL=$OUT/$d cargo test --release --locked --features stark --test verify a_real_fold ) > "$W/log/native-explorer-$d.log" 2>&1 || rc=1
  grep -h "^test \|verifyFold\|test result" "$W/log/native-fold-$d.log" "$W/log/native-sidecar-$d.log" "$W/log/native-explorer-$d.log" || true
  vk=$(find "$(setup_home)/recurser" -name recurser_aggregator.verkey.json | head -n1)
  for k in $(echo "$3" | tr ',' ' '); do
    local f=$OUT/m2b/windows/$shape-window-$k.proof t0
    [ -f "$f" ] || continue
    t0=$(date +%s.%N)
    cargo-zisk verify -p "$f" --setup-vk "$vk" > "$W/log/zisk-verify-$shape-$k.log" 2>&1 || rc=1
    awk -v a="$t0" -v b="$(date +%s.%N)" -v k="$k" -v s="$shape" 'BEGIN { printf "cargo-zisk verify %s window %s: %.0f ms\n", s, k, (b - a) * 1000 }' | tee -a "$OUT/zisk-verify.txt"
  done
  [ -f "$WASM" ] || stage_wasm || rc=1
  [ -f "$WASM" ] || { echo "FAIL: $WASM is not there (stage wasm)"; return 1; }
  node "$here/wasm_verify.mjs" "$WASM" "$OUT/$d" 2>&1 | tee -a "$OUT/wasm-verify.txt" || rc=1
  return "$rc"
}

stage_verify_chain() { verify_of chain real-chain "$WINDOWS"; }
stage_verify_balanced() { verify_of balanced real-balanced "$BALANCED"; }
stage_verify() {
  local rc=0
  stage_verify_chain || rc=1
  stage_verify_balanced || rc=1
  return "$rc"
}

stage_pack() {
  # The files to bring back are few and small (a serial console carries about 600 KB, sent in name order): a- : the rows and tails, b- : the test logs, c- : one fold
  # proof (413 KB, last so that it cannot push the rows out). blocks.tsv (two 64-hex values a block) is left out: blocks-head.tsv and the count stay, the hashes are the archive's.
  local r=${M2B_RESULT:-$W/result} l
  rm -rf "$r"
  mkdir -p "$r"
  head -n 12 "$OUT/m2b/blocks.tsv" > "$OUT/blocks-head.tsv" 2> /dev/null || true
  wc -l < "$OUT/m2b/blocks.tsv" > "$OUT/blocks-count.txt" 2> /dev/null || true
  ( cd "$OUT" && tar cJf "$r/a-results.tar.xz" --exclude='m2b/archive' --exclude='m2b/tmp' --exclude='m2b/windows' --exclude='m2b/blocks.tsv' -- m2b/csv time-* ./*.txt ./*.tsv 2> /dev/null || true )
  for l in coordinator worker setup chain balanced beside wasm-build; do tail -c 6000 "$W/log/$l.log" 2> /dev/null | gzip > "$r/a-log-$l.gz" || true; done
  ( cd "$W/log" && tar cJf "$r/b-tests.tar.xz" -- native-*.log zisk-verify-*.log 2> /dev/null || true )
  [ ! -f "$OUT/m2b/windows/chain-window-8.proof" ] || cp "$OUT/m2b/windows/chain-window-8.proof" "$r/c-fold-8.proof"
  ls -l "$r"
}

stages=("$@")
[ ${#stages[@]} -gt 0 ] || fail "usage: run.sh <stage>... (see the header)"
[ "${stages[0]}" != all ] || stages=(install node elf setup start leaves swap beside bits wasm chain folders_chain verify_chain balanced folders_balanced verify_balanced pack)
rc=0
for s in "${stages[@]}"; do
  say "== $s"
  if ! "stage_$s"; then
    rc=1
    say "stage $s FAILED"
    case $s in install | node | elf | setup | start | leaves) exit 1 ;; esac
  fi
done
exit "$rc"
