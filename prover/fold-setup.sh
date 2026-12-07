#!/usr/bin/env bash
# Sets up the fold circuit (fold/SPEC.md section 8) with ZisK's recurser, unmodified:
# `cargo-zisk setup --aggregation` on fold/ostia_fold.toml under the BLAKE3 proving key. It runs the
# setup twice in two folders and stops unless both runs give byte-identical key files, then checks
# them against the pins (or prints the lines for them with --print, for a new circuit or key). The
# first run's files stay in <out>/run-1; the recurser's own files are under
# <out>/run-1/home/recurser/provingKey/recurser/<recurser id>/.
#
# Usage: prover/fold-setup.sh [--print] <guest ELF> <BLAKE3 proving key folder> <out folder>
#
# The pins are fold/PINS, the default genesis' key. A chain whose guest has another program key
# (its guest is built from its own genesis) names a key pins file in FOLD_KEY_PINS (fold/keys/<first
# four bytes of the key>.PINS), which is read after fold/PINS and sets FOLD_PROGRAM_VK, the guest's
# FOLD_ELF_SHA256 and the results below for that key; the circuit is one text, and the script writes
# the key into its own copy of it.
#
# What it checks before the setup:
#   - cargo-zisk is the release of PINS (ZISK_COMMIT);
#   - the ELF is the guest of the pins (FOLD_ELF_SHA256): the recurser takes the allow-listed program
#     key from it (ZisK's ROM setup of that ELF under the key's hash family);
#   - the four files of the proving key the setup reads have the SHA-256 fold/PINS gives them, and
#     its final circuit's key is FOLD_LEAF_ROOT_C;
#   - fold/circuits/normalize.circom holds FOLD_LEAF_ROOT_C as its constant, and one PROGRAM_VK line,
#     which the script rewrites to FOLD_PROGRAM_VK in the copy the setup reads (<out>/circuits);
#   - pil2-compiler, which the setup runs, is the tree fold/package-lock.json installs (npm ci,
#     install scripts off), FOLD_NODE_TREE_SHA256. PIL2C_EXEC points the setup at it, so ZisK's own
#     unpinned `npm install` of it never runs.
# And after it:
#   - the recurser took FOLD_PROGRAM_VK as its allow-list and FOLD_LEAF_ROOT_C as the leaves' root;
#   - the circuit it generated verifies both proofs with no input that switches a verifier off
#     (`enabled <== 1`): every fold has two non-null children (fold/SPEC.md section 10);
#   - both runs gave the same files; their recurser id, fold root and file digests are the pins'.
#
# Needs: ZisK installed (prover/install.sh; ZISK_DIR as in common.sh), cargo, jq, python3, and Node at
# NODE_VERSION with its npm. On 16 CPU cores each setup took about 5.7 minutes and its largest
# process held 43.2 GiB of memory; it needs no GPU. FOLD_PINS names another base pins file (the tests use it).
set -euo pipefail
# shellcheck disable=SC1091
. "$(dirname "$0")/common.sh"
# shellcheck disable=SC1091
. "$ROOT/prover/zisk-artifacts.sh"

print=0
if [ "${1:-}" = --print ]; then print=1; shift; fi
[ $# -eq 3 ] || fail "usage: $0 [--print] <guest ELF> <BLAKE3 proving key folder> <out folder>"
elf=$1 key=$2 out=$3
FOLD_PINS=${FOLD_PINS:-$ROOT/fold/PINS}
FOLD=$ROOT/fold
[ -f "$FOLD_PINS" ] || fail "no fold pins file at $FOLD_PINS"
set -a
# shellcheck disable=SC1090
. "$FOLD_PINS"
if [ -n "${FOLD_KEY_PINS:-}" ]; then
  [ -f "$FOLD_KEY_PINS" ] || fail "no key pins file at $FOLD_KEY_PINS"
  # shellcheck disable=SC1090
  . "$FOLD_KEY_PINS"
fi
set +a

# dec_words HEX: a 32-byte key in hex as its four words, decimal, comma-separated (SPEC.md section 4).
dec_words() { python3 -I -c 'import sys; h=sys.argv[1][2:]; assert len(h) == 64; print(",".join(str(int(h[16*i:16*i+16], 16)) for i in range(4)))' "$1"; }
# json_words FILE [FIELD...]: four words of a JSON file (numbers or strings), decimal, comma-separated,
# read exactly (jq reads numbers as doubles, which a word above 2^53 does not fit).
json_words() { python3 -I -c 'import json, sys; v = json.load(open(sys.argv[1]))
for k in sys.argv[2:]: v = v[int(k)] if k.isdigit() else v[k]
assert len(v) == 4; print(",".join(str(int(x)) for x in v))' "$@"; }
sha() { sha256sum "$1" | cut -d' ' -f1; }

# The release.
command -v cargo-zisk > /dev/null || fail "cargo-zisk is not installed (ZISK_DIR=$ZISK_DIR)"
version=$(cargo-zisk --version 2>&1 | head -n1)
case $version in *"($(printf %.7s "$ZISK_COMMIT")"*) ;; *) fail "cargo-zisk is not ZisK $ZISK_COMMIT: $version" ;; esac

