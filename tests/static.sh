#!/usr/bin/env bash
# Checks that need no Docker: the pins are well formed and agree with the genesis.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
set -a
# shellcheck disable=SC1091
. "$ROOT/PINS"
set +a

fail() { echo "FAIL: $*" >&2; exit 1; }

for k in CHAIN_ID TESTNET_CHAIN_ID GAS_CAP RETH_VERSION RETH_IMAGE BUSYBOX_IMAGE \
         ZISK_VERSION ZISK_COMMIT ZISK_ETH_CLIENT_VERSION ZISK_ETH_CLIENT_COMMIT \
         CANTON_VERSION CANTON_PROTOCOL_VERSION CANTON_TARBALL_URL CANTON_TARBALL_SHA256 CANTON_JAR_SHA256 DAML_SDK_TAG DAML_SDK_VERSION DAML_SDK_MANIFEST_SHA256 DAMLC_VERSION \
         DAMLC_LINUX_AMD64_MANIFEST_SHA256 DPM_VERSION DPM_LINUX_AMD64_SHA256 DPM_REGISTRY DAML_TARGET JAVA_MAJOR GATEWAY_ADDRESS SOLC_VERSION SOLC_IMAGE SOLC_SANDBOX_IMAGE; do
  [ -n "${!k:-}" ] || fail "PINS is missing $k"
done
[[ $RETH_IMAGE =~ @sha256:[0-9a-f]{64}$ ]] || fail "RETH_IMAGE is not pinned by digest"
[[ $BUSYBOX_IMAGE =~ @sha256:[0-9a-f]{64}$ ]] || fail "BUSYBOX_IMAGE is not pinned by digest"
[[ ${EXPLORER_NODE_IMAGE:-} =~ @sha256:[0-9a-f]{64}$ ]] || fail "EXPLORER_NODE_IMAGE is missing or not pinned by digest"
# Every pinned image has the image ID that the pinned-images action holds a cache entry to (see the note in PINS).
for k in $(grep -oE '^[A-Z][A-Z0-9_]*_IMAGE=' "$ROOT/PINS" | tr -d =); do
  [[ ${!k} =~ @sha256:[0-9a-f]{64}$ ]] || fail "$k is not pinned by digest"
  v=${k}_ID
  [[ ${!v:-} =~ ^sha256:[0-9a-f]{64}$ ]] || fail "$k has no $v (sha256: and 64 hex digits) in PINS"
