#!/bin/sh
# The Snap's sandbox tests: build the bundle with the address of the fake node in it, run the sandbox tests, then build the normal bundle again (the manifest's shasum is the normal one).
# POSIX sh: the pinned Node image of CI has no other shell.
set -eu
cd "$(dirname "$0")/.."
PORT=${FAKE_NODE_PORT:-18545}
restore() { env -u OSTIA_RPC_URL -u OSTIA_BUNDLER_URL npx mm-snap build > /dev/null; }
trap restore EXIT
OSTIA_RPC_URL="http://127.0.0.1:$PORT" OSTIA_BUNDLER_URL="http://127.0.0.1:$PORT/bundler" npx mm-snap build
FAKE_NODE_PORT=$PORT npx vitest run --config vitest.sandbox.config.ts "$@"
