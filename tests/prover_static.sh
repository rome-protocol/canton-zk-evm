#!/usr/bin/env bash
# The prover scripts' flags and the files each proof kind leaves: prover/start.sh (CZE_PROVER_SNARK), prover/prove-one.sh (CZE_PROOF_KIND) and
# prover/install.sh (CZE_INSTALL_PLONK_KEY). ZisK and a GPU are not available here, so the real scripts run against stand-ins for the
# coordinator, the worker, cargo-zisk and cargo-zisk-dev that record what they are given and write the files a real run leaves. This shows what
# the scripts ask of ZisK and what they write; it does not show that a real ZisK accepts those commands (prover/README.md says what is checked on real ZisK).
# shellcheck disable=SC2016  # the patterns near the end are text of install.sh, with its own $
set -euo pipefail
HERE=$(cd "$(dirname "$0")/.." && pwd)
fail() { echo "FAIL: $*" >&2; exit 1; }
WORK=$(mktemp -d); trap 'rm -rf "$WORK"' EXIT

# A small copy of the repository with the prover scripts, and the stand-ins in the ZisK folder that common.sh puts first on PATH.
make_tree() {
  local d=$1 zisk=$1/zisk
  mkdir -p "$d/prover" "$zisk/bin" "$zisk/provingKeySnark/final" "$d/state/guest"
  cp "$HERE"/prover/*.sh "$d/prover/"; cp "$HERE/PINS" "$d/"
  echo "elf" > "$d/state/guest/zec-reth.elf"
  head -c 64 /dev/urandom | od -An -tx1 | tr -d ' \n' > "$d/input.bin"
  # A PLONK verification key of our own, and a PINS line that names it, so that the PLONK path can run to its end.
  echo '{"stand-in":"verkey"}' > "$zisk/provingKeySnark/final/final.verkey.json"
  local vk; vk=$(sha256sum "$zisk/provingKeySnark/final/final.verkey.json" | cut -d' ' -f1)
  sed -i.bak "s/^ZISK_PLONK_FINAL_VK_SHA256=.*/ZISK_PLONK_FINAL_VK_SHA256=$vk/" "$d/PINS" && rm "$d/PINS.bak"
  grep -q "^ZISK_PLONK_FINAL_VK_SHA256=$vk\$" "$d/PINS" || fail "the stand-in PINS was not made"

  cat > "$zisk/bin/zisk-coordinator" <<'STUB'
#!/usr/bin/env bash
echo "coordinator $*" >> "$STUB_LOG"
STUB
  cat > "$zisk/bin/zisk-worker" <<'STUB'
#!/usr/bin/env bash
echo "worker $*" >> "$STUB_LOG"
echo "Registration accepted"
STUB
  cat > "$zisk/bin/cargo-zisk" <<'STUB'
#!/usr/bin/env bash
# Records every call. remote prove writes the proof file named by -o: a STARK-sized stand-in with no --plonk, a PLONK stand-in with it.
set -euo pipefail
echo "cargo-zisk $*" >> "$STUB_LOG"
if [ "${1:-}" = remote ] && [ "${2:-}" = prove ]; then
  out=; plonk=0
  while [ $# -gt 0 ]; do case "$1" in -o) out=$2; shift ;; --plonk) plonk=1 ;; esac; shift; done
  if [ "$plonk" = 1 ]; then printf 'plonk proof bytes' > "$out"; else head -c 4096 /dev/zero | tr '\0' 'S' > "$out"; fi
  [ -z "${STUB_FAIL_PROVE-}" ] || { rm -f "$out"; exit 1; }
fi
if [ "${1:-}" = verify ] && [ -n "${STUB_FAIL_VERIFY-}" ]; then exit 1; fi
exit 0
STUB
  cat > "$zisk/bin/cargo-zisk-dev" <<'STUB'
#!/usr/bin/env bash
# export-solidity-calldata -p <proof> -o <json>: the four fields, 768 + 32 + 32 + 512 bytes.
set -euo pipefail
echo "cargo-zisk-dev $*" >> "$STUB_LOG"
out=; while [ $# -gt 0 ]; do case "$1" in -o) out=$2; shift ;; esac; shift; done
z() { printf '0x%0*d' "$(( $1 * 2 ))" 0; }
printf '{"proofBytes":"%s","programVK":"%s","rootCVadcopFinal":"%s","publicValues":"%s"}\n' "$(z 768)" "$(z 32)" "$(z 32)" "$(z 512)" > "$out"
STUB
  chmod +x "$zisk"/bin/*
}

run_start() { # run_start TREE [ENV=VALUE...]: runs the tree's start.sh, prints nothing, leaves the stand-ins' log in TREE/log
  local d=$1; shift
  : > "$d/log"
  env STUB_LOG="$d/log" ZISK_DIR="$d/zisk" CZE_PROVER_STATE="$d/state" "$@" "$d/prover/start.sh" > "$d/start.out" 2>&1
}
run_prove() { # run_prove TREE OUT [ENV=VALUE...]
  local d=$1 out=$2; shift 2
  : > "$d/log"
  env STUB_LOG="$d/log" ZISK_DIR="$d/zisk" CZE_PROVER_STATE="$d/state" "$@" "$d/prover/prove-one.sh" "$d/input.bin" "$out" > "$d/prove.out" 2>&1
}
worker_line() { grep '^worker ' "$1/log" || true; }

# ---- start.sh -------------------------------------------------------------------------------------------------------------------------
if pgrep -f '^zisk-(coordinator|worker)' >/dev/null 2>&1; then
  echo "SKIP start.sh runs: a ZisK coordinator or worker is running on this machine"
else
  T=$WORK/start; make_tree "$T"
  run_start "$T" || { cat "$T/start.out" >&2; fail "start.sh failed with no setting"; }
  w=$(worker_line "$T")
  [[ $w == *"--snark --preload-snark"* ]] || fail "the default start has no --snark --preload-snark (today's behaviour changed): $w"
  [[ $w == *"--gpu"* && $w == *"--coordinator-url http://127.0.0.1:50051"* ]] || fail "the default start lost a flag it had: $w"

  run_start "$T" CZE_PROVER_SNARK=1 || fail "start.sh failed with CZE_PROVER_SNARK=1"
  w=$(worker_line "$T")
  [[ $w == *"--snark --preload-snark"* ]] || fail "CZE_PROVER_SNARK=1 does not start the worker with --snark --preload-snark: $w"

  run_start "$T" CZE_PROVER_SNARK=0 || { cat "$T/start.out" >&2; fail "start.sh failed with CZE_PROVER_SNARK=0"; }
  w=$(worker_line "$T")
  [[ $w == *"--gpu"* && $w == *"--coordinator-url http://127.0.0.1:50051"* ]] || fail "CZE_PROVER_SNARK=0 lost a flag it should keep: $w"
  case "$w" in *snark* | *plonk*) fail "CZE_PROVER_SNARK=0 still starts the worker with a SNARK flag: $w" ;; esac

  # An empty value is the default, as in every other script of the repository.
  run_start "$T" CZE_PROVER_SNARK= || fail "start.sh failed with an empty CZE_PROVER_SNARK"
  [[ $(worker_line "$T") == *"--snark --preload-snark"* ]] || fail "an empty CZE_PROVER_SNARK is not the default"

  for bad in 2 yes true -1 "0 "; do
    if run_start "$T" "CZE_PROVER_SNARK=$bad"; then fail "CZE_PROVER_SNARK='$bad' was accepted"; fi
    [ -z "$(worker_line "$T")" ] || fail "CZE_PROVER_SNARK='$bad' started a worker"
    grep -q 'CZE_PROVER_SNARK must be 0 or 1' "$T/start.out" || fail "the refusal of '$bad' does not say what is allowed: $(cat "$T/start.out")"
  done
fi

# ---- prove-one.sh: the plonk kind, which is the default --------------------------------------------------------------------------------
T=$WORK/prove; make_tree "$T"
for setting in "" CZE_PROOF_KIND=plonk; do
  out=$T/out-plonk; rm -rf "$out"
  run_prove "$T" "$out" ${setting:+"$setting"} || { cat "$T/prove.out" >&2; fail "prove-one.sh failed for the plonk kind ($setting)"; }
  for f in proof.bin calldata.json wrapped-proof.hex; do [ -s "$out/$f" ] || fail "the plonk kind left no $f ($setting)"; done
  [ ! -e "$out/proof.stark" ] && [ ! -e "$out/proof.sha256" ] || fail "the plonk kind left a stark file ($setting)"
  [ "$(wc -c < "$out/wrapped-proof.hex" | tr -d ' ')" = 2688 ] || fail "wrapped-proof.hex is not 1,344 bytes of hex ($setting)"
  prove=$(grep '^cargo-zisk remote prove' "$T/log")
  [[ $prove == *" --plonk "* ]] || fail "the plonk kind does not ask for the PLONK wrap: $prove"
  [[ $prove == *"-o $out/proof.bin"* ]] || fail "the plonk kind does not save to proof.bin: $prove"
  grep -q "^cargo-zisk verify -p $out/proof.bin -k $T/zisk/provingKeySnark/final/final.verkey.json\$" "$T/log" || fail "the plonk kind does not verify under the PLONK key: $(grep verify "$T/log")"
done

# The plonk kind still checks the PLONK key against PINS.
echo '{"another":"key"}' > "$T/other.verkey.json"
if run_prove "$T" "$T/out-bad" CZE_PLONK_VKEY="$T/other.verkey.json"; then fail "the plonk kind accepted a key that is not the pinned one"; fi
grep -q 'not the pinned PLONK verification key' "$T/prove.out" || fail "the refusal of a key that is not pinned is unclear: $(cat "$T/prove.out")"
rm -f "$T/zisk/provingKeySnark/final/final.verkey.json"
if run_prove "$T" "$T/out-nokey"; then fail "the plonk kind ran with no PLONK key"; fi

# ---- prove-one.sh: the stark kind ---------------------------------------------------------------------------------------------------------
echo '{"stand-in":"verkey"}' > "$T/zisk/provingKeySnark/final/final.verkey.json"
out=$T/out-stark; rm -rf "$out"
run_prove "$T" "$out" CZE_PROOF_KIND=stark || { cat "$T/prove.out" >&2; fail "prove-one.sh failed for the stark kind"; }
[ -s "$out/proof.stark" ] || fail "the stark kind left no proof.stark"
[ ! -e "$out/wrapped-proof.hex" ] && [ ! -e "$out/proof.bin" ] && [ ! -e "$out/calldata.json" ] || fail "the stark kind left a plonk file"
prove=$(grep '^cargo-zisk remote prove' "$T/log")
case "$prove" in *--plonk* | *--snark* | *--pilfflonk* | *--minimal*) fail "the stark kind asks for a wrap: $prove" ;; esac
[[ $prove == *"-o $out/proof.stark"* ]] || fail "the stark kind does not save to proof.stark: $prove"
grep -q "^cargo-zisk verify -p $out/proof.stark\$" "$T/log" || fail "the stark kind does not verify the file with no key: $(grep verify "$T/log")"
sha=$(cat "$out/proof.sha256")
[[ $sha =~ ^[0-9a-f]{64}$ ]] || fail "proof.sha256 is not 64 lowercase hex characters: $sha"
[ "$(wc -l < "$out/proof.sha256" | tr -d ' ')" = 1 ] && [ "$(wc -c < "$out/proof.sha256" | tr -d ' ')" = 65 ] || fail "proof.sha256 is not one line of the hash and a newline"
[ "$sha" = "$(sha256sum "$out/proof.stark" | cut -d' ' -f1)" ] || fail "proof.sha256 is not the SHA-256 of the bytes of proof.stark"

# The stark kind needs no PLONK key: with none installed it still runs, and with a worker that has none.
rm -f "$T/zisk/provingKeySnark/final/final.verkey.json"; rmdir "$T/zisk/provingKeySnark/final" "$T/zisk/provingKeySnark"
out=$T/out-stark-nokey; rm -rf "$out"
run_prove "$T" "$out" CZE_PROOF_KIND=stark || { cat "$T/prove.out" >&2; fail "the stark kind needs the PLONK key"; }
[ -s "$out/proof.stark" ] || fail "the stark kind with no PLONK key left no proof"

# A failed run leaves no proof, and a folder that holds an earlier block's proof does not keep it.
printf 'an earlier block\n' > "$out/proof.stark"; printf 'a%.0s' $(seq 64) > "$out/proof.sha256"
if run_prove "$T" "$out" CZE_PROOF_KIND=stark STUB_FAIL_PROVE=1; then fail "a failed prove was not reported"; fi
{ [ ! -e "$out/proof.stark" ] && [ ! -e "$out/proof.sha256" ]; } || fail "a failed run left a proof of an earlier run"
printf 'an earlier block\n' > "$out/proof.stark"; printf 'a%.0s' $(seq 64) > "$out/proof.sha256"
if run_prove "$T" "$out" CZE_PROOF_KIND=stark STUB_FAIL_VERIFY=1; then fail "a proof that does not verify was accepted"; fi
[ ! -e "$out/proof.sha256" ] || fail "a proof that does not verify got a hash"

# Any other kind is refused before anything runs.
for bad in snark STARK PLONK minimal " "; do
  if run_prove "$T" "$T/out-kind" "CZE_PROOF_KIND=$bad"; then fail "CZE_PROOF_KIND='$bad' was accepted"; fi
  grep -q 'CZE_PROOF_KIND must be plonk or stark' "$T/prove.out" || fail "the refusal of kind '$bad' is unclear: $(cat "$T/prove.out")"
  [ ! -s "$T/log" ] || fail "kind '$bad' reached cargo-zisk"
done

# ---- install.sh -------------------------------------------------------------------------------------------------------------------------
# It needs sudo, apt and a GPU, so it is not run; the setting is read and its refusal and its place in the script are checked.
I=$HERE/prover/install.sh
grep -q 'INSTALL_PLONK_KEY=${CZE_INSTALL_PLONK_KEY:-1}' "$I" || fail "install.sh does not read CZE_INSTALL_PLONK_KEY with the default 1"
grep -q 'CZE_INSTALL_PLONK_KEY must be 0 or 1' "$I" || fail "install.sh does not refuse another value"
grep -q 'if \[ "\$INSTALL_PLONK_KEY" = 0 \]; then' "$I" || fail "install.sh does not skip the PLONK key on 0"
# Everything that fetches, copies or builds the PLONK key sits after that test, in its else branch.
skip=$(grep -n 'if \[ "\$INSTALL_PLONK_KEY" = 0 \]; then' "$I" | cut -d: -f1)
for pat in 'ZISK_PLONK_KEY_URL' 'build-plonk-key.sh' 'cp -a "\$KEPT"'; do
  first=$(grep -n "$pat" "$I" | grep -v '^[0-9]*:#' | head -1 | cut -d: -f1)
  [ -z "$first" ] || [ "$first" -gt "$skip" ] || fail "install.sh touches the PLONK key ($pat, line $first) before the skip at line $skip"
done
refusal=$(CZE_INSTALL_PLONK_KEY=2 ZISK_DIR="$WORK/none" "$I" 2>&1) && fail "install.sh accepted CZE_INSTALL_PLONK_KEY=2"
grep -q 'CZE_INSTALL_PLONK_KEY must be 0 or 1' <<<"$refusal" || fail "install.sh's refusal is unclear: $refusal"

echo "prover static checks passed"