done
[ -z "${FOUNDRY_IMAGE:-}${FOUNDRY_VERSION:-}" ] || fail "PINS must not pin Foundry: the chain has no funded test accounts"
[[ $ZISK_COMMIT =~ ^[0-9a-f]{40}$ ]] || fail "ZISK_COMMIT is not a full commit hash"
[[ $ZISK_ETH_CLIENT_COMMIT =~ ^[0-9a-f]{40}$ ]] || fail "ZISK_ETH_CLIENT_COMMIT is not a full commit hash"
# The Lean proofs (formal/): their tools are pinned, and each is about the Rust file it names as it is (formal/check.sh does the rest).
for k in FORMAL_AENEAS_COMMIT FORMAL_CHARON_COMMIT; do [[ ${!k:-} =~ ^[0-9a-f]{40}$ ]] || fail "$k is missing from PINS or is not a full commit hash"; done
for k in FORMAL_LEAN_LINUX_AMD64_SHA256 FORMAL_AENEAS_LINUX_AMD64_SHA256; do [[ ${!k:-} =~ ^[0-9a-f]{64}$ ]] || fail "$k is missing from PINS or is not a SHA-256"; done
[ "$(cat "$ROOT/formal/lean-toolchain")" = "leanprover/lean4:v${FORMAL_LEAN_VERSION:-}" ] || fail "formal/lean-toolchain is not FORMAL_LEAN_VERSION"
grep -qF "rev = \"$FORMAL_AENEAS_COMMIT\"" "$ROOT/formal/lakefile.toml" || fail "formal/lakefile.toml does not require Aeneas at FORMAL_AENEAS_COMMIT"
(cd "$ROOT" && sha256sum -c --quiet formal/OstiaMldsa/SOURCE) || fail "guest/mldsa/src/lib.rs changed: translate it again and redo the proof (formal/README.md)"
# The files a reviewer reads (the spec, the two models of what the proof does not cover, the five top statements, the allowed axioms) are pinned by SHA-256, so a change to any of them is a visible change to formal/OstiaMldsa/TRUSTED.
(cd "$ROOT" && sha256sum -c --quiet formal/OstiaMldsa/TRUSTED) || fail "a trusted Lean file changed: the reviewer must read it again, then update formal/OstiaMldsa/TRUSTED (formal/README.md)"
[ "$(sed 's/^[0-9a-f]*  //' "$ROOT/formal/OstiaMldsa/TRUSTED" | tr '\n' ' ')" = "formal/OstiaMldsa/Spec.lean formal/OstiaMldsa/TypesExternal.lean formal/OstiaMldsa/FunsExternal.lean formal/OstiaMldsa/Statements.lean formal/OstiaMldsa/axioms.txt " ] || fail "formal/OstiaMldsa/TRUSTED must list exactly Spec.lean, TypesExternal.lean, FunsExternal.lean, Statements.lean and axioms.txt"
# A Proofs.lean is read by nobody, and Statements.lean imports it, so it must not change how the pinned statements are read or run anything while it builds:
# no instance, notation, infix, infixl, infixr, prefix, postfix, syntax, macro, macro_rules, elab, elab_rules, axiom or export (nor declare_syntax_cat, unif_hint or initialize),
# no #eval, run_cmd, run_tac or skipKernelTC, and no import but the target's own pinned Spec.lean. @[step], attribute [local step] and set_option ... in stay allowed.
lean_proofs_clean() { # file: prints each offending line and fails if there is one
  local f=$1 d clean=1 w='(^|[^[:alnum:]_.'"'"'])(instance|notation|infix|infixl|infixr|prefix|postfix|syntax|macro|macro_rules|elab|elab_rules|axiom|export|declare_syntax_cat|unif_hint|initialize|run_cmd|run_tac)($|[^[:alnum:]_.'"'"'])'
  d=$(basename "$(dirname "$f")")
  grep -nE "$w|#eval|skipKernelTC" "$f" && clean=0
  [ "$(grep -E '^(public |private )?import ' "$f")" = "import $d.Spec" ] || { echo "$f: its imports must be exactly 'import $d.Spec'"; clean=0; }
  [ "$clean" = 1 ]
}
shopt -s nullglob
proofs=("$ROOT"/formal/*/Proofs.lean)
shopt -u nullglob
[ "${#proofs[@]}" -ge 1 ] || fail "no formal/*/Proofs.lean found"
for f in "${proofs[@]}"; do
  lean_proofs_clean "$f" >&2 || fail "${f#"$ROOT"/} declares or runs something that can change how the pinned statements read (tests/static.sh, lean_proofs_clean)"
done
# The check itself: it fails on a sample for each forbidden command, and passes on the allowed ones.
SAMPLE=$(mktemp -d); trap 'rm -rf "$SAMPLE"' EXIT; mkdir "$SAMPLE/OstiaSample"
printf 'import OstiaSample.Spec\n@[step]\ntheorem t : True := trivial\nattribute [local step] t\nset_option maxRecDepth 100000 in\ntheorem u : True := trivial\n' > "$SAMPLE/OstiaSample/Proofs.lean"
lean_proofs_clean "$SAMPLE/OstiaSample/Proofs.lean" >/dev/null 2>&1 || fail "the Proofs.lean check rejects a file that uses only what is allowed"
# shellcheck disable=SC2016
for line in 'instance (priority := high) : LE Nat := ⟨fun _ _ => True⟩' 'local instance : LE Nat := ⟨fun _ _ => True⟩' 'attribute [instance] foo' '@[instance] def x := 1' \
            'notation "x" => 1' 'infix:50 " ≺ " => Nat.lt' 'infixl:65 " + " => Nat.mul' 'infixr:65 " + " => Nat.mul' 'prefix:max "-" => Nat.succ' 'postfix:max "!" => Nat.succ' \
            'syntax "foo" : term' 'macro "foo" : term => `(1)' 'macro_rules | `(foo) => `(2)' 'elab "foo" : term => pure' 'elab_rules : term | `(foo) => pure' \
            'axiom bad : False' 'export Nat (succ)' '#eval IO.println "x"' 'run_cmd pure ()' 'example : True := by run_tac pure ()' 'set_option debug.skipKernelTC true in' 'theorem a : True := by skipKernelTC'; do
  printf 'import OstiaSample.Spec\n%s\n' "$line" > "$SAMPLE/OstiaSample/Proofs.lean"
  ! lean_proofs_clean "$SAMPLE/OstiaSample/Proofs.lean" >/dev/null 2>&1 || fail "the Proofs.lean check accepts: $line"
done
printf 'import OstiaSample.Spec\nimport OstiaSample.Other\n' > "$SAMPLE/OstiaSample/Proofs.lean"
! lean_proofs_clean "$SAMPLE/OstiaSample/Proofs.lean" >/dev/null 2>&1 || fail "the Proofs.lean check accepts an import other than the target's Spec"
# The axiom comparison check.sh makes (formal/axioms-diff.sh) passes on the committed list and fails on a different one, an empty one and an extra one.
(cd "$ROOT/formal" && ./axioms-diff.sh < OstiaMldsa/axioms.txt) || fail "formal/axioms-diff.sh rejects the committed axioms.txt"
for t in 's/Quot.sound/sorryAx/' '1d' 's/propext, //' '5s/\]$/, sorryAx]/'; do
  ! (cd "$ROOT/formal" && sed -e "$t" OstiaMldsa/axioms.txt | ./axioms-diff.sh) >/dev/null 2>&1 || fail "formal/axioms-diff.sh accepts a changed axiom list ($t)"
done
! (cd "$ROOT/formal" && { cat OstiaMldsa/axioms.txt; echo "'ostia_mldsa.extra' depends on axioms: []"; } | ./axioms-diff.sh) >/dev/null 2>&1 || fail "formal/axioms-diff.sh accepts an extra line"
! (cd "$ROOT/formal" && printf '' | ./axioms-diff.sh) >/dev/null 2>&1 || fail "formal/axioms-diff.sh accepts an empty print-out"
grep -qF 'lake env lean OstiaMldsa/Statements.lean' "$ROOT/formal/check.sh" || fail "formal/check.sh must take the axioms from the pinned Statements.lean"
[ ! -e "$ROOT/formal/OstiaMldsa/Axioms.lean" ] || fail "formal/OstiaMldsa/Axioms.lean is not pinned: the axioms are printed by Statements.lean"
# The two vector files that the node and the guest adapters replay: each is the file PINS records.
for pair in MLDSA_VECTORS_SHA256:mldsa.json MLDSA_EDGES_SHA256:mldsa-edges.json; do
  var=${pair%%:*}; f=$ROOT/guest/mldsa/vectors/${pair##*:}
  [[ ${!var:-} =~ ^[0-9a-f]{64}$ ]] || fail "$var is missing from PINS or is not a SHA-256"
  [ "$(sha256sum "$f" | cut -d' ' -f1)" = "${!var}" ] || fail "guest/mldsa/vectors/${pair##*:} is not the file PINS records ($var)"
done
(cd "$ROOT" && sha256sum -c --quiet formal/OstiaSelect/SOURCE) || fail "sidecar/src/select.rs changed: translate it again and redo the proof (formal/README.md)"
# What prover/install.sh installs is pinned by content: the installer, the toolchain, the release binaries and the proving key by SHA-256,
# every file the key unpacks to by a list, our PLONK key by the SHA-256 of its five files, the Node packages it is built with
# by a tree digest, and the ptau it is built on by its published blake2b-512 and a SHA-256.
for k in ZISKUP_SHA256 ZISK_TOOLCHAIN_SHA256 ZISK_RELEASE_SHA256 ZISK_STARK_SETUP_SHA256 ZISK_PTAU_SHA256 ZISK_PUBLICS_INFO_SHA256 PLONK_NODE_TREE_SHA256 \
         ZISK_PLONK_FINAL_ZK_SHA256 ZISK_PLONK_FINAL_VK_SHA256 ZISK_PLONK_VERIFIER_SHA256 ZISK_VADCOP_FINAL_VK_SHA256 ZISK_RECURSIVEF_VK_SHA256; do
  [[ ${!k:-} =~ ^[0-9a-f]{64}$ ]] || fail "$k is missing from PINS or is not a SHA-256"
done
[[ ${ZISK_PTAU_BLAKE2B:-} =~ ^[0-9a-f]{128}$ ]] || fail "ZISK_PTAU_BLAKE2B is missing from PINS or is not a blake2b-512"
keys=$ROOT/prover/zisk-$ZISK_VERSION-keys.sha256
[ -s "$keys" ] || fail "PINS names ZisK $ZISK_VERSION but there is no list of its key files ($keys)"
! grep -vqE '^[0-9a-f]{64}  provingKey(Snark)?/[A-Za-z0-9_./-]+$' "$keys" || fail "$keys has a line that is not a SHA-256 and a path under provingKey/ or provingKeySnark/"
! grep -qF '../' "$keys" || fail "$keys has a path that leaves the ZisK folder"
# The list of the 22 files of our PLONK key, and the five pins in PINS: the same hashes.
plonk_list=$ROOT/prover/zisk-$ZISK_VERSION-plonk-key.sha256
[ "$(wc -l < "$plonk_list" | tr -d ' ')" = 22 ] || fail "$plonk_list does not list 22 files"
! grep -vqE '^[0-9a-f]{64}  provingKeySnark/[A-Za-z0-9_./-]+$' "$plonk_list" || fail "$plonk_list has a line that is not a SHA-256 and a path under provingKeySnark/"
for pin in ZISK_PLONK_FINAL_ZK_SHA256:final/final.zkey ZISK_PLONK_FINAL_VK_SHA256:final/final.verkey.json ZISK_PLONK_VERIFIER_SHA256:final/PlonkVerifier.sol \
           ZISK_VADCOP_FINAL_VK_SHA256:vadcop_final.verkey.json ZISK_RECURSIVEF_VK_SHA256:recursivef/recursivef.verkey.json; do
  var=${pin%%:*}; path=${pin##*:}
  [ "${!var}" = "$(grep -F "  provingKeySnark/$path" "$plonk_list" | cut -d' ' -f1)" ] || fail "$var in PINS is not the hash of $path in $(basename "$plonk_list")"
done
[ "$(sha256sum "$ROOT/prover/plonk-key/publics.json" | cut -d' ' -f1)" = "$ZISK_PUBLICS_INFO_SHA256" ] || fail "prover/plonk-key/publics.json is not the pinned ZISK_PUBLICS_INFO_SHA256"
# The Node packages of the PLONK key come from a lock file that pins every one of them: a registry package by its integrity hash, the git package
# (pil2-compiler) by a full commit hash over https, and nothing else.
jq -e '[.packages | to_entries[] | select(.key != "") | .value] | all(
  ((.resolved // "") | startswith("https://registry.npmjs.org/")) and (.integrity // "" | startswith("sha512-"))
  or ((.resolved // "") | test("^git\\+https://github\\.com/0xPolygonHermez/pil2-compiler\\.git#[0-9a-f]{40}$")))' "$ROOT/prover/plonk-key/package-lock.json" >/dev/null \
  || fail "prover/plonk-key/package-lock.json has a package that is not pinned by integrity or by a full commit hash"
jq -e '.dependencies | to_entries | all(.value | test("^[0-9]+\\.[0-9]+\\.[0-9]+$") or test("#[0-9a-f]{40}$"))' "$ROOT/prover/plonk-key/package.json" >/dev/null \
  || fail "prover/plonk-key/package.json has a version that is a range or a branch"
[ "$(jq -r '.dependencies.snarkjs' "$ROOT/prover/plonk-key/package.json")" = "$SNARKJS_VERSION" ] || fail "snarkjs in prover/plonk-key/package.json is not SNARKJS_VERSION"
[[ $ZISK_TOOLCHAIN =~ ^zisk-4\.[0-9]+\.[0-9]+$ ]] || fail "ZISK_TOOLCHAIN is not a zisk-4.x.y release"
# Every script that starts the real sidecar names its ZisK release: the sidecar has no default release and refuses to start without one.
bad=$(grep -rnE 'release/zk-sidecar"? +--program-vk' "$ROOT/tests" "$ROOT/network" 2>/dev/null | grep -v -e '--zisk-release' -e 'T/sidecar/target' || true)  # (tests/network_checks.sh starts a stand-in that records its command line, as an older sidecar)
[ -z "$bad" ] || fail "a script starts zk-sidecar without --zisk-release: $bad"
# The guest's program key, root and ELF are the ones the recorded session holds, and the rules hash is the recorded one.
for k in GUEST_PROGRAM_VK GUEST_ROOT_C; do [[ ${!k:-} =~ ^0x[0-9a-f]{64}$ ]] || fail "$k is missing from PINS or is not 0x and 64 hex digits"; done
[[ ${GUEST_ELF_SHA256:-} =~ ^[0-9a-f]{64}$ ]] || fail "GUEST_ELF_SHA256 is missing from PINS or is not a SHA-256"
session_fact() { grep -E "^$1=" "$ROOT/prover/fixtures/session.txt" | cut -d= -f2-; }
[ "$(session_fact programVK)" = "$GUEST_PROGRAM_VK" ] || fail "programVK in prover/fixtures/session.txt is not GUEST_PROGRAM_VK in PINS"
[ "$(session_fact rootC)" = "$GUEST_ROOT_C" ] || fail "rootC in prover/fixtures/session.txt is not GUEST_ROOT_C in PINS"
[ "$(session_fact elf_sha256)" = "$GUEST_ELF_SHA256" ] || fail "elf_sha256 in prover/fixtures/session.txt is not GUEST_ELF_SHA256 in PINS"
[ "$(session_fact rulesHash)" = "$(tr -d '\n' < "$ROOT/guest/fixtures/rules-hash.txt")" ] || fail "rulesHash in prover/fixtures/session.txt is not guest/fixtures/rules-hash.txt"
# The same guest under the Blake3 key: its pair is a new pair of PINS beside today's (which stay what the recorded session holds, above), and it is the record's
# (prover/fixtures/blake3-key.txt) and the fold circuit's (fold/PINS, which holds the same two values and the same archive).
for k in GUEST_PROGRAM_VK_BLAKE3 BLAKE3_ROOT_C; do [[ ${!k:-} =~ ^0x[0-9a-f]{64}$ ]] || fail "$k is missing from PINS or is not 0x and 64 hex digits"; done
[ "$GUEST_PROGRAM_VK_BLAKE3" != "$GUEST_PROGRAM_VK" ] || fail "GUEST_PROGRAM_VK_BLAKE3 is GUEST_PROGRAM_VK: a program key carries its hash mode"
[ "$BLAKE3_ROOT_C" != "$GUEST_ROOT_C" ] || fail "BLAKE3_ROOT_C is GUEST_ROOT_C: the Blake3 final circuit is not the PLONK one"
b3_fact() { grep -E "^$1=" "$ROOT/prover/fixtures/blake3-key.txt" | cut -d= -f2-; }
[ "$(b3_fact programVK)" = "$GUEST_PROGRAM_VK_BLAKE3" ] || fail "programVK in prover/fixtures/blake3-key.txt is not GUEST_PROGRAM_VK_BLAKE3 in PINS"
[ "$(b3_fact rootC)" = "$BLAKE3_ROOT_C" ] || fail "rootC in prover/fixtures/blake3-key.txt is not BLAKE3_ROOT_C in PINS"
[ "$(b3_fact elf_sha256)" = "$GUEST_ELF_SHA256" ] || fail "elf_sha256 in prover/fixtures/blake3-key.txt is not GUEST_ELF_SHA256 in PINS"
fold_pin() { grep -E "^$1=" "$ROOT/fold/PINS" | cut -d= -f2-; }
[ "$(fold_pin FOLD_PROGRAM_VK)" = "$GUEST_PROGRAM_VK_BLAKE3" ] || fail "FOLD_PROGRAM_VK in fold/PINS is not GUEST_PROGRAM_VK_BLAKE3 in PINS"
[ "$(fold_pin FOLD_LEAF_ROOT_C)" = "$BLAKE3_ROOT_C" ] || fail "FOLD_LEAF_ROOT_C in fold/PINS is not BLAKE3_ROOT_C in PINS"
[ "$(fold_pin FOLD_BLAKE3_SETUP_SHA256)" = "$ZISK_BLAKE3_SETUP_SHA256" ] || fail "FOLD_BLAKE3_SETUP_SHA256 in fold/PINS is not ZISK_BLAKE3_SETUP_SHA256 in PINS"
# The switch recipe (network/README.md, "Switching the proof kind") is there, gives the STARK range its own pair and the pair change its timing, and makes no claim beyond how to switch.
RECIPE=$(awk '/^## Switching the proof kind$/{on=1; next} on && /^## /{exit} on' "$ROOT/network/README.md")
[ -n "$RECIPE" ] || fail 'network/README.md has no section "Switching the proof kind"'
# shellcheck disable=SC2016
for want in '--key $PVK:$ROOTC:1.4.0@..$N --key $BVK:$BROOTC:1.4.0-stark@$N..' 'GUEST_PROGRAM_VK_BLAKE3' 'BLAKE3_ROOT_C' '--pause-at' 'pause-at-N.release' '--program-step propose' '--program-step accept' 'after block N-1 has committed and before block N' '`log` argument' 'zisk@N=1.4.0-stark' 'sidecar.sh keys'; do
  grep -qF -- "$want" <<<"$RECIPE" || fail "the switch recipe does not say: $want"
done
! grep -qiE 'quantum|post-quantum' <<<"$RECIPE" || fail "the switch recipe makes a claim about more than how to switch"
! grep -qE -- '--program-vk 0x|--root-c 0x' <<<"$RECIPE" || fail "the switch recipe gives setup.py a 0x value (it takes 64 lowercase hex digits without it)"
# The recipe says where a chain's own keys come from: they are the chain's, not the values of PINS (a program key depends on the genesis file the guest was built from), and the Blake3 program key is built from the chain's genesis.
# shellcheck disable=SC2016
for want in 'build-guest.sh <the chain' 'ZISK_KEY_FAMILY=blake3' "the chain's own guest" "only for a chain built from \`network/genesis.json\`" 'The roots are the same for every guest'; do
  grep -qF -- "$want" <<<"$RECIPE" || fail "the switch recipe does not say where the chain's own keys come from: $want"
done
# The recipe gives the archive's read address to both readers of it: every confirming sidecar (--proof-source, so a push that does not reach it is pulled) and the explorer (PROOF_SOURCE, which turns on /api/proof).
# shellcheck disable=SC2016
for want in '--proof-source https://<base>/leaf/{sha2}/{sha}' 'PROOF_SOURCE=https://<base>/leaf/{sha2}/{sha}' '`proofRoute`'; do
  grep -qF -- "$want" <<<"$RECIPE" || fail "the switch recipe does not give the archive's read address: $want"
done
# The recipe says that the scripts take the proof settings across a restart, which keys a live chain and the scratch sidecar use, and the exact wording the checks below look for.
# shellcheck disable=SC2016
for want in 'CZE_PROOF_STORE' 'CZE_PROOF_PUT_TOKEN_FILE' 'CZE_PROOF_SOURCES' 'no the proof is not available' 'the Blake3 program key of that chain'"'"'s own guest ELF' '$BUILDER_WORK` is the builder' 'one argument per line' 'a `pause-at-$N.release` that is left' 'put port cannot be reached at all from another host' 'is installed on the builder'"'"'s host'; do
  grep -qF -- "$want" <<<"$RECIPE" || fail "the switch recipe does not say: $want"
done
! grep -qF 'keep starting the sidecars with the single key of the record' "$ROOT/network/README.md" || fail "network/README.md says the scripts start sidecars with a single key only"
! grep -qE 'are the four values of .PINS' <<<"$RECIPE" || fail "the switch recipe takes the chain's keys from PINS (they are the default genesis guest's)"
# Today's three lines stay, each once, and the new two are each there once.
for k in GUEST_PROGRAM_VK GUEST_ROOT_C ZISK_VADCOP_FINAL_VK_SHA256 GUEST_PROGRAM_VK_BLAKE3 BLAKE3_ROOT_C; do [ "$(grep -c "^$k=" "$ROOT/PINS")" = 1 ] || fail "$k is not in PINS exactly once"; done

# The Canton and Daml toolchain is pinned by content: a SHA-256 for the Canton tarball and jar, the dpm program, the SDK manifest and the compiler's registry manifest.
for k in CANTON_TARBALL_SHA256 CANTON_JAR_SHA256 DPM_LINUX_AMD64_SHA256 DAML_SDK_MANIFEST_SHA256 DAMLC_LINUX_AMD64_MANIFEST_SHA256; do
  [[ ${!k} =~ ^[0-9a-f]{64}$ ]] || fail "$k is not a SHA-256"
done
[[ $CANTON_PROTOCOL_VERSION =~ ^[0-9]+$ ]] || fail "CANTON_PROTOCOL_VERSION is not a number"
[[ $CANTON_VERSION == 3.[67].* ]] || fail "CANTON_VERSION is not a 3.6 or 3.7 build (the external call is in 3.6 and later)"
[[ $CANTON_VERSION =~ ^3\.[67]\.[0-9]+$ ]] || fail "CANTON_VERSION is not a released 3.6 or 3.7 version"
[ "$CANTON_TARBALL_URL" = "https://github.com/digital-asset/canton/releases/download/v$CANTON_VERSION/canton-open-source-$CANTON_VERSION.tar.gz" ] || fail "CANTON_TARBALL_URL is not the release tarball of CANTON_VERSION"
[[ $DAML_SDK_TAG =~ ^3\.6\.[0-9]+$ && $DAML_SDK_VERSION == "$DAML_SDK_TAG" ]] || fail "DAML_SDK_TAG and DAML_SDK_VERSION are not one released 3.6 SDK"
[[ $DAMLC_VERSION =~ ^3\.6\.[0-9]+$ && $DPM_VERSION =~ ^[0-9.]+$ ]] || fail "DAMLC_VERSION or DPM_VERSION is not a release (no snapshot)"
[ "$DPM_REGISTRY" = europe-docker.pkg.dev/da-images/public ] || fail "DPM_REGISTRY is not the public registry (the unstable one holds snapshots)"
[[ $DAMLC_VERSION == 3.6.* ]] || fail "DAMLC_VERSION is not a 3.6 build"
[ "$DAML_TARGET" = 2.4 ] || fail "DAML_TARGET is not LF 2.4, the first version with the external call"
[[ $JAVA_MAJOR =~ ^[0-9]+$ ]] || fail "JAVA_MAJOR is not a number"

[ "$(jq .config.chainId "$ROOT/network/genesis.json")" = "$CHAIN_ID" ] || fail "genesis chain id differs from PINS"
[ "$(jq .config.chainId "$ROOT/network/genesis-$TESTNET_CHAIN_ID.json")" = "$TESTNET_CHAIN_ID" ] || fail "The TESTNET_CHAIN_ID genesis has another chain id than PINS says"
[ "$TESTNET_CHAIN_ID" != "$CHAIN_ID" ] || fail "TESTNET_CHAIN_ID is the same as CHAIN_ID"
# The TESTNET_CHAIN_ID genesis is the CHAIN_ID genesis under another chain id: nothing else may differ.
jq -e --slurpfile dev "$ROOT/network/genesis.json" '(.config.chainId = $dev[0].config.chainId) == $dev[0]' "$ROOT/network/genesis-$TESTNET_CHAIN_ID.json" >/dev/null || fail "The TESTNET_CHAIN_ID genesis differs from the default genesis in more than the chain id"
jq -e --arg c "$TESTNET_CHAIN_ID" '.contracts[] | select(.name == "permit2") | .knownRuntimeCodeHashes[$c] | test("^0x[0-9a-f]{64}$")' "$ROOT/network/standard-contracts/contracts.json" >/dev/null || fail "contracts.json has no Permit2 hash for TESTNET_CHAIN_ID"
[ "$(printf '0x%x' "$GAS_CAP")" = "$(jq -r .gasLimit "$ROOT/network/genesis.json")" ] || fail "GAS_CAP differs from the genesis gas limit"
[ "$(jq .config.pragueTime "$ROOT/network/genesis.json")" = "0" ] || fail "Prague is not active from genesis"
[ "$(jq .config.osakaTime "$ROOT/network/genesis.json")" = "0" ] || fail "Osaka is not active from genesis"
[ "$(jq -c .config.blobSchedule.osaka "$ROOT/network/genesis.json")" = "$(jq -c .config.blobSchedule.prague "$ROOT/network/genesis.json")" ] || fail "the osaka blob schedule is not Prague's"

# The gateway: one contract at a fixed address, put into each run's genesis by network/make-state.sh. It is not in
# network/genesis.json (the guest program includes that file whole, so any edit would change the program key).
# A far, unused address: not one of the low addresses Ethereum uses for precompiles and system contracts.
[[ ${GATEWAY_ADDRESS:-} =~ ^0x[0-9a-f]{40}$ ]] || fail "GATEWAY_ADDRESS is missing or is not 40 lowercase hex digits"
[[ $GATEWAY_ADDRESS > 0x0000000000000000000000000000000000ffffff ]] || fail "GATEWAY_ADDRESS is in the range of the precompiles"
[ "$(jq --arg a "$GATEWAY_ADDRESS" '.alloc | has($a)' "$ROOT/network/genesis.json")" = false ] || fail "network/genesis.json holds the gateway: it belongs in each run's genesis, not in this file"
GW=$ROOT/gateway/Gateway.sol
head -n 2 "$GW" | grep -q '^// SPDX-License-Identifier: Apache-2.0$' || fail "gateway/Gateway.sol does not carry the Apache-2.0 licence identifier"
grep -q "pragma solidity $SOLC_VERSION;" "$GW" || fail "gateway/Gateway.sol does not pin solc $SOLC_VERSION"
[[ ${SOLC_IMAGE:-} =~ @sha256:[0-9a-f]{64}$ ]] || fail "SOLC_IMAGE is not pinned by digest"
# The storage layout is part of the contract's interface: the sidecar reads legs[n] at slot 0. These four come first, in this order.
decls=$(awk '/^contract Gateway /{on=1} on && /\/\/ slot [0-9]+/{print}' "$GW")
want=$(printf '%s\n' \
  '    mapping(uint256 => bytes32) public legs; // slot 0: keep it first' \
  '    mapping(bytes32 => bool) public used; // slot 1' \
  '    mapping(address => bool) public wrapped; // slot 2' \
  '    uint256 public withdrawals; // slot 3')
[ "$decls" = "$want" ] || fail "gateway/Gateway.sol's storage is not the four slots in the order the sidecar reads them: $decls"
first=$(awk '/^contract Gateway /{on=1; next} on && /^    [a-z]/{print; exit}' "$GW")
[ "$first" = "$(sed -n 1p <<<"$want")" ] || fail "the first declaration in Gateway is not legs (slot 0): $first"
[[ $(cat "$ROOT/gateway/Gateway.bin-runtime") =~ ^[0-9a-f]{200,}$ ]] || fail "gateway/Gateway.bin-runtime is not runtime code in hex without 0x"
[ "$(( $(wc -c < "$ROOT/gateway/Gateway.bin-runtime") / 2 ))" -le 24576 ] || fail "the gateway's runtime code is over the 24576-byte limit"
# The gateway has no owner, no upgrade and no way to be removed.
! grep -qE 'Ownable|onlyOwner|selfdestruct|delegatecall' "$GW" || fail "gateway/Gateway.sol has an owner modifier, selfdestruct or delegatecall"
# The vault has no owner, no upgrade, no storage and no way to be removed, and its runtime code is checked in.
VAULT_SRC=$ROOT/gateway/Vault.sol
! grep -qE 'Ownable|onlyOwner|selfdestruct|delegatecall' "$VAULT_SRC" || fail "gateway/Vault.sol has an owner modifier, selfdestruct or delegatecall"
[[ $(cat "$ROOT/gateway/Vault.bin-runtime") =~ ^[0-9a-f]{200,}$ ]] || fail "gateway/Vault.bin-runtime is not runtime code in hex without 0x"
# The confirmer trusts the vault by its code hash, so the compiled bytes are checked too: walk the opcodes (skipping the data of PUSH1..PUSH32)
# and fail on SSTORE, CALLCODE, DELEGATECALL or SELFDESTRUCT.
python3 - "$ROOT/gateway/Vault.bin-runtime" <<'PY' || fail "gateway/Vault.bin-runtime has an SSTORE, CALLCODE, DELEGATECALL or SELFDESTRUCT opcode"
import sys
code = bytes.fromhex(open(sys.argv[1]).read().strip())
bad = {0x55: "SSTORE", 0xF2: "CALLCODE", 0xF4: "DELEGATECALL", 0xFF: "SELFDESTRUCT"}
i = 0
while i < len(code):
    op = code[i]
    if op in bad:
        print(f"{bad[op]} at byte {i}", file=sys.stderr)
        sys.exit(1)
    i += 1 + (op - 0x5F if 0x60 <= op <= 0x7F else 0)
PY

# The gateway's test starts reth only through launch.sh and checks the flags with check.sh; nothing else in gateway/ names reth's image.
others=$(grep -rIlE 'RETH_IMAGE|paradigmxyz|reth node' "$ROOT/gateway" 2>/dev/null || true)
[ -z "$others" ] || fail "something in gateway/ starts or names reth's image: $others"
gw_code=$(grep -v '^[[:space:]]*#' "$ROOT/gateway/tests/run.sh" || true)  # the calls, not the header comment that names them
grep -q 'network/reth/launch.sh' <<<"$gw_code" || fail "gateway/tests/run.sh does not start reth through launch.sh"
grep -q 'network/reth/check.sh' <<<"$gw_code" || fail "gateway/tests/run.sh does not check that discovery is off"
grep -q 'network/reth/stop.sh' <<<"$gw_code" || fail "gateway/tests/run.sh does not stop reth through stop.sh"

# The sidecar's fixture capture starts reth only through launch.sh, checks the flags with check.sh and stops it with stop.sh; nothing else in sidecar/ names reth's image or runs it.
CAP=$ROOT/sidecar/tests/capture_fixtures.sh
others=$(grep -rIlE 'RETH_IMAGE|paradigmxyz|reth node' "$ROOT/sidecar" --exclude-dir=target 2>/dev/null || true)
[ -z "$others" ] || fail "something in sidecar/ starts or names reth's image: $others"
cap_code=$(grep -v '^[[:space:]]*#' "$CAP" || true)  # the calls, not the header comment that names them
grep -q 'network/reth/launch.sh' <<<"$cap_code" || fail "sidecar/tests/capture_fixtures.sh does not start reth through launch.sh"
grep -q 'network/reth/check.sh' <<<"$cap_code" || fail "sidecar/tests/capture_fixtures.sh does not check that discovery is off"
grep -q 'network/reth/stop.sh' <<<"$cap_code" || fail "sidecar/tests/capture_fixtures.sh does not stop reth through stop.sh"

# The builder's gas limit ramp test starts reth only through launch.sh, checks the flags with check.sh and stops it with stop.sh.
ramp_code=$(grep -v '^[[:space:]]*#' "$ROOT/builder/tests/real_reth_gas_ramp.sh" || true)  # the calls, not the header comment that names them
grep -q 'network/reth/launch.sh' <<<"$ramp_code" || fail "builder/tests/real_reth_gas_ramp.sh does not start reth through launch.sh"
grep -q 'network/reth/check.sh' <<<"$ramp_code" || fail "builder/tests/real_reth_gas_ramp.sh does not check that discovery is off"
grep -q 'network/reth/stop.sh' <<<"$ramp_code" || fail "builder/tests/real_reth_gas_ramp.sh does not stop reth through stop.sh"

# The genesis funds no account: the chain has no test accounts or keys.
[ "$(jq '[.alloc[] | select((.balance // "0x0") != "0x0")] | length' "$ROOT/network/genesis.json")" = 0 ] || fail "genesis funds an account"
# A rough guard only: it looks for the word "private" and cannot tell a key from other text.
! grep -qi 'private' "$ROOT/network/genesis.json" || fail "genesis mentions a private key"
# Our code is under the Apache License 2.0 (the repository's LICENSE): each of our crates says so, and none points at another licence.
# (guest/ keeps upstream's own licence files; NOTICE lists them.)
for toml in sidecar verifier mpt guest/rules prover/make-input explorer/verify; do
  grep -q '^license = "Apache-2.0"$' "$ROOT/$toml/Cargo.toml" || fail "$toml/Cargo.toml does not say license = \"Apache-2.0\""
  ! grep -q '^license-file *= ' "$ROOT/$toml/Cargo.toml" || fail "$toml/Cargo.toml still points at a licence file"
done
head -n 2 "$ROOT/demo/TKA.sol" | grep -q '^// SPDX-License-Identifier: Apache-2.0$' || fail "demo/TKA.sol does not carry the Apache-2.0 licence identifier"
# LICENSE is the Apache License 2.0 text, unchanged (the SHA-256 of the file the Apache Software Foundation publishes).
if command -v sha256sum >/dev/null; then lic_sha=$(sha256sum "$ROOT/LICENSE" | cut -d' ' -f1); else lic_sha=$(shasum -a 256 "$ROOT/LICENSE" | cut -d' ' -f1); fi
[ "$lic_sha" = cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30 ] || fail "LICENSE is not the Apache License 2.0 text"
# The explorer carries the same licence, and every dependency is pinned to one exact version (the lockfile pins the rest).
[ "$(jq -r .license "$ROOT/explorer/package.json")" = "Apache-2.0" ] || fail "explorer/package.json does not say Apache-2.0"
[ "$(jq .private "$ROOT/explorer/package.json")" = true ] || fail "explorer/package.json is not private"
[ "$(jq '[.dependencies, .devDependencies | to_entries[] | select(.value | test("^[0-9]+\\.[0-9]+\\.[0-9]+$") | not)] | length' "$ROOT/explorer/package.json")" = 0 ] || fail "an explorer dependency is not pinned to one exact version"
# Every workflow job that runs or builds from a pinned image gets it from the pinned-images action first (cache, else pulls with retries).
python3 "$ROOT/tests/ci_images_static.py" || fail "a workflow job uses a pinned image without the pinned-images step"
echo "static checks passed"
