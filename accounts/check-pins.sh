#!/usr/bin/env bash
# Checks the pins that deps.sh does not: the ERC-7739 text the validator follows, the vector file, and the generated known-answer file.
# The ERC is fetched at the pinned commit of ethereum/ERCs (an outside fetch, naming the project's contact) and must hash to the pinned SHA-256.
set -euo pipefail
cd "$(dirname "$0")"
get() { sed -n "s/^$1=//p" PINS; }
erc_commit=$(get ERC7739_COMMIT); erc_sha=$(get ERC7739_SHA256); vec_sha=$(get MLDSA_VECTORS_SHA256)
[[ $erc_commit =~ ^[0-9a-f]{40}$ ]] || { echo "FAIL: ERC7739_COMMIT is not a full commit" >&2; exit 1; }
sha256() { if command -v sha256sum > /dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }
[ "$(sha256 ../guest/mldsa/vectors/mldsa.json)" = "$vec_sha" ] || { echo "FAIL: guest/mldsa/vectors/mldsa.json is not the pinned file" >&2; exit 1; }
node gen-kat.mjs --check
tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT
curl -sSfL -A 'Rome Protocol rome@romeprotocol.com' -o "$tmp" "https://raw.githubusercontent.com/ethereum/ERCs/$erc_commit/ERCS/erc-7739.md"
[ "$(sha256 "$tmp")" = "$erc_sha" ] || { echo "FAIL: ERC-7739 at $erc_commit is not the pinned text" >&2; exit 1; }
echo "pins check: PASS"