# The guest.
[ -f "$elf" ] || fail "no guest ELF at $elf"
[ "$(sha "$elf")" = "$FOLD_ELF_SHA256" ] || fail "the ELF is not the guest of the pins (FOLD_ELF_SHA256)"

# The proving key: the files the setup reads.
gi=$key/pilout.globalInfo.json
[ -f "$gi" ] || fail "no proving key at $key"
name=$(jq -r '.name // "pilout"' "$gi")
[ "$(jq -r .hash "$gi")" = blake3 ] || fail "the proving key is not of the BLAKE3 family"
vf=$key/$name/vadcop_final
for f in "$gi:$FOLD_SETUP_GLOBALINFO_SHA256" "$vf/vadcop_final.verkey.json:$FOLD_SETUP_FINAL_VK_SHA256" \
  "$vf/vadcop_final.starkinfo.json:$FOLD_SETUP_STARKINFO_SHA256" "$vf/vadcop_final.verifierinfo.json:$FOLD_SETUP_VERIFIERINFO_SHA256"; do
  [ "$(sha "${f%%:*}")" = "${f##*:}" ] || fail "${f%%:*} is not the file fold/PINS pins"
done
# The constants of NormalizePublics, in the circuit's own text.
const_words() { sed -n "s/^ *var $1\[4\] = \[\(.*\)\];$/\1/p" "$FOLD/circuits/normalize.circom" | tr -d ' '; }
root_words=$(dec_words "$FOLD_LEAF_ROOT_C")
pvk_words=$(dec_words "$FOLD_PROGRAM_VK")
[ "$(json_words "$vf/vadcop_final.verkey.json")" = "$root_words" ] || fail "the proving key's final circuit key is not FOLD_LEAF_ROOT_C"
[ "$(const_words ROOT_C)" = "$root_words" ] || fail "normalize.circom's ROOT_C is not FOLD_LEAF_ROOT_C"
[ "$(grep -c '^ *var PROGRAM_VK\[4\] = \[.*\];$' "$FOLD/circuits/normalize.circom")" = 1 ] || fail "normalize.circom has not exactly one PROGRAM_VK line"

# pil2-compiler, from the lock file.
[ "$(node -v 2> /dev/null || true)" = "v$NODE_VERSION" ] || fail "Node $NODE_VERSION is not on PATH"
mkdir -p "$out"
out=$(cd "$out" && pwd)
# The circuit the setup reads: ours with FOLD_PROGRAM_VK written as PROGRAM_VK, in the source's own
# spelling (", " between words), so the default key gives the source's text and fold/PINS' fold root.
rm -rf "$out/circuits"
cp -R "$FOLD/circuits" "$out/circuits"
sed -E "s/^( *var PROGRAM_VK\[4\] = \[).*(\];)$/\1${pvk_words//,/, }\2/" "$FOLD/circuits/normalize.circom" > "$out/circuits/normalize.circom"
[ "$(sed -n 's/^ *var PROGRAM_VK\[4\] = \[\(.*\)\];$/\1/p' "$out/circuits/normalize.circom" | tr -d ' ')" = "$pvk_words" ] || fail "the circuit's copy does not hold FOLD_PROGRAM_VK"
nd=$out/node-deps
rm -rf "$nd"
mkdir -p "$nd"
cp "$FOLD/package.json" "$FOLD/package-lock.json" "$nd/"
(cd "$nd" && npm ci --ignore-scripts --no-audit --no-fund --loglevel=error) || fail "npm ci failed in $nd"
tree=$(node_tree_digest "$nd/node_modules")
[ "$tree" = "$FOLD_NODE_TREE_SHA256" ] || fail "the installed Node packages (digest $tree) are not FOLD_NODE_TREE_SHA256"
export PIL2C_EXEC=$nd/node_modules/.bin/pil2com
[ -x "$PIL2C_EXEC" ] || fail "no pil2com in $nd"

