#!/usr/bin/env bash
# The bundler's tests, from the root of the repository: bundler/test/run.sh
#   1. the settings in bundler/config (static checks);
#   2. Rundler's tracer, from the pinned commit with the patch and without it, compiled and type-checked with the tracer's own yarn.lock
#      in the pinned Node image;
#   3. test/tracer.test.mjs against both compiled tracers;
#   4. test/drop-rule.test.mjs, the drop rule (drop/), with no network.
#   5. runner/test, the runner and its signer: the front door, the loop and the pool against stand-ins on the loopback; the signer against foundry's signed transactions.
#      The two libraries of the runner (runner/package-lock.json) are installed with npm ci.
# Needs git, docker and network. Light enough for CI.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
B=$(cd "$HERE/.." && pwd)
ROOT=$(cd "$B/.." && pwd)
fail() { echo "FAIL: $*" >&2; exit 1; }
cd "$ROOT"
# shellcheck source=/dev/null
. ./PINS   # CHAIN_ID, GAS_CAP, EXPLORER_NODE_IMAGE

echo "== settings"
spec=$B/config/ostia-chain.toml; env=$B/config/ostia.env
get() { sed -n "s/^$1 *= *//p" "$spec" | head -n 1 | tr -d '"'; }
[ "$(get id)" = "$CHAIN_ID" ] || fail "id in ostia-chain.toml is not CHAIN_ID ($CHAIN_ID)"
[ "$(get block_gas_limit)" = "$GAS_CAP" ] || fail "block_gas_limit in ostia-chain.toml is not GAS_CAP ($GAS_CAP)"
[[ $(get entry_point_address_v0_9) =~ ^0x[0-9a-fA-F]{40}$ ]] || fail "entry_point_address_v0_9 is not an address"
grep -qx 'ENABLED_ENTRY_POINTS=v0.9' "$env" || fail "ostia.env must serve EntryPoint v0.9 only"
grep -qx 'BUILDER_MAX_BUNDLE_SIZE=1' "$env" || fail "ostia.env must set one operation per bundle"
grep -qx 'NODE_HTTP=http://127.0.0.1:8545' "$env" || fail "ostia.env must name reth's local HTTP port"
grep -qx 'RPC_HOST=127.0.0.1' "$env" || fail "ostia.env must keep Rundler's RPC on the loopback (the runner is the front door)"
grep -qx 'RPC_PORT=3001' "$env" || fail "ostia.env must put Rundler's RPC on port 3001 (the runner takes 3000)"
grep -qx 'RPC_API=eth,rundler,debug' "$env" || fail "ostia.env must serve eth, rundler and debug (the runner's drop needs debug) on the loopback port"
n=$(sed -n 's/^NUM_BUILDERS_V0_9=//p' "$env"); [ "${n:-0}" -ge 2 ] 2> /dev/null || fail "ostia.env needs NUM_BUILDERS_V0_9 of at least 2 (several senders)"
! grep -Eq '^(UNSAFE|ENABLE_UNSAFE_FALLBACK|SIGNER_[A-Z_]*|CHAIN_BASE)=' "$env" || fail "ostia.env sets UNSAFE, ENABLE_UNSAFE_FALLBACK, a signer or a chain base"
! grep -Eqi '0x[0-9a-f]{64}' "$env" "$spec" || fail "a 32-byte hex value (a key?) is in the settings"
grep -q '^flashbots_enabled' "$spec" && fail "ostia-chain.toml must not turn on Flashbots"

W=$(mktemp -d)
trap 'rm -rf "$W"' EXIT
"$B/fetch.sh" "$W/patched" --tracer-only
"$B/fetch.sh" "$W/plain" --tracer-only --no-patch

echo "== chain spec keys exist in the pinned ChainSpec"
while read -r k; do
  grep -Eq "^[[:space:]]*pub $k:" "$W/patched/crates/types/src/chain.rs" || fail "ostia-chain.toml: $k is not a field of ChainSpec"
done < <(sed -n 's/^\([a-z0-9_]*\) *=.*/\1/p' "$spec")

echo "== patch: exactly one source file changes, and the tracer builds and type-checks"
[ "$(git -C "$W/patched" diff --name-only)" = "crates/sim/tracer/src/validationTracerV0_7.ts" ] || fail "the patch must change only validationTracerV0_7.ts"

# Yarn and Node come from the pinned image; the folder is mounted, and the container runs as the caller's user.
docker run --rm --user "$(id -u):$(id -g)" -e HOME=/tmp -v "$W:/w" -v "$HERE:/t:ro" -v "$B:/b:ro" "$EXPLORER_NODE_IMAGE" sh -ec '
  for d in patched plain; do
    cd /w/$d/crates/sim/tracer
    yarn install --frozen-lockfile --ignore-scripts --non-interactive
    yarn build
    yarn typecheck
  done
  echo "== tracer test"
  TRACER_JS=/w/patched/crates/sim/tracer/dist/validationTracerV0_7.js TRACER_JS_UNPATCHED=/w/plain/crates/sim/tracer/dist/validationTracerV0_7.js \
    node --test /t/tracer.test.mjs
  echo "== drop rule test"
  node --test /b/test/drop-rule.test.mjs
  echo "== runner and signer tests (the runner needs its two pinned libraries, from its package-lock.json)"
  mkdir /tmp/b && cp -r /b/drop /b/runner /tmp/b/ && rm -rf /tmp/b/runner/node_modules
  cd /tmp/b/runner
  npm ci --ignore-scripts --no-audit --no-fund
  node --test test/signer.test.mjs test/runner.test.mjs test/relay.test.mjs
'
echo "bundler tests: PASS"
