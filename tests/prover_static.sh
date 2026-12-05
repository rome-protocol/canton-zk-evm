#!/usr/bin/env bash
# The prover scripts' flags and the files each proof kind leaves: prover/start.sh (CZE_PROVER_SNARK), prover/prove-one.sh (CZE_PROOF_KIND) and
# prover/install.sh (CZE_INSTALL_PLONK_KEY, ZISK_KEY_FAMILY). ZisK and a GPU are not available here, so the real scripts run against stand-ins for the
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
  if [ "$plonk" = 1 ]; then printf 'plonk proof bytes' > "$out"
  elif [ -n "${STUB_WRAP_STARK-}" ]; then { printf 'ZISKPLNK'; head -c 4096 /dev/zero | tr '\0' 'W'; } > "$out"   # a worker that wraps although it was asked for no wrap
  else head -c 4096 /dev/zero | tr '\0' 'S' > "$out"; fi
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

# No wrap on the STARK path: a worker that returns a SNARK (the file starts with ZISKPLNK) although it was asked for none has its proof removed and refused,
# with no hash written; a plain proof, whose bytes never start so, is kept. The plonk kind is not affected.
out=$T/out-wrapped; rm -rf "$out"
if run_prove "$T" "$out" CZE_PROOF_KIND=stark STUB_WRAP_STARK=1; then fail "a SNARK-wrapped proof was accepted on the stark path"; fi
grep -q 'SNARK-wrapped proof for CZE_PROOF_KIND=stark' "$T/prove.out" || fail "the refusal of a wrapped proof is unclear: $(cat "$T/prove.out")"
{ [ ! -e "$out/proof.stark" ] && [ ! -e "$out/proof.sha256" ]; } || fail "a wrapped proof was left in the folder or got a hash"
grep -q '^cargo-zisk verify' "$T/log" && fail "a wrapped proof reached cargo-zisk verify"
# A proof file whose first word is 0 (NUL bytes, as a flat STARK's starts) is not taken for a wrap, and the check prints no shell warning.
out=$T/out-flat; rm -rf "$out"
run_prove "$T" "$out" CZE_PROOF_KIND=stark || { cat "$T/prove.out" >&2; fail "the stark kind failed on a proof that is not wrapped"; }
grep -qi 'ignored null byte' "$T/prove.out" && fail "the wrap check prints a shell warning on a flat proof"
# Nothing the stark kind passes on or reads can switch the wrap on: no flag of the prove command comes from the environment.
grep -nE 'WRAP=\(' "$HERE/prover/prove-one.sh" | grep -v 'WRAP=()' | grep -vq -- '--plonk' && fail "prove-one.sh gives the stark kind a wrap flag"
grep -q 'WRAP=()' "$HERE/prover/prove-one.sh" || fail "prove-one.sh does not set an empty wrap for the stark kind"

# ---- install.sh -------------------------------------------------------------------------------------------------------------------------
# It needs sudo, apt and a GPU, so it is not run; the setting is read and its refusal and its place in the script are checked.
I=$HERE/prover/install.sh
grep -q 'INSTALL_PLONK_KEY=${CZE_INSTALL_PLONK_KEY:-1}' "$I" || fail "install.sh does not read CZE_INSTALL_PLONK_KEY with the default 1"
grep -q 'CZE_INSTALL_PLONK_KEY must be 0 or 1' "$I" || fail "install.sh does not refuse another value"
grep -q 'if \[ "\$INSTALL_PLONK_KEY" = 0 \]; then' "$I" || fail "install.sh does not skip the PLONK key on 0"
# Everything that fetches, copies or builds the PLONK key sits after that test, in its else branch.
skip=$(grep -n 'if \[ "\$INSTALL_PLONK_KEY" = 0 \]; then' "$I" | cut -d: -f1)
for pat in 'ZISK_PLONK_KEY_URL' 'build-plonk-key.sh' 'cp -a "\$KEPT"'; do
  first=$(grep -n "$pat" "$I" | grep -v '^[0-9]*: *#' | head -1 | cut -d: -f1)
  [ -z "$first" ] || [ "$first" -gt "$skip" ] || fail "install.sh touches the PLONK key ($pat, line $first) before the skip at line $skip"