# setup_once DIR: one setup in DIR. ZisK's CLI takes an aggregation as <programs>/aggregations/<name>.toml
# and resolves the allow-list's program names against the guest workspace at <programs> (the ELF of
# each name at <target>/elf/riscv64ima-zisk-zkvm-elf/release/<name>), so DIR holds that layout with
# the guest's ELF; ZISK_HOME is DIR/home, whose provingKey is the key and where the setup writes.
setup_once() {
  local d=$1 p=$1/programs
  rm -rf "$d"
  mkdir -p "$p/aggregations" "$p/src" "$p/target/elf/riscv64ima-zisk-zkvm-elf/release" "$d/home"
  printf '[package]\nname = "ostia-fold-programs"\nversion = "0.0.0"\nedition = "2021"\npublish = false\n\n[[bin]]\nname = "zec-reth"\npath = "src/main.rs"\n\n[workspace]\n' > "$p/Cargo.toml"
  echo 'fn main() {}' > "$p/src/main.rs"
  cp "$elf" "$p/target/elf/riscv64ima-zisk-zkvm-elf/release/zec-reth"
  cp "$FOLD/ostia_fold.toml" "$p/aggregations/"
  cp -R "$out/circuits" "$p/aggregations/circuits"
  ln -s "$(cd "$key" && pwd)" "$d/home/provingKey"
  local x
  for x in bin zisk; do [ -e "$ZISK_DIR/$x" ] && ln -s "$(cd "$ZISK_DIR/$x" && pwd)" "$d/home/$x"; done
  # The guest's own setup first: the recurser reads the program key from the ROM setup it caches.
  (cd "$p" && env -u CARGO_TARGET_DIR -u CARGO_BUILD_TARGET_DIR ZISK_HOME="$d/home" ZISK_CACHE_DIR="$d/home/cache" \
    cargo-zisk setup -e "$p/target/elf/riscv64ima-zisk-zkvm-elf/release/zec-reth") > "$d/guest-setup.log" 2>&1 ||
    { tail -n 30 "$d/guest-setup.log" >&2; fail "the guest's setup failed in $d (log $d/guest-setup.log)"; }
  (cd "$p" && env -u CARGO_TARGET_DIR -u CARGO_BUILD_TARGET_DIR ZISK_HOME="$d/home" ZISK_CACHE_DIR="$d/home/cache" \
    cargo-zisk setup --aggregation "$p/aggregations/ostia_fold.toml") > "$d/setup.log" 2>&1 ||
    { tail -n 30 "$d/setup.log" >&2; fail "the setup failed in $d (log $d/setup.log)"; }
}

# The files the recurser's prover and verifier use, in a run's artifacts folder. recurser_aggregator.so is
# the witness library its registration loads (without it: "Rust lib dynamic library not found").
KEY_FILES="recurser_aggregator.const recurser_aggregator.verkey.json recurser_aggregator.verkey.bin recurser_aggregator.exec recurser_aggregator.dat recurser_aggregator.so recurser.manifest.json"

for k in 1 2; do
  echo "setup run $k"
  setup_once "$out/run-$k"
done

art() { local d; d=$(ls -d "$out/run-$1/home/recurser/provingKey/recurser"/*/ 2> /dev/null); [ "$(echo "$d" | wc -l)" = 1 ] && [ -n "$d" ] || fail "run $1 has not exactly one recurser"; echo "${d%/}"; }
a1=$(art 1) a2=$(art 2)
id=$(basename "$a1")
[ "$(basename "$a2")" = "$id" ] || fail "the two runs gave different recurser ids"
for f in $KEY_FILES; do
  [ -f "$a1/$f" ] || fail "the setup left no $f"
  cmp -s "$a1/$f" "$a2/$f" || fail "the two runs gave different $f"
done
echo "the two runs gave byte-identical key files"

m=$a1/recurser.manifest.json
[ "$(jq -r '.inputs.program_vks | length' "$m")" = 1 ] || fail "the allow-list is not one program"
[ "$(json_words "$m" inputs program_vks 0)" = "$pvk_words" ] || fail "the recurser derived another program key from the ELF than FOLD_PROGRAM_VK"
[ "$(json_words "$m" inputs zisk_vk)" = "$root_words" ] || fail "the recurser took another leaf root than FOLD_LEAF_ROOT_C"

gen=$out/run-1/home/recurser/circom
grep -q '^    enabled <== 1;$' "$gen/vadcop_final_stark.verifier.circom" || fail "the generated verifier does not fix enabled to 1"
! grep -q 'enabled <== enable;' "$gen/vadcop_final_stark.verifier.circom" || fail "the generated verifier takes an enable input"
! grep -qE 'signal input (\{binary\} )?enable' "$gen/recurser_aggregator.circom" || fail "the generated circuit takes an enable input"
echo "both verifiers of the generated circuit are always on"

fold_root=$(json_words "$a1/recurser_aggregator.verkey.json" | python3 -I -c 'import sys; print("0x" + "".join("%016x" % int(w) for w in sys.stdin.read().split(",")))')
lines="FOLD_RECURSER_ID=$id
FOLD_ROOT=$fold_root"
for f in $KEY_FILES; do
  v=${f^^}
  v=${v//./_}
  v=${v#RECURSER_AGGREGATOR_}
  v=${v/RECURSER_MANIFEST_JSON/MANIFEST}
  v=${v/VERKEY/VK}
  lines="$lines
FOLD_${v}_SHA256=$(sha "$a1/$f")"
done
if [ "$print" = 1 ]; then
  echo "$lines"
  exit 0
fi
bad=0
while IFS='=' read -r k v; do
  [ "${!k:-}" = "$v" ] || { echo "the pins have $k ${!k:-<unset>}, the setup gave $v" >&2; bad=1; }
done <<< "$lines"
[ "$bad" = 0 ] || fail "the setup is not the one the pins pin"
echo "the setup is the one the pins pin: recurser $id, fold root $fold_root"
