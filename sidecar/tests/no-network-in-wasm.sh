#!/usr/bin/env bash
# The browser module links the sidecar crate. The HTTPS client of the proof fetch is declared for
# non-wasm targets only, so a wasm32 build must not have it, or its TLS stack, in its dependency
# tree, and a host build must have it. Reads the lock files; builds nothing.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
manifest="$root/explorer/verify/Cargo.toml"
network='^(ureq|ureq-proto|rustls|rustls-webpki|webpki-roots|ring|httparse|http) '

tree() { cargo tree --locked --manifest-path "$manifest" --target "$1" --prefix none --edges normal | sort -u; }

wasm="$(tree wasm32-unknown-unknown | grep -E "$network" || true)"
if [ -n "$wasm" ]; then
  echo "The wasm32 dependency tree of the explorer module holds network code:" >&2
  echo "$wasm" >&2
  exit 1
fi
if ! tree x86_64-unknown-linux-gnu | grep -qE '^ureq '; then
  echo "A host build of the sidecar crate no longer has the HTTPS client: this check reads the wrong thing." >&2
  exit 1
fi
echo "The wasm32 build of the browser module has no HTTP client and no TLS; the host build has the HTTPS client."
