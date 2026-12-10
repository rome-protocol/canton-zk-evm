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
LAUNCHFN=$(grep -E '^[[:space:]]*launch\(\)' "$HERE/run.sh")
grep -q 'check.sh' <<<"$LAUNCHFN" || fail "the launch function of run.sh does not call check.sh"
# The pool-less cases need no extra flag of the node: the run uses launch.sh's own command line, with no fee cap (the fee of a transaction of the last blocks is far above reth's default).
grep -q 'CZE_RETH_TXFEECAP=0' "$HERE/run.sh" || fail "run.sh does not lift the fee cap"

# (A `grep -q` at the end of a pipe under pipefail fails now and then, when grep leaves before the first command has written all: the code of run.sh is read once, into RUNCODE.)
RUNCODE=$(grep -v '^[[:space:]]*#' "$HERE/run.sh")
# 1b. The usage header names only settings the script reads, and the real-block run neither links the copy of a chain's state in as the node's state folder (its jwt.hex would be the node's)
# nor shares the exported blocks between its two chain configs.
while read -r name; do
  grep -q "$name" <<<"$RUNCODE" || fail "the usage header of run.sh names $name, which the script never reads"
done < <(grep -E '^#' "$HERE/run.sh" | grep -oE 'FRAMES_[A-Z0-9_]+' | sort -u)
if grep -v '^[[:space:]]*#' "$HERE/run.sh" | grep -nE 'ln -s'; then
  fail "run.sh links a folder in: the scratch node's state folder is made by diff.py scratch (a new jwt.hex), and each chain config checks its own copy of the blocks"
fi
grep -q 'diffpy scratch' <<<"$RUNCODE" || fail "run.sh does not make the scratch node's state folder with diff.py scratch"
[ "$(grep -v '^[[:space:]]*#' "$HERE/run.sh" | grep -c -- '--blocks-from')" = 1 ] || fail "run.sh must check each chain config on a copy of the blocks (--blocks-from)"
grep -q 'diffpy pins' <<<"$RUNCODE" || fail "run.sh does not put the run's gas cap into its copy of PINS"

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
# 5. prove.sh: it takes the prover lock for each block, refuses to start without one, and checks the packed inputs against their hashes (a fake prove-one.sh, no prover; needs flock).
if command -v flock > /dev/null; then
  P="$WORK/prove"
  mkdir -p "$P/tests/frames/differential" "$P/prover" "$P/out/prove" "$P/run/prove"
  cp "$HERE/prove.sh" "$HERE/pack-prove.sh" "$P/tests/frames/differential/"
  cat > "$P/prover/prove-one.sh" <<'FAKE'
#!/usr/bin/env bash
# The fake prover: records whether the lock was held while it ran.
if flock -n "$FAKE_LOCK" true; then echo "lock free" >> "$FAKE_LOG"; else echo "lock held" >> "$FAKE_LOG"; fi
mkdir -p "$(dirname "$2")"; echo proof > "$2"
FAKE
  chmod +x "$P/prover/prove-one.sh"
  printf 'elf' > "$P/out/guest.elf"
  sha256sum "$P/out/guest.elf" | cut -d' ' -f1 > "$P/out/prove/ELF.sha256"
  for b in a b c; do printf 'input-%s' "$b" > "$P/out/prove/$b.bin"; done
  printf 'a.bin\t1\t0xaa\tload65\nb.bin\t2\t0xbb\tcall14\nc.bin\t3\t0xcc\tci\n' > "$P/out/prove/index.tsv"
  export FAKE_LOCK="$P/lock" FAKE_LOG="$P/log"
  PROVE=$P/tests/frames/differential/prove.sh
  if env -u OSTIA_PROVER_LOCK -u CZE_PROVER_LOCK "$PROVE" "$P/out" > /dev/null 2>&1; then fail "prove.sh ran with no prover lock named"; fi
  if OSTIA_PROVER_LOCK=relative-lock "$PROVE" "$P/out" > /dev/null 2>&1; then fail "prove.sh took a lock that is not an absolute path"; fi
  [ ! -e "$P/log" ] || fail "prove.sh proved a block before it had a lock"
  # a lock file that does not exist yet (flock would make it, and a wrong path or machine would pass): refused, nothing proved, nothing created
  if OSTIA_PROVER_LOCK="$P/no-such-lock" "$PROVE" "$P/out" > /dev/null 2>&1; then fail "prove.sh took a lock file that does not exist"; fi
  [ ! -e "$P/no-such-lock" ] && [ ! -e "$P/no-such-lock.want" ] || fail "prove.sh made a lock file that did not exist"
  [ ! -e "$P/log" ] || fail "prove.sh proved a block with a lock file that does not exist"
  if OSTIA_PROVER_LOCK="$P" "$PROVE" "$P/out" > /dev/null 2>&1; then fail "prove.sh took a folder as the lock file"; fi
  : > "$FAKE_LOCK"
  # a lock held by someone else: it waits, gives up with 75 and proves nothing
  ( flock "$FAKE_LOCK" sleep 6 ) & holder=$!
  sleep 1
  rc=0; OSTIA_PROVER_LOCK="$FAKE_LOCK" OSTIA_PROVER_LOCK_WAIT=1 "$PROVE" "$P/out" > /dev/null 2>&1 || rc=$?
  wait "$holder"
  [ "$rc" = 75 ] || fail "prove.sh did not give up with 75 on a lock that stays held (exit $rc)"
  [ ! -e "$P/log" ] || fail "prove.sh proved a block while the lock was held by another"
  # the lock free: every block is proved while this script holds it, and it is free again at the end
  OSTIA_PROVER_LOCK="$FAKE_LOCK" "$PROVE" "$P/out" > /dev/null || fail "prove.sh failed on a free lock"
  [ "$(sort -u "$P/log")" = "lock held" ] || fail "a block was proved with the lock free: $(cat "$P/log")"
  [ "$(wc -l < "$P/log")" = 3 ] || fail "prove.sh did not prove the three blocks: $(cat "$P/log")"
  flock -n "$FAKE_LOCK" true || fail "prove.sh left the lock held"
  # a waiting live proof holds <lock>.want (builder/provers.py ProverLock): no block starts while it is held, and the run goes on when it is free
  rm -f "$P/log"
  ( flock "$FAKE_LOCK.want" sleep 4 ) & holder=$!
  sleep 1
  rc=0; OSTIA_PROVER_LOCK="$FAKE_LOCK" OSTIA_PROVER_LOCK_WAIT=1 "$PROVE" "$P/out" > /dev/null 2>&1 || rc=$?
  [ "$rc" = 75 ] || fail "prove.sh did not give up with 75 on a .want that stays held (exit $rc)"
  [ ! -e "$P/log" ] || fail "prove.sh started a block while the .want of the lock was held"
  OSTIA_PROVER_LOCK="$FAKE_LOCK" "$PROVE" "$P/out" > /dev/null || fail "prove.sh failed once the .want was free"
  wait "$holder"
  [ "$(wc -l < "$P/log")" = 3 ] || fail "prove.sh did not prove the three blocks after the .want was free: $(cat "$P/log")"
  # held again between two blocks (the fake prover of the second block takes it for a moment): the next block waits for it
  rm -f "$P/log" "$P/out/prove/results.tsv"
  cat > "$P/prover/prove-one.sh" <<'FAKE2'
