#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
#
# prover/fold-setup.sh against stand-ins for cargo-zisk, node and npm (ZisK and its proving key are
# not available here). The stand-in setup writes the files a real one does, from its inputs, where
# a real one writes them. So this shows that the script checks the release, the guest ELF, the
# proving key's files, the circuit's constants and the Node tool before the setup, points the
# setup at the pinned pil2-compiler, refuses two runs that differ and a generated verifier that can
# be switched off, and checks the result against fold/PINS. That a real setup is deterministic and
# gives fold/PINS' values was shown on a CPU host (fold/SPEC.md section 13).
set -euo pipefail
HERE=$(cd "$(dirname "$0")/../.." && pwd)
fail() { echo "FAIL: $*" >&2; exit 1; }
W=$(mktemp -d)
trap 'rm -rf "$W"' EXIT

# The tree: the scripts, PINS, fold's files, a fake guest ELF and proving key, the stand-ins.
T=$W/tree
mkdir -p "$T/prover" "$T/fold" "$W/bin" "$W/zisk/bin" "$W/key/zisk/vadcop_final"
cp "$HERE"/prover/{fold-setup.sh,common.sh,zisk-artifacts.sh} "$T/prover/"
cp -R "$HERE"/fold/{ostia_fold.toml,circuits,package.json,package-lock.json,PINS} "$T/fold/"
printf 'a guest ELF\n' > "$W/guest.elf"
sed "s/^GUEST_ELF_SHA256=.*/GUEST_ELF_SHA256=$(sha256sum "$W/guest.elf" | cut -d' ' -f1)/" "$HERE/PINS" > "$T/PINS"
# shellcheck disable=SC1091
. "$T/PINS"
echo '{"name": "zisk", "hash": "blake3"}' > "$W/key/pilout.globalInfo.json"
echo '[17146226293136250724, 16833344589786796689, 10321050178608571017, 2095991909911874349]' > "$W/key/zisk/vadcop_final/vadcop_final.verkey.json"
echo '{"starkStruct": {"nBits": 17}}' > "$W/key/zisk/vadcop_final/vadcop_final.starkinfo.json"
echo '{}' > "$W/key/zisk/vadcop_final/vadcop_final.verifierinfo.json"

