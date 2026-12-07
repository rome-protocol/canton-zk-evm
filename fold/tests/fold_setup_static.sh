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
# gives fold/PINS' values was shown on a CPU host (fold/SPEC.md section 13). A chain whose guest has
# another program key sets up with a key pins file on top of fold/PINS (FOLD_KEY_PINS, fold/keys/):
# the script writes that key into its own copy of normalize.circom and takes the ELF hash from the pins.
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
for f in const exec dat verkey.bin so; do echo "$f of $id" > "$d/recurser_aggregator.$f"; done
[ -z "${STUB_RANDOM:-}" ] || head -c 16 /dev/urandom >> "$d/recurser_aggregator.exec"
[ -z "${STUB_RANDOM_SO:-}" ] || head -c 16 /dev/urandom >> "$d/recurser_aggregator.so"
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
  -e "s/^FOLD_ELF_SHA256=.*/FOLD_ELF_SHA256=$(sha "$W/guest.elf")/" \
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
[ "$(echo "$lines" | wc -l)" = 9 ] || fail "--print gave: $lines"
# The recurser's witness library is a key file: without it the registration fails, so it is pinned and compared.
grep -q '^FOLD_SO_SHA256=[0-9a-f]\{64\}$' <<< "$lines" || fail "--print gave no FOLD_SO_SHA256: $lines"
grep -q '^  *KEY_FILES=.*recurser_aggregator\.so\b\|^KEY_FILES=.*recurser_aggregator\.so\b' "$HERE/prover/fold-setup.sh" || fail "KEY_FILES has no recurser_aggregator.so"
grep -q '^FOLD_ROOT=0x00000000000000010000000000000002ffffffff000000000000000000000004$' <<< "$lines" || fail "the fold root is not the verkey's four words, big-endian"
# fold/PINS has no .so digest (the default key's setup has not been run with it), so a line is added when absent.
while IFS='=' read -r k v; do sed -i "/^$k=/d" "$T/fold/PINS"; echo "$k=$v" >> "$T/fold/PINS"; done <<< "$lines"
setup | grep -q "the setup is the one the pins pin" || fail "the pinned setup was not accepted"
echo "accepted: the setup fold/PINS pins"
# The default key written into the copy gives the source's text, so the fold root of fold/PINS stays what it was.
cmp -s "$W/out/circuits/normalize.circom" "$T/fold/circuits/normalize.circom" || fail "the default key changed the circuit's text"
echo "the default key leaves the circuit's text as it is"

cp "$T/fold/PINS" "$W/PINS.good"
sed 's/^FOLD_EXEC_SHA256=.*/FOLD_EXEC_SHA256=00/' "$W/PINS.good" > "$W/PINS.bad"
refused "a pin the setup does not give" "is not the one the pins pin" FOLD_PINS="$W/PINS.bad"
sed 's/^FOLD_SO_SHA256=.*/FOLD_SO_SHA256=00/' "$W/PINS.good" > "$W/PINS.bad"
refused "a witness library the pins do not pin" "the setup gave" FOLD_PINS="$W/PINS.bad"
refused "another ZisK" "is not ZisK" STUB_COMMIT=1234567
refused "two runs that differ" "the two runs gave different recurser_aggregator.exec" STUB_RANDOM=1
refused "two runs whose witness library differs" "the two runs gave different recurser_aggregator.so" STUB_RANDOM_SO=1
refused "a verifier that can be switched off" "does not fix enabled to 1" STUB_ENABLE=1
refused "another Node tool" "are not FOLD_NODE_TREE_SHA256" STUB_NPM_OTHER=1
refused "an allow-list the ELF does not give" "derived another program key" STUB_PVK=1,2,3,4

printf 'another ELF\n' > "$W/other.elf"
if err=$(bash "$T/prover/fold-setup.sh" "$W/other.elf" "$W/key" "$W/out" 2>&1); then fail "another ELF: accepted"; fi
[[ $err == *"not the guest of the pins"* ]] || fail "another ELF: $err"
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