#!/usr/bin/env bash
# The fake prover of the second test: after its block it makes a live proof wait, which holds <lock>.want for 2 s.
if flock -n "$FAKE_LOCK" true; then echo "lock free" >> "$FAKE_LOG"; else echo "lock held" >> "$FAKE_LOG"; fi
date +%s >> "$FAKE_LOG.times"
( flock "$FAKE_LOCK.want" sleep 2 ) > /dev/null 2>&1 3>&- 4>&- 5>&- 6>&- 7>&- 8>&- 9>&- &   # without the descriptors of the main lock, which flock leaves open in its command
sleep 0.2
mkdir -p "$(dirname "$2")"; echo proof > "$2"
FAKE2
  OSTIA_PROVER_LOCK="$FAKE_LOCK" "$PROVE" "$P/out" > /dev/null || fail "prove.sh failed with a live proof waiting between blocks"
  wait
  [ "$(wc -l < "$P/log")" = 3 ] || fail "prove.sh did not prove the three blocks with a live proof waiting: $(cat "$P/log")"
  t1=$(sed -n 1p "$P/log.times"); t2=$(sed -n 2p "$P/log.times")
  [ $((t2 - t1)) -ge 2 ] || fail "the second block started $((t2 - t1)) s after the first, while a live proof held the .want for 2 s"
  # packed inputs: the 100-block package shape (two classes of three here), checked before the first proof
  "$P/tests/frames/differential/pack-prove.sh" "$P/out" "$P/pack" load65 call14 > /dev/null || fail "pack-prove.sh failed"
  [ "$(wc -l < "$P/pack/prove/index.tsv")" = 2 ] || fail "pack-prove.sh kept the wrong blocks"
  [ -s "$P/pack/prove/inputs.sha256" ] || fail "pack-prove.sh wrote no hash index"
  [ -s "$P/pack/prove/inputs.sha256.sha256" ] || fail "pack-prove.sh wrote no hash of the index"
  rm -f "$P/log"
  OSTIA_PROVER_LOCK="$FAKE_LOCK" "$PROVE" "$P/pack" > /dev/null || fail "prove.sh failed on a packed folder"
  [ "$(wc -l < "$P/log")" = 2 ] || fail "prove.sh did not prove the two packed blocks"
  printf 'x' >> "$P/pack/prove/a.bin"
  rm -f "$P/log"
  if OSTIA_PROVER_LOCK="$FAKE_LOCK" "$PROVE" "$P/pack" > /dev/null 2>&1; then fail "prove.sh proved a packed input that differs from its hash"; fi
  [ ! -e "$P/log" ] || fail "prove.sh proved a block before the hash check passed"
  printf 'a.bin\t1\t0xaa\tload65\nb.bin\t2\t0xbb\tcall14\nz.bin\t9\t0xzz\tload87\n' > "$P/pack/prove/index.tsv"
  head -c -1 "$P/pack/prove/a.bin" > "$P/pack/prove/a.new" && mv "$P/pack/prove/a.new" "$P/pack/prove/a.bin"
  if OSTIA_PROVER_LOCK="$FAKE_LOCK" "$PROVE" "$P/pack" > /dev/null 2>&1; then fail "prove.sh took an index line that has no hash"; fi
  OSTIA_PROVER_LOCK_NONE=1 "$PROVE" "$P/out" > /dev/null || fail "prove.sh refused OSTIA_PROVER_LOCK_NONE=1 on an idle prover"
fi
echo "static: ok"