done
refusal=$(CZE_INSTALL_PLONK_KEY=2 ZISK_DIR="$WORK/none" "$I" 2>&1) && fail "install.sh accepted CZE_INSTALL_PLONK_KEY=2"
grep -q 'CZE_INSTALL_PLONK_KEY must be 0 or 1' <<<"$refusal" || fail "install.sh's refusal is unclear: $refusal"

# ZISK_KEY_FAMILY: poseidon1 (the default) or blake3; another value is refused before anything is installed, and so is a Blake3 install that asks for the PLONK key.
grep -q 'KEY_FAMILY=${ZISK_KEY_FAMILY:-poseidon1}' "$I" || fail "install.sh does not read ZISK_KEY_FAMILY with the default poseidon1"
for bad in sha3 Blake3 BLAKE3 poseidon2 "blake3 "; do
  refusal=$(ZISK_KEY_FAMILY="$bad" ZISK_DIR="$WORK/none" "$I" 2>&1) && fail "install.sh accepted ZISK_KEY_FAMILY='$bad'"
  grep -q 'ZISK_KEY_FAMILY must be poseidon1 or blake3' <<<"$refusal" || fail "install.sh's refusal of family '$bad' is unclear: $refusal"
done
refusal=$(ZISK_KEY_FAMILY=blake3 CZE_INSTALL_PLONK_KEY=1 ZISK_DIR="$WORK/none" "$I" 2>&1) && fail "install.sh installed our PLONK key beside a Blake3 key"
grep -q 'a Blake3 key is not wrapped in PLONK' <<<"$refusal" || fail "install.sh's refusal of the PLONK key on a Blake3 install is unclear: $refusal"

