#!/bin/sh
# The Snap's sandbox tests: build both bundles (npm and Flask), then run them in MetaMask's Snap sandbox against a fake node.
# POSIX sh: the pinned Node image of CI has no other shell.
set -eu
cd "$(dirname "$0")/.."
npx mm-snap build > /dev/null
node scripts/flask.mjs > /dev/null
npx vitest run --config vitest.sandbox.config.ts "$@"
