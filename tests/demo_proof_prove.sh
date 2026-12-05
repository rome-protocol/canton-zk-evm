#!/usr/bin/env bash
# The prover command of tests/demo_proof_switch.sh: <input.bin> <out-folder>, with CZE_PROOF_KIND plonk (the default) or stark in its environment.
# plonk: the stand-in PLONK proof of tests/demo_fake_prove.sh. stark: proof.stark holds a text line that tests/demo_proof_sidecar.py and
# tests/demo_proof_facts.sh read ("STANDIN-STARK <programVK> <rootC> <block hash> <nonce>": a different proof of the same block each time, as a real
# STARK is), and proof.sha256 its SHA-256. There is no real proof here. Each job is noted in $DEMO_PROVE_LOG as "<coordinator URL as a name> <kind>".
set -euo pipefail
[ $# -eq 2 ] || { echo "usage: $0 input out" >&2; exit 2; }
[ -s "$1" ] || { echo "missing $1" >&2; exit 1; }
echo "$(printf %s "${ZISK_COORDINATOR_URL:-none}" | tr -c 'a-z0-9\n' _) ${CZE_PROOF_KIND:-plonk}" >> "${DEMO_PROVE_LOG:?}"
if [ "${CZE_PROOF_KIND:-plonk}" != stark ]; then exec "$(dirname "$0")/demo_fake_prove.sh" "$@"; fi
mkdir -p "$2"
block=$(tr -d '\n' < "$1")
printf 'STANDIN-STARK %s %s %s %s\n' "${DEMO_STARK_VK:?}" "${DEMO_STARK_ROOT_C:?}" "${block#0x}" "$$-$RANDOM-$(date +%s%N)" > "$2/proof.stark"
python3 -c 'import hashlib,sys;print(hashlib.sha256(open(sys.argv[1],"rb").read()).hexdigest())' "$2/proof.stark" > "$2/proof.sha256"
echo "prove wall time: 0.01 s" | tee "$2/prove.log"