# install.sh run for real, against stand-ins: sudo and apt change nothing, ziskup is a script that unpacks the key archive it is pointed at, and the files it
# fetches are in ZISK_ARTIFACTS_DIR with the SHA-256 that a stand-in PINS names (a file there with its pinned checksum is used as it is). What is shown: the archive and
# the ziskup flag each family picks, the list each family is checked against (a changed byte fails it), the Blake3 install leaving out the PLONK key, Node and
# snarkjs, and the Poseidon1 install unchanged up to its Node step. That a real ziskup and a real key behave so is shown by the install on a real machine.
make_install_tree() { # make_install_tree DIR: a stand-in repository copy, stand-in tools, and the stand-in files in DIR/art
  local d=$1 a=$1/art z=$1/zisk
  mkdir -p "$d/prover" "$d/bin" "$z/bin" "$a" "$d/state"
  cp "$HERE"/prover/*.sh "$d/"/prover/; cp "$HERE/PINS" "$d/"
  cat > "$d/bin/sudo" <<'STUB'
#!/usr/bin/env bash
# Records the call and does nothing, except that tee reads and drops its input.
echo "sudo $*" >> "$STUB_LOG"
if [ "${1:-}" = tee ]; then cat > /dev/null; fi
exit 0
STUB
  cat > "$d/bin/curl" <<'STUB'
#!/usr/bin/env bash
# A download: records the call and writes bytes that no pinned checksum matches.
echo "curl $*" >> "$STUB_LOG"
out=; while [ $# -gt 0 ]; do case "$1" in -o) out=$2; shift ;; esac; shift; done
[ -z "$out" ] || printf 'not the file that was pinned' > "$out"
exit 0
STUB
  if ! command -v md5sum > /dev/null; then # zisk-artifacts.sh writes the md5 file ziskup reads; macOS has md5 only
    printf '#!/usr/bin/env bash\nfor f; do printf "%%s  %%s\\n" "$(md5 -q "$f")" "$f"; done\n' > "$d/bin/md5sum"
  fi
  printf '#!/usr/bin/env bash\necho v0.0.0\n' > "$d/bin/node"   # never the pinned Node, so that a Poseidon1 install goes to its Node download, which the curl stand-in answers
  printf '#!/usr/bin/env bash\necho "rustup $*" >> "$STUB_LOG"; echo zisk\n' > "$z/bin/rustup"
  printf '#!/usr/bin/env bash\necho "cargo-zisk 1.4.0-alpha [cpu] (64a1f16 2026-10-29T14:22:24Z)"\n' > "$z/bin/cargo-zisk"
  cat > "$a/ziskup" <<'STUB'
#!/usr/bin/env bash
# The two lines install.sh points at the artifacts folder, then: record the flags, unpack the key archive that BUCKET_URL names.
BUCKET_URL="https://storage.googleapis.com/zisk-setup"
if true; then
  RELEASE_URL="https://github.com/${ZISKUP_REPO}/releases/download/${ZISK_VERSION}/"
fi
echo "ziskup $*" >> "$STUB_LOG"
suffix=; for a in "$@"; do [ "$a" != --poseidon1 ] || suffix=-poseidon1; done
tar -xzf "${BUCKET_URL#file://}/zisk-provingkey-${ZISK_VERSION}${suffix}.tar.gz" -C "$ZISK_DIR"
STUB
  chmod +x "$d/bin"/* "$z/bin"/* "$a/ziskup"
  printf 'toolchain' > "$a/rust-toolchain-x86_64-unknown-linux-gnu.tar.gz"; printf 'release' > "$a/cargo_zisk_linux_amd64.tar.gz"
}
make_key_archive() { # make_key_archive DIR NAME HASH [CHANGED]: a key archive in DIR/art and its list of files in DIR/lists/NAME.list, taken before CHANGED alters one file
  local d=$1 name=$2 hash=$3 changed=${4:-} k=$1/key-src
  rm -rf "$k"; mkdir -p "$k/provingKey/zisk" "$d/lists"
  printf '{"name":"zisk","hash":"%s"}\n' "$hash" > "$k/provingKey/pilout.globalInfo.json"
  head -c 300 /dev/urandom > "$k/provingKey/zisk/a.bin"; head -c 300 /dev/urandom > "$k/provingKey/zisk/b.bin"
  ( cd "$k" && sha256sum provingKey/pilout.globalInfo.json provingKey/zisk/a.bin provingKey/zisk/b.bin ) > "$d/lists/$name.list"
  if [ -n "$changed" ]; then printf 'X' | dd of="$k/provingKey/zisk/b.bin" bs=1 seek=100 conv=notrunc 2>/dev/null; fi
  tar -czf "$d/art/$name.tar.gz" -C "$k" provingKey
}
pin_install_files() { # pin_install_files DIR: the stand-in PINS names the SHA-256 of the files in DIR/art
  local d=$1 a=$1/art
  for pair in ZISKUP_SHA256:ziskup ZISK_TOOLCHAIN_SHA256:rust-toolchain-x86_64-unknown-linux-gnu.tar.gz ZISK_RELEASE_SHA256:cargo_zisk_linux_amd64.tar.gz \
              ZISK_STARK_SETUP_SHA256:zisk-provingkey-1.4.0-alpha-poseidon1.tar.gz ZISK_BLAKE3_SETUP_SHA256:zisk-provingkey-1.4.0-alpha.tar.gz; do
    local var=${pair%%:*} file=${pair#*:} sum
    sum=$(sha256sum "$a/$file" | cut -d' ' -f1)
    sed -i.bak "s/^$var=.*/$var=$sum/" "$d/PINS" && rm "$d/PINS.bak"
    grep -q "^$var=$sum\$" "$d/PINS" || fail "the stand-in PINS has no $var"
  done
}
run_install() { # run_install DIR [ENV=VALUE...]: runs the tree's install.sh as the CPU build, output in DIR/install.out, the stand-ins' log in DIR/log
  local d=$1; shift
  : > "$d/log"
  env STUB_LOG="$d/log" PATH="$d/bin:$PATH" ZISK_DIR="$d/zisk" CZE_PROVER_STATE="$d/state" ZISK_ARTIFACTS_DIR="$d/art" ZISK_CPU_ONLY=1 "$@" "$d/prover/install.sh" > "$d/install.out" 2>&1
}
install_tree() { # install_tree DIR FAMILY HASH [CHANGED]: a tree whose key archive of FAMILY holds a key whose hash is HASH
  local d=$1 family=$2 hash=$3 changed=${4:-} name list
  make_install_tree "$d"
  case "$family" in
    blake3) name='zisk-provingkey-1.4.0-alpha'; list='zisk-1.4.0-alpha-keys-blake3.sha256' ;;
    poseidon1) name='zisk-provingkey-1.4.0-alpha-poseidon1'; list='zisk-1.4.0-alpha-keys.sha256' ;;
  esac
  make_key_archive "$d" "$name" "$hash" "$changed"
  cp "$d/lists/$name.list" "$d/prover/$list"
  # the other family's archive is not needed here; PINS still names it, so give it some bytes with the checksum it is given
  [ -e "$d/art/zisk-provingkey-1.4.0-alpha.tar.gz" ] || printf 'other family' > "$d/art/zisk-provingkey-1.4.0-alpha.tar.gz"
  [ -e "$d/art/zisk-provingkey-1.4.0-alpha-poseidon1.tar.gz" ] || printf 'other family' > "$d/art/zisk-provingkey-1.4.0-alpha-poseidon1.tar.gz"
  pin_install_files "$d"
}