# A chain's key: another ELF and program key, in a key pins file on top of fold/PINS.
printf 'another chain guest\n' > "$W/chain.elf"
chain_vk=0x0123456789abcdef0123456789abcdeffedcba9876543210fedcba9876543210
chain_words=81985529216486895,81985529216486895,18364758544493064720,18364758544493064720
mkdir -p "$T/fold/keys"
K=$T/fold/keys/01234567.PINS
printf '# a chain key\nFOLD_PROGRAM_VK=%s\nFOLD_ELF_SHA256=%s\n' "$chain_vk" "$(sha "$W/chain.elf")" > "$K"
keyed() { env FOLD_KEY_PINS="$K" STUB_PVK="$chain_words" bash "$T/prover/fold-setup.sh" "$@" "$W/chain.elf" "$W/key" "$W/out-chain"; }
chain_lines=$(keyed --print | grep '^FOLD_')
[ "$(echo "$chain_lines" | wc -l)" = 9 ] || fail "--print for a chain key gave: $chain_lines"
grep -q '^    var PROGRAM_VK\[4\] = \[81985529216486895, 81985529216486895, 18364758544493064720, 18364758544493064720\];$' "$W/out-chain/circuits/normalize.circom" || fail "the chain key is not in the copy of the circuit"
[ "$(grep -c 'var PROGRAM_VK' "$W/out-chain/circuits/normalize.circom")" = 1 ] || fail "the copy does not hold exactly one PROGRAM_VK"
grep -q '^    var PROGRAM_VK\[4\] = \[370857447299442985,' "$T/fold/circuits/normalize.circom" || fail "the source circuit was changed"
grep -q '81985529216486895' "$W/out-chain/run-1/programs/aggregations/circuits/normalize.circom" || fail "the setup did not run on the copy with the chain key"
[ "$(sed -n 's/^FOLD_RECURSER_ID=//p' <<< "$chain_lines")" != "$(sed -n 's/^FOLD_RECURSER_ID=//p' "$T/fold/PINS")" ] || fail "the chain key gave the default recurser"
while IFS='=' read -r k v; do printf '%s=%s\n' "$k" "$v" >> "$K"; done <<< "$chain_lines"
keyed | grep -q "the setup is the one the pins pin" || fail "the pinned setup of the chain key was not accepted"
echo "accepted: the setup a key pins file pins"
# The key file's results are checked, and the guest ELF is the key file's.
sed 's/^FOLD_EXEC_SHA256=.*/FOLD_EXEC_SHA256=00/' "$K" > "$W/key.bad"
if err=$(env FOLD_KEY_PINS="$W/key.bad" STUB_PVK="$chain_words" bash "$T/prover/fold-setup.sh" "$W/chain.elf" "$W/key" "$W/out-chain" 2>&1); then fail "a result the key file does not pin: accepted"; fi
[[ $err == *"is not the one the pins pin"* ]] || fail "a result the key file does not pin: $err"
if err=$(env FOLD_KEY_PINS="$K" STUB_PVK="$chain_words" bash "$T/prover/fold-setup.sh" "$W/guest.elf" "$W/key" "$W/out-chain" 2>&1); then fail "the default ELF under a chain key: accepted"; fi
[[ $err == *"not the guest of the pins"* ]] || fail "the default ELF under a chain key: $err"
if err=$(env FOLD_KEY_PINS="$K" bash "$T/prover/fold-setup.sh" "$W/chain.elf" "$W/key" "$W/out-chain" 2>&1); then fail "an ELF whose key is not the chain key: accepted"; fi
[[ $err == *"derived another program key"* ]] || fail "an ELF whose key is not the chain key: $err"
if err=$(env FOLD_KEY_PINS="$W/none.PINS" bash "$T/prover/fold-setup.sh" "$W/chain.elf" "$W/key" "$W/out-chain" 2>&1); then fail "a missing key pins file: accepted"; fi
[[ $err == *"no key pins file"* ]] || fail "a missing key pins file: $err"
echo "refused: a key file's wrong result, the wrong ELF, another derived key, a missing file"

# The source circuit still holds the release's root, and one PROGRAM_VK line for the script to write.
cp "$T/fold/circuits/normalize.circom" "$W/normalize.good"
sed -i 's/var ROOT_C\[4\] = \[17146226293136250724,/var ROOT_C[4] = [17146226293136250725,/' "$T/fold/circuits/normalize.circom"
refused "a circuit whose root is not the pinned root" "normalize.circom's ROOT_C is not FOLD_LEAF_ROOT_C"
cp "$W/normalize.good" "$T/fold/circuits/normalize.circom"
sed -i '/var PROGRAM_VK\[4\]/d' "$T/fold/circuits/normalize.circom"
refused "a circuit with no PROGRAM_VK line" "normalize.circom has not exactly one PROGRAM_VK line"
echo "fold-setup.sh: all checks passed"
