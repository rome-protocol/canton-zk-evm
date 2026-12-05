#!/usr/bin/env bash
# Stands in for `zk-sidecar proof-facts <file>` on the stand-in STARK of tests/demo_proof_prove.sh: "ok <programVK> <rootC> <blockHash>" or "no <reason>".
set -euo pipefail
[ $# -eq 1 ] || { echo "usage: $0 file" >&2; exit 2; }
read -r tag vk rc block _ < "$1" || true
if [ "${tag:-}" = STANDIN-STARK ] && [ -n "${block:-}" ]; then echo "ok $vk $rc $block"; else echo "no the proof does not verify"; exit 1; fi