# Blake3: the Blake3 archive (no -poseidon1 in its name) and ziskup --blake3, the Blake3 list, no PLONK key, no Node, no snarkjs, no build of the PLONK key.
B=$WORK/install-blake3; install_tree "$B" blake3 blake3
run_install "$B" ZISK_KEY_FAMILY=blake3 || { cat "$B/install.out" >&2; fail "install.sh failed for the Blake3 family against its stand-in files"; }
grep -q '^ziskup .*--provingkey --blake3 --cpu -y$' "$B/log" || fail "the Blake3 install does not call ziskup --provingkey --blake3: $(grep ziskup "$B/log")"
case "$(grep '^ziskup ' "$B/log")" in *--poseidon1*) fail "the Blake3 install asks for the Poseidon1 key" ;; esac
grep -q 'installed keys match zisk-1.4.0-alpha-keys-blake3.sha256' "$B/install.out" || fail "the Blake3 install did not check its own list: $(cat "$B/install.out")"
grep -q 'zisk-provingkey-1.4.0-alpha.tar.gz: present, SHA-256 matches PINS' "$B/install.out" || fail "the Blake3 install did not check the Blake3 archive against PINS"
grep -q 'poseidon1.tar.gz' "$B/install.out" && fail "the Blake3 install touched the Poseidon1 archive"
grep -q 'Node and snarkjs: not installed' "$B/install.out" || fail "the Blake3 install did not skip Node and snarkjs"
grep -q 'PLONK key: not installed' "$B/install.out" || fail "the Blake3 install did not leave out the PLONK key"
{ [ ! -e "$B/zisk/provingKeySnark" ] && [ ! -e "$B/zisk/node-deps" ]; } || fail "the Blake3 install left a PLONK key or Node packages"
grep -qE '^sudo (tar|ln|mkdir -p /usr)' "$B/log" && fail "the Blake3 install installed Node or linked snarkjs: $(grep '^sudo' "$B/log")"
grep -q '^curl ' "$B/log" && fail "the Blake3 install downloaded something it already held with its pinned checksum"
# the same install again with the same files is the same (a second run finds the files and passes)
run_install "$B" ZISK_KEY_FAMILY=blake3 || fail "a second Blake3 install failed"

