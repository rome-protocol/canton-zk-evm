#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
#
# run.sh against stand-ins: a stage whose step fails must fail the run (and stop it for the early stages), not pass because a later command succeeded.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/fold/tests/m2b" "$T/fold/keys" "$T/prover" "$T/bin" "$T/w"
cp "$here/run.sh" "$T/fold/tests/m2b/"
printf 'NODE_VERSION=1\nNODE_SHA256=0\n' > "$T/PINS"
printf 'FOLD_ELF_SHA256=0\nFOLD_PROGRAM_VK=0\nFOLD_LEAF_ROOT_C=0\nFOLD_ROOT=0\n' > "$T/fold/PINS"
: > "$T/fold/keys/3e036233.PINS"
export HOME=$T/home
mkdir -p "$HOME"
export W=$T/w M2B_GPU=0 PATH=$T/bin:$PATH

# 1. fold-setup.sh fails (its two-run or pin check): the setup stage fails, and the run stops there.
printf '#!/bin/sh\necho "the two runs gave different files"\nexit 1\n' > "$T/prover/fold-setup.sh"
printf 'x' > "$W/zec-reth.elf"
rc=0
bash "$T/fold/tests/m2b/run.sh" setup > "$T/out1" 2>&1 || rc=$?
[ "$rc" = 1 ] || { cat "$T/out1"; echo "FAIL: a failed fold-setup.sh gave exit $rc"; exit 1; }
grep -q "stage setup FAILED" "$T/out1" || { cat "$T/out1"; echo "FAIL: no 'stage setup FAILED' line"; exit 1; }

# 2. `m2b leaves` fails and the cargo build after it succeeds: the leaves stage fails.
printf 'import sys\nsys.exit(3)\n' > "$T/fold/tests/m2b/m2b.py"
printf '#!/bin/sh\nexit 0\n' > "$T/bin/cargo"
chmod +x "$T/bin/cargo"
rc=0
M2B_READ_BASE=https://example.invalid M2B_NAMES=/dev/null bash "$T/fold/tests/m2b/run.sh" leaves swap > "$T/out2" 2>&1 || rc=$?
[ "$rc" = 1 ] || { cat "$T/out2"; echo "FAIL: a failed m2b leaves gave exit $rc"; exit 1; }
! grep -q "== swap" "$T/out2" || { cat "$T/out2"; echo "FAIL: the run went on after the leaves stage failed"; exit 1; }

# 3. A late stage that fails does not stop the others, and the exit code is 1.
rc=0
bash "$T/fold/tests/m2b/run.sh" bits pack > "$T/out3" 2>&1 || rc=$?
[ "$rc" = 1 ] || { cat "$T/out3"; echo "FAIL: a failed bits stage gave exit $rc"; exit 1; }
grep -q "== pack" "$T/out3" || { cat "$T/out3"; echo "FAIL: pack did not run after a failed bits stage"; exit 1; }
# 4. start: the worker registers but `remote setup --aggregation` fails: the stage fails and the run stops there (it is not carried by the later `return 0`).
mkdir -p "$W/setup/run-1/home" "$W/setup/run-1/programs"
printf '#!/bin/sh\nexec "$@"\n' > "$T/bin/setsid"
printf '#!/bin/sh\nexit 0\n' > "$T/bin/zisk-coordinator"
printf '#!/bin/sh\necho "Registration accepted"\n' > "$T/bin/zisk-worker"
printf '#!/bin/sh\nexit 1\n' > "$T/bin/cargo-zisk"
chmod +x "$T/bin/setsid" "$T/bin/zisk-coordinator" "$T/bin/zisk-worker" "$T/bin/cargo-zisk"
rc=0
bash "$T/fold/tests/m2b/run.sh" start leaves > "$T/out4" 2>&1 || rc=$?
[ "$rc" = 1 ] || { cat "$T/out4"; echo "FAIL: a failed remote setup gave exit $rc"; exit 1; }
grep -q "stage start FAILED" "$T/out4" || { cat "$T/out4"; echo "FAIL: no 'stage start FAILED' line"; exit 1; }
! grep -q "== leaves" "$T/out4" || { cat "$T/out4"; echo "FAIL: the run went on after the start stage failed"; exit 1; }
# 5. wasm: a build that fails fails the stage and shows its log; a build that leaves the module passes (and verify_of would find it where it looks).
mkdir -p "$T/explorer/verify" "$T/explorer/public/verify"
printf '#!/bin/sh\necho "linker not found"\nexit 1\n' > "$T/explorer/verify/build.sh"
# the stub rustup records the folder it runs in: it must be the checkout, which holds the toolchain file (the driver is called from another folder, as on the GPU machine)
printf '#!/bin/sh\npwd -P > "%s/rustup.pwd"\nexit 0\n' "$T" > "$T/bin/rustup"
chmod +x "$T/bin/rustup"
rc=0
( cd "$W" && bash "$T/fold/tests/m2b/run.sh" wasm > "$T/out5" 2>&1 ) || rc=$?
[ "$rc" = 1 ] || { cat "$T/out5"; echo "FAIL: a failed wasm build gave exit $rc"; exit 1; }
grep -q "stage wasm FAILED" "$T/out5" || { cat "$T/out5"; echo "FAIL: no 'stage wasm FAILED' line"; exit 1; }
[ "$(cat "$T/rustup.pwd" 2>/dev/null)" = "$(cd "$T" && pwd -P)" ] || { cat "$T/out5"; echo "FAIL: rustup target add did not run in the checkout (ran in: $(cat "$T/rustup.pwd" 2>/dev/null))"; exit 1; }
grep -q "linker not found" "$T/out5" || { cat "$T/out5"; echo "FAIL: the failed wasm build did not show its log"; exit 1; }
# shellcheck disable=SC2016
printf '#!/bin/sh\nprintf wasm > "$(dirname "$0")/../public/verify/zk_explorer_verify_stark.wasm"\n' > "$T/explorer/verify/build.sh"
bash "$T/fold/tests/m2b/run.sh" wasm > "$T/out6" 2>&1 || { cat "$T/out6"; echo "FAIL: a good wasm build failed"; exit 1; }
grep -q "wasm: 4 bytes" "$T/out6" || { cat "$T/out6"; echo "FAIL: the wasm stage did not report the module"; exit 1; }
echo "run_check: ok"