cat > "$W/bin/node" << EOF
#!/bin/sh
[ "\$1" = -v ] && echo "v$NODE_VERSION"
EOF
cat > "$W/bin/npm" << 'EOF'
#!/bin/sh
# npm ci: a fixed pil2-compiler tree (another one when STUB_NPM_OTHER is set).
[ "$1" = ci ] || exit 1
mkdir -p node_modules/pil2-compiler/src node_modules/.bin
echo "pil2-compiler ${STUB_NPM_OTHER:-}" > node_modules/pil2-compiler/src/pil.js
chmod +x node_modules/pil2-compiler/src/pil.js
ln -s ../pil2-compiler/src/pil.js node_modules/.bin/pil2com
EOF
cat > "$W/zisk/bin/cargo-zisk" << 'EOF'
#!/usr/bin/env bash
# The setup's files, under $ZISK_HOME/recurser as a real setup writes them, made from its inputs.
set -euo pipefail
if [ "$1" = --version ]; then echo "cargo-zisk 1.4.0-alpha [cpu] (${STUB_COMMIT:-64a1f16} 2026-10-29)"; exit 0; fi
rom=${ZISK_CACHE_DIR:?}/rom-setup
if [ "$1 $2" = "setup -e" ]; then mkdir -p "$ZISK_CACHE_DIR" && sha256sum < "$3" > "$rom"; exit 0; fi
[ "$1 $2" = "setup --aggregation" ] || exit 2
[ -x "${PIL2C_EXEC:?the setup was not pointed at a pil2-compiler}" ] || exit 3
agg=$(dirname "$3")
elf=$agg/../target/elf/riscv64ima-zisk-zkvm-elf/release/zec-reth
[ -f "$elf" ] || { echo "no ELF where the CLI looks for the allow-list's program" >&2; exit 4; }
[ "$(sha256sum < "$elf")" = "$(cat "$rom" 2> /dev/null)" ] || { echo "ROM merkle setup has not been performed yet" >&2; exit 5; }
id=$(cat "$3" "$agg"/circuits/*.circom "$elf" "$ZISK_HOME/provingKey/zisk/vadcop_final/vadcop_final.verkey.json" | sha256sum | cut -d' ' -f1)
d=$ZISK_HOME/recurser/provingKey/recurser/$id
mkdir -p "$d" "$ZISK_HOME/recurser/circom"
for f in const exec dat verkey.bin; do echo "$f of $id" > "$d/recurser_aggregator.$f"; done
[ -z "${STUB_RANDOM:-}" ] || head -c 16 /dev/urandom >> "$d/recurser_aggregator.exec"
echo '[1, 2, 18446744069414584320, 4]' > "$d/recurser_aggregator.verkey.json"
pvk=${STUB_PVK:-370857447299442985,8242914788735805591,17048545573118486147,18343014878869722409}
root=$(tr -d '[] \n' < "$ZISK_HOME/provingKey/zisk/vadcop_final/vadcop_final.verkey.json")
q() { echo "\"${1//,/\",\"}\""; }
echo "{\"recurser_id\": \"$id\", \"inputs\": {\"zisk_vk\": [$(q "$root")], \"program_vks\": [[$(q "$pvk")]]}}" > "$d/recurser.manifest.json"
if [ -n "${STUB_ENABLE:-}" ]; then e='    enabled <== enable;'; else e='    enabled <== 1;'; fi
printf 'template StarkVerifier() {\n    signal {binary} enabled;\n%s\n}\n' "$e" > "$ZISK_HOME/recurser/circom/vadcop_final_stark.verifier.circom"
echo 'template Main(nPublics) {}' > "$ZISK_HOME/recurser/circom/recurser_aggregator.circom"
EOF
chmod +x "$W/bin/node" "$W/bin/npm" "$W/zisk/bin/cargo-zisk"
export PATH=$W/bin:$PATH ZISK_DIR=$W/zisk

# The fold pins of this tree: the key's files and the stand-in tool's tree.
# shellcheck disable=SC1091
. "$T/prover/zisk-artifacts.sh"
mkdir "$W/nd" && (cd "$W/nd" && npm ci)
tree=$(node_tree_digest "$W/nd/node_modules")
sha() { sha256sum "$1" | cut -d' ' -f1; }
sed -i -e "s/^FOLD_NODE_TREE_SHA256=.*/FOLD_NODE_TREE_SHA256=$tree/" \
  -e "s/^FOLD_SETUP_GLOBALINFO_SHA256=.*/FOLD_SETUP_GLOBALINFO_SHA256=$(sha "$W/key/pilout.globalInfo.json")/" \
  -e "s/^FOLD_SETUP_FINAL_VK_SHA256=.*/FOLD_SETUP_FINAL_VK_SHA256=$(sha "$W/key/zisk/vadcop_final/vadcop_final.verkey.json")/" \
  -e "s/^FOLD_SETUP_STARKINFO_SHA256=.*/FOLD_SETUP_STARKINFO_SHA256=$(sha "$W/key/zisk/vadcop_final/vadcop_final.starkinfo.json")/" \
  -e "s/^FOLD_SETUP_VERIFIERINFO_SHA256=.*/FOLD_SETUP_VERIFIERINFO_SHA256=$(sha "$W/key/zisk/vadcop_final/vadcop_final.verifierinfo.json")/" \
  "$T/fold/PINS"

setup() { bash "$T/prover/fold-setup.sh" "$@" "$W/guest.elf" "$W/key" "$W/out"; }
# refused WHAT MESSAGE [VAR=VALUE...]: the script fails, saying MESSAGE.
refused() {
  local what=$1 msg=$2 err
  shift 2
  if err=$(env "$@" bash "$T/prover/fold-setup.sh" "$W/guest.elf" "$W/key" "$W/out" 2>&1); then fail "$what: accepted"; fi
  [[ $err == *"$msg"* ]] || fail "$what: refused for another reason: $err"
  echo "refused: $what"
}

# --print gives the lines for fold/PINS; with them in fold/PINS the check passes.
lines=$(setup --print | grep '^FOLD_')
[ "$(echo "$lines" | wc -l)" = 8 ] || fail "--print gave: $lines"
grep -q '^FOLD_ROOT=0x00000000000000010000000000000002ffffffff000000000000000000000004$' <<< "$lines" || fail "the fold root is not the verkey's four words, big-endian"
while IFS='=' read -r k v; do sed -i "s/^$k=.*/$k=$v/" "$T/fold/PINS"; done <<< "$lines"
setup | grep -q "the setup is the one fold/PINS pins" || fail "the pinned setup was not accepted"
echo "accepted: the setup fold/PINS pins"

cp "$T/fold/PINS" "$W/PINS.good"
sed 's/^FOLD_EXEC_SHA256=.*/FOLD_EXEC_SHA256=00/' "$W/PINS.good" > "$W/PINS.bad"
refused "a pin the setup does not give" "is not the one fold/PINS pins" FOLD_PINS="$W/PINS.bad"
refused "another ZisK" "is not ZisK" STUB_COMMIT=1234567
refused "two runs that differ" "the two runs gave different recurser_aggregator.exec" STUB_RANDOM=1
refused "a verifier that can be switched off" "does not fix enabled to 1" STUB_ENABLE=1
refused "another Node tool" "are not FOLD_NODE_TREE_SHA256" STUB_NPM_OTHER=1
refused "an allow-list the ELF does not give" "derived another program key" STUB_PVK=1,2,3,4

printf 'another ELF\n' > "$W/other.elf"
if err=$(bash "$T/prover/fold-setup.sh" "$W/other.elf" "$W/key" "$W/out" 2>&1); then fail "another ELF: accepted"; fi
[[ $err == *"not the guest of PINS"* ]] || fail "another ELF: $err"
echo "refused: another ELF"

cp -R "$W/key" "$W/key2"
echo '{"name": "zisk", "hash": "poseidon1"}' > "$W/key2/pilout.globalInfo.json"
if err=$(bash "$T/prover/fold-setup.sh" "$W/guest.elf" "$W/key2" "$W/out" 2>&1); then fail "a Poseidon1 key: accepted"; fi
[[ $err == *"not of the BLAKE3 family"* ]] || fail "a Poseidon1 key: $err"
echo "refused: a key of another family"
rm -rf "$W/key2" && cp -R "$W/key" "$W/key2"
echo '{"starkStruct": {"nBits": 18}}' > "$W/key2/zisk/vadcop_final/vadcop_final.starkinfo.json"
if err=$(bash "$T/prover/fold-setup.sh" "$W/guest.elf" "$W/key2" "$W/out" 2>&1); then fail "a changed key file: accepted"; fi
[[ $err == *"is not the file fold/PINS pins"* ]] || fail "a changed key file: $err"
echo "refused: a changed key file"

sed -i 's/var PROGRAM_VK\[4\] = \[370857447299442985,/var PROGRAM_VK[4] = [370857447299442986,/' "$T/fold/circuits/normalize.circom"
refused "a circuit whose constant is not the pinned key" "normalize.circom's PROGRAM_VK is not FOLD_PROGRAM_VK"
echo "fold-setup.sh: all checks passed"