# A changed byte in the unpacked key fails the list (the archive's checksum in PINS is the changed archive's, so only the file list can tell).
C=$WORK/install-blake3-changed; install_tree "$C" blake3 blake3 changed
if run_install "$C" ZISK_KEY_FAMILY=blake3; then fail "a Blake3 key with a changed byte was installed"; fi
grep -q 'an installed key file differs from .*zisk-1.4.0-alpha-keys-blake3.sha256' "$C/install.out" || fail "the failure for a changed byte is unclear: $(tail -3 "$C/install.out")"
# A changed archive fails the checksum in PINS: it is downloaded again (the stand-in's bytes are not the pinned ones) and refused before ziskup runs.
D=$WORK/install-blake3-archive; install_tree "$D" blake3 blake3
printf 'one byte changed' >> "$D/art/zisk-provingkey-1.4.0-alpha.tar.gz"
if run_install "$D" ZISK_KEY_FAMILY=blake3; then fail "a Blake3 archive that is not the pinned one was installed"; fi
grep -q 'zisk-provingkey-1.4.0-alpha.tar.gz does not match its SHA-256 in PINS' "$D/install.out" || fail "the failure for a changed archive is unclear: $(tail -3 "$D/install.out")"
grep -q '^ziskup ' "$D/log" && fail "ziskup ran with an archive that is not the pinned one"
# A key of the other family cannot stand in: its hash field says so.
E=$WORK/install-blake3-wrongkey; install_tree "$E" blake3 Poseidon1
if run_install "$E" ZISK_KEY_FAMILY=blake3; then fail "a Poseidon1 key was accepted as the Blake3 install"; fi
grep -q 'the installed proving key is not a blake3 key' "$E/install.out" || fail "the failure for a key of another family is unclear: $(tail -3 "$E/install.out")"

# Poseidon1, the default (unset and empty): the Poseidon1 archive, ziskup --poseidon1 and its own list, as before. The stand-in stops it at the Node download (no Node 20 here),
# after the key and its list: that is as far as it is run.
for fam in unset empty named; do
  P=$WORK/install-poseidon1; rm -rf "$P"; install_tree "$P" poseidon1 Poseidon1
  name=ZISK_KEY_FAMILY
  case $fam in unset) setting=() ;; empty) setting=("$name=") ;; named) setting=("$name=poseidon1") ;; esac
  if run_install "$P" ${setting[@]+"${setting[@]}"}; then fail "the Poseidon1 install ran past the stand-in Node download"; fi
  grep -q '^ziskup .*--provingkey --poseidon1 --cpu -y$' "$P/log" || fail "the Poseidon1 install does not call ziskup --provingkey --poseidon1 ($fam): $(grep ziskup "$P/log")"
  grep -q 'zisk-provingkey-1.4.0-alpha-poseidon1.tar.gz: present, SHA-256 matches PINS' "$P/install.out" || fail "the Poseidon1 install did not check the Poseidon1 archive ($fam)"
  grep -q 'installed keys match zisk-1.4.0-alpha-keys.sha256' "$P/install.out" || fail "the Poseidon1 install did not check its list ($fam)"
  grep -q 'Node does not match NODE_SHA256' "$P/install.out" || fail "the Poseidon1 install did not go on to Node ($fam): $(tail -3 "$P/install.out")"
done

