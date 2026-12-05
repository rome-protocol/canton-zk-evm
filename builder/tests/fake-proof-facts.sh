#!/usr/bin/env bash
# Stands in for `zk-sidecar proof-facts <file>` on the stand-in prover's proof.stark: "ok <programVK> <rootC> <blockHash>" or "no <reason>".
# FAKE_PROOF_FACTS=no answers "no the proof does not verify"; =broken exits 3 with no answer; =okbadexit gives the right `ok` answer and exits 4.
set -euo pipefail
[ $# -ge 1 ] || { echo "usage: $0 file" >&2; exit 2; }
echo "proof-facts $*" >> "${FAKE_LOG:?}"
case "${FAKE_PROOF_FACTS:-}" in
  no) echo "no the proof does not verify"; exit 1 ;;
  broken) echo "proof-facts crashed" >&2; exit 3 ;;
esac
file=${!#}
read -r tag block _ < "$file"
[ "$tag" = STARK ] || { echo "no the proof does not verify"; exit 1; }
echo "ok $(printf '11%.0s' $(seq 32)) $(printf '22%.0s' $(seq 32)) ${block#0x}"
[ "${FAKE_PROOF_FACTS:-}" != okbadexit ] || exit 4