# The pins of the Blake3 key: a SHA-256 for the archive, a list of 1,012 files under provingKey/ with no path that leaves it, and the Blake3 root of the final circuit.
# shellcheck disable=SC1091
. "$HERE/PINS"
[[ ${ZISK_BLAKE3_SETUP_SHA256:-} =~ ^[0-9a-f]{64}$ ]] || fail "ZISK_BLAKE3_SETUP_SHA256 is missing from PINS or is not a SHA-256"
[[ ${BLAKE3_ROOT_C:-} =~ ^0x[0-9a-f]{64}$ ]] || fail "BLAKE3_ROOT_C is missing from PINS or is not 0x and 64 hex digits"
[ "$ZISK_BLAKE3_SETUP_SHA256" != "$ZISK_STARK_SETUP_SHA256" ] || fail "the Blake3 and Poseidon1 archives have one SHA-256"
[ "$BLAKE3_ROOT_C" != "$GUEST_ROOT_C" ] || fail "BLAKE3_ROOT_C is the Poseidon1 root"
L=$HERE/prover/zisk-$ZISK_VERSION-keys-blake3.sha256
[ "$(wc -l < "$L" | tr -d ' ')" = 1012 ] || fail "$L does not list 1,012 files"
! grep -vqE '^[0-9a-f]{64}  provingKey/[A-Za-z0-9_./-]+$' "$L" || fail "$L has a line that is not a SHA-256 and a path under provingKey/"
! grep -qF '../' "$L" || fail "$L has a path that leaves the ZisK folder"
[ "$(sort -u "$L" | wc -l | tr -d ' ')" = 1012 ] || fail "$L lists a file twice"
grep -q '^[0-9a-f]\{64\}  provingKey/pilout.globalInfo.json$' "$L" || fail "$L does not list the key's pilout.globalInfo.json"
grep -q '^[0-9a-f]\{64\}  provingKey/zisk/vadcop_final/vadcop_final.verkey.json$' "$L" || fail "$L does not list vadcop_final.verkey.json"
# The Blake3 program key is its own line, not today's, and it is the one the recorded run of the ROM setup gave, with the same guest ELF, the same archive and the same root.
[[ ${GUEST_PROGRAM_VK_BLAKE3:-} =~ ^0x[0-9a-f]{64}$ ]] || fail "GUEST_PROGRAM_VK_BLAKE3 is missing from PINS or is not 0x and 64 hex digits"
[ "$GUEST_PROGRAM_VK_BLAKE3" != "$GUEST_PROGRAM_VK" ] || fail "GUEST_PROGRAM_VK_BLAKE3 is today's program key"
rec() { grep -E "^$1=" "$HERE/prover/fixtures/blake3-key.txt" | cut -d= -f2-; }
[ "$(rec programVK)" = "$GUEST_PROGRAM_VK_BLAKE3" ] || fail "programVK in prover/fixtures/blake3-key.txt is not GUEST_PROGRAM_VK_BLAKE3 in PINS"
[ "$(rec rootC)" = "$BLAKE3_ROOT_C" ] || fail "rootC in prover/fixtures/blake3-key.txt is not BLAKE3_ROOT_C in PINS"
[ "$(rec elf_sha256)" = "$GUEST_ELF_SHA256" ] || fail "elf_sha256 in prover/fixtures/blake3-key.txt is not GUEST_ELF_SHA256 in PINS"
[ "$(rec archive_sha256)" = "$ZISK_BLAKE3_SETUP_SHA256" ] || fail "archive_sha256 in prover/fixtures/blake3-key.txt is not ZISK_BLAKE3_SETUP_SHA256 in PINS"
[ "$(rec rulesHash)" = "$(tr -d '\n' < "$HERE/guest/fixtures/rules-hash.txt")" ] || fail "rulesHash in prover/fixtures/blake3-key.txt is not guest/fixtures/rules-hash.txt"
[ "$(rec zisk)" = "$ZISK_VERSION" ] || fail "prover/fixtures/blake3-key.txt is for another ZisK release than PINS"
# Today's chain does not change: the pins it runs on are the ones in the recorded session.
[ "$GUEST_PROGRAM_VK" = "$(grep '^programVK=' "$HERE/prover/fixtures/session.txt" | cut -d= -f2-)" ] || fail "GUEST_PROGRAM_VK is not the recorded session's"

echo "prover static checks passed"
