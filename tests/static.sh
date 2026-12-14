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
for k in FORMAL_LEAN_COMMIT FORMAL_AENEAS_COMMIT; do [[ ${!k:-} =~ ^[0-9a-f]{40}$ ]] || fail "$k is missing from PINS or is not a full commit hash"; done
[[ ${FORMAL_LEAN_LINUX_AMD64_SHA256:-} =~ ^[0-9a-f]{64}$ ]] || fail "FORMAL_LEAN_LINUX_AMD64_SHA256 is missing from PINS or is not a SHA-256"
# The translator's pins are in formal/TRANSLATOR (pinned by formal/TRUSTED), not in PINS: PINS must not carry them, so there is one place to read.
grep -qE '^FORMAL_(AENEAS_RELEASE|AENEAS_LINUX_AMD64_SHA256|CHARON_COMMIT|CHARON_RUST_TOOLCHAIN)=' "$ROOT/PINS" && fail "PINS carries a translator pin: it belongs in formal/TRANSLATOR"
tpin() { sed -n "s/^$1=//p" "$ROOT/formal/TRANSLATOR"; }
[ "$(grep -cE '^[A-Z0-9_]+=' "$ROOT/formal/TRANSLATOR")" = 4 ] || fail "formal/TRANSLATOR must hold the four translator pins and no other assignment"
[[ $(tpin FORMAL_CHARON_COMMIT) =~ ^[0-9a-f]{40}$ ]] || fail "FORMAL_CHARON_COMMIT is missing from formal/TRANSLATOR or is not a full commit hash"
[[ $(tpin FORMAL_AENEAS_LINUX_AMD64_SHA256) =~ ^[0-9a-f]{64}$ ]] || fail "FORMAL_AENEAS_LINUX_AMD64_SHA256 is missing from formal/TRANSLATOR or is not a SHA-256"
[[ $(tpin FORMAL_CHARON_RUST_TOOLCHAIN) =~ ^nightly-[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]] || fail "FORMAL_CHARON_RUST_TOOLCHAIN is missing from formal/TRANSLATOR or is not a dated nightly"
# The release of the translator is the nightly of the Aeneas commit formal/lakefile.toml (pinned) requires.
[[ $(tpin FORMAL_AENEAS_RELEASE) =~ ^nightly-[0-9]{4}\.[0-9]{2}\.[0-9]{2}-${FORMAL_AENEAS_COMMIT:0:7}$ ]] || fail "FORMAL_AENEAS_RELEASE in formal/TRANSLATOR is not the nightly of FORMAL_AENEAS_COMMIT"
[ "$(cat "$ROOT/formal/lean-toolchain")" = "leanprover/lean4:v${FORMAL_LEAN_VERSION:-}" ] || fail "formal/lean-toolchain is not FORMAL_LEAN_VERSION"
grep -qF "rev = \"$FORMAL_AENEAS_COMMIT\"" "$ROOT/formal/lakefile.toml" || fail "formal/lakefile.toml does not require Aeneas at FORMAL_AENEAS_COMMIT"
(cd "$ROOT" && sha256sum -c --quiet formal/OstiaMldsa/SOURCE) || fail "guest/mldsa/src/lib.rs changed: translate it again and redo the proof (formal/README.md)"
(cd "$ROOT" && sha256sum -c --quiet formal/OstiaSelect/SOURCE) || fail "sidecar/src/select.rs changed: translate it again and redo the proof (formal/README.md)"
(cd "$ROOT" && sha256sum -c --quiet formal/OstiaFramesProved/SOURCE) || fail "a file of guest/frames-proved/src changed: translate it again and redo the proof (formal/README.md)"
(cd "$ROOT" && sha256sum -c --quiet formal/OstiaFold/SOURCE) || fail "fold/acc/src/lib.rs changed: translate it again and redo the proof (formal/README.md)"
# The fold's two circom templates, which formal/OstiaFold/Spec.lean (the namespace Circom) transcribes: a change to either is a change to what the transcription must say.
(cd "$ROOT" && sha256sum -c --quiet formal/OstiaFold/CIRCOM) || fail "fold/circuits/normalize.circom or aggregate.circom changed: read formal/OstiaFold/Spec.lean (the namespace Circom) against it, then update formal/OstiaFold/CIRCOM (formal/README.md)"
# The crate that holds the proved fold code holds that file and its two pinned manifests and nothing else: no feature, no build script, a fixed edition, literal array lengths, no macro.
[ "$(git -C "$ROOT" ls-files fold/acc | tr '\n' ' ')" = "fold/acc/Cargo.lock fold/acc/Cargo.toml fold/acc/src/lib.rs " ] || fail "fold/acc must hold Cargo.toml, Cargo.lock and src/lib.rs only"
grep -qxF 'build = false' "$ROOT/fold/acc/Cargo.toml" || fail "fold/acc/Cargo.toml must say build = false"
grep -qxF 'edition = "2021"' "$ROOT/fold/acc/Cargo.toml" || fail "fold/acc/Cargo.toml must say edition = \"2021\""
! grep -qE '^\[(features|dependencies|build-dependencies|dev-dependencies|target)' "$ROOT/fold/acc/Cargo.toml" || fail "fold/acc/Cargo.toml must have no features and no dependencies"
! grep -qE 'macro_rules|;[[:space:]]*[A-Za-z_][A-Za-z0-9_:]*[[:space:]]*\]|::<[A-Za-z_]' "$ROOT/fold/acc/src/lib.rs" || fail "fold/acc/src/lib.rs holds a macro, an array length that is not a literal or a generic argument written out: the proved crate has literal lengths only"
# The files Lake reads are the ones in formal/FILES and no others (no lakefile.lean, no .lake, no symbolic link), and the test of that check refuses each way round it.
"$ROOT/formal/guard.sh" tracked
"$ROOT/formal/tests/guard.sh"
# What a reviewer reads, and what decides the verdict of `lake comparator`, is pinned by SHA-256, so a change to any of it is a visible change to formal/TRUSTED:
# the toolchain, the Lake configuration and manifest, the comparator's configuration, the list of files, the scripts and the workflow that decide the verdict
# and test the checker, the samples of that test, the specs, the models of what the proofs do not cover, and the pinned statements.
(cd "$ROOT" && sha256sum -c --quiet formal/TRUSTED) || fail "a trusted file in formal/ changed: the reviewer must read it again, then update formal/TRUSTED (formal/README.md)"
trusted="formal/lean-toolchain formal/lakefile.toml formal/lake-manifest.json formal/comparator.json formal/Challenge.lean formal/FILES"
trusted="$trusted formal/TRANSLATOR formal/guard.sh formal/check.sh formal/translate.sh formal/sandbox.sh formal/config-scan.py formal/CONFIG formal/tests/guard.sh formal/tests/attacks.sh formal/tests/sandbox.sh .github/workflows/formal.yml"
trusted="$trusted formal/select-crate/Cargo.toml formal/select-crate/Cargo.lock formal/select-crate/src/lib.rs guest/mldsa/Cargo.toml guest/mldsa/Cargo.lock guest/frames-proved/Cargo.toml guest/frames-proved/Cargo.lock fold/acc/Cargo.toml fold/acc/Cargo.lock"
trusted="$trusted $(git -C "$ROOT" ls-files formal/tests/attacks | LC_ALL=C sort | tr '\n' ' ')"
trusted="$trusted formal/OstiaMldsa/Spec.lean formal/OstiaMldsa/TypesExternal.lean formal/OstiaMldsa/FunsExternal.lean formal/OstiaMldsa/Challenge.lean"
trusted="$trusted formal/OstiaSelect/Spec.lean formal/OstiaSelect/FunsExternal.lean formal/OstiaSelect/Challenge.lean"
trusted="$trusted formal/OstiaFold/Spec.lean formal/OstiaFold/FunsExternal.lean formal/OstiaFold/Challenge.lean"
trusted="$trusted formal/OstiaFramesProved/Spec.lean formal/OstiaFramesProved/Model.lean formal/OstiaFramesProved/FunsExternal.lean formal/OstiaFramesProved/Challenge.lean"
trusted="$trusted formal/OstiaValidator/Spec.lean formal/OstiaValidator/Challenge.lean formal/OstiaChain/Spec.lean formal/OstiaChain/Challenge.lean"
[ "$(sed 's/^[0-9a-f]*  //' "$ROOT/formal/TRUSTED" | tr '\n' ' ' | tr -s ' ')" = "$(echo "$trusted " | tr -s ' ')" ] || fail "formal/TRUSTED must list exactly: $trusted"
# comparator.json judges Solution against Challenge, names every theorem the two challenge files state and no other, and permits Lean's three standard axioms only.
[ "$(jq -c '[.challenge_module, .solution_module, .permitted_axioms, (keys | sort)]' "$ROOT/formal/comparator.json")" \
  = '["Challenge","Solution",["propext","Classical.choice","Quot.sound"],["challenge_module","permitted_axioms","solution_module","theorem_names"]]' ] \
  || fail "formal/comparator.json must judge Solution against Challenge, permit propext, Classical.choice and Quot.sound only, and set nothing else"
challenge_theorems() { awk '/^namespace /{ns=$2} /^end /{ns=""} /^theorem /{print ns "." $2}' "$@" | sort; }
[ "$(challenge_theorems "$ROOT"/formal/OstiaMldsa/Challenge.lean "$ROOT"/formal/OstiaSelect/Challenge.lean "$ROOT"/formal/OstiaValidator/Challenge.lean "$ROOT"/formal/OstiaChain/Challenge.lean "$ROOT"/formal/OstiaFramesProved/Challenge.lean "$ROOT"/formal/OstiaFold/Challenge.lean)" = "$(jq -r '.theorem_names[]' "$ROOT/formal/comparator.json" | sort)" ] \
  || fail "formal/comparator.json must name exactly the theorems of the six formal/*/Challenge.lean files"
[ "$(grep -E '^(public |private )?import ' "$ROOT/formal/Challenge.lean")" = "$(printf 'import OstiaMldsa.Challenge\nimport OstiaSelect.Challenge\nimport OstiaValidator.Challenge\nimport OstiaChain.Challenge\nimport OstiaFramesProved.Challenge\nimport OstiaFold.Challenge')" ] || fail "formal/Challenge.lean must import the six challenge files only"
for t in OstiaMldsa OstiaSelect OstiaValidator OstiaChain OstiaFramesProved OstiaFold; do
  [ "$(grep -E '^(public |private )?import ' "$ROOT/formal/$t/Challenge.lean")" = "import $t.Spec" ] || fail "formal/$t/Challenge.lean must import its Spec.lean only"
done
# The vector file that formal/OstiaFold/Vectors.lean writes and fold/tests/lean_vectors.rs replays against the code.
[[ ${FOLD_LEAN_VECTORS_SHA256:-} =~ ^[0-9a-f]{64}$ ]] || fail "FOLD_LEAN_VECTORS_SHA256 is missing from PINS or is not a SHA-256"
[ "$(sha256sum "$ROOT/fold/vectors/acc-lean.json" | cut -d' ' -f1)" = "$FOLD_LEAN_VECTORS_SHA256" ] || fail "fold/vectors/acc-lean.json is not the pinned FOLD_LEAN_VECTORS_SHA256: make it again with formal/OstiaFold/Vectors.lean (formal/README.md)"
# The two vector files that the node and the guest adapters replay: each is the file PINS records.
for pair in MLDSA_VECTORS_SHA256:mldsa.json MLDSA_PRICES_VECTORS_SHA256:mldsa-prices.json MLDSA_EDGES_SHA256:mldsa-edges.json; do
  var=${pair%%:*}; f=$ROOT/guest/mldsa/vectors/${pair##*:}
  [[ ${!var:-} =~ ^[0-9a-f]{64}$ ]] || fail "$var is missing from PINS or is not a SHA-256"
  [ "$(sha256sum "$f" | cut -d' ' -f1)" = "${!var}" ] || fail "guest/mldsa/vectors/${pair##*:} is not the file PINS records ($var)"
done
[[ ${FRAMES_MODEL_VECTORS_SHA256:-} =~ ^[0-9a-f]{64}$ ]] || fail "FRAMES_MODEL_VECTORS_SHA256 is missing from PINS or is not a SHA-256"
[ "$(sha256sum "$ROOT/guest/frames/vectors/frames-model.json" | cut -d' ' -f1)" = "$FRAMES_MODEL_VECTORS_SHA256" ] || fail "guest/frames/vectors/frames-model.json is not the pinned FRAMES_MODEL_VECTORS_SHA256: make it again with formal/OstiaFramesProved/Vectors.lean (formal/README.md)"
(cd "$ROOT" && sha256sum -c --quiet formal/OstiaValidator/SOURCE) || fail "accounts/src/PqValidator.sol changed: read the model again, and redo the proof and the vectors (formal/README.md)"
[[ ${VALIDATOR_AUTHORITY_VECTORS_SHA256:-} =~ ^[0-9a-f]{64}$ ]] || fail "VALIDATOR_AUTHORITY_VECTORS_SHA256 is missing from PINS or is not a SHA-256"
[ "$(sha256sum "$ROOT/accounts/test/vectors/validator-authority.json" | cut -d' ' -f1)" = "$VALIDATOR_AUTHORITY_VECTORS_SHA256" ] || fail "accounts/test/vectors/validator-authority.json is not the pinned VALIDATOR_AUTHORITY_VECTORS_SHA256 (formal/OstiaValidator/Vectors.lean writes it)"
# The model of the Daml chain's hash chain (formal/OstiaChain, not translated from code) writes daml/vectors/zk-chain-v1.json, and the Daml test holds the same traces as data
# (daml/test/src/Zk/ChainModelVectors.daml, which names the file's SHA-256); each is the one PINS records.
[[ ${ZK_CHAIN_VECTORS_SHA256:-} =~ ^[0-9a-f]{64}$ ]] || fail "ZK_CHAIN_VECTORS_SHA256 is missing from PINS or is not a SHA-256"
[ "$(sha256sum "$ROOT/daml/vectors/zk-chain-v1.json" | cut -d' ' -f1)" = "$ZK_CHAIN_VECTORS_SHA256" ] || fail "daml/vectors/zk-chain-v1.json is not the pinned ZK_CHAIN_VECTORS_SHA256: make it again with formal/OstiaChain/Vectors.lean (formal/README.md)"
grep -qxF "vectorsSha256 = \"$ZK_CHAIN_VECTORS_SHA256\"" "$ROOT/daml/test/src/Zk/ChainModelVectors.daml" || fail "daml/test/src/Zk/ChainModelVectors.daml is not made from the pinned daml/vectors/zk-chain-v1.json"
# The model reads these lines of daml/src/Zk/Chain.daml, and what they say is pinned (ZK_CHAIN_SOURCE_SHA256), so a change to what one of them does needs the model looked at:
# the chain's creation, the tag, the seed and the link, the ratchet and the proof hash checks, the hash chain block of `Advance` and the records it makes, `SetChangeDelay` and its
# accept, the window lines of `Checkpoint`, `AddFoldKey` and its accept, and `withLog` with its callers. A block runs from the first line that begins with START through the next
# that begins with END (the indentation is part of START and END). The count checks keep a new place that makes a `ZkChain` or sets `hashChain` from going unnoticed.
chain_lines() {
  local out
  out=$(START="$1" END_LINE="$2" awk 'index($0, ENVIRON["START"]) == 1 && !done { p = 1 } p { print } p && index($0, ENVIRON["END_LINE"]) == 1 { p = 0; done = 1 } END { if (p) exit 3 }' "$ROOT/daml/src/Zk/Chain.daml") \
    || fail "daml/src/Zk/Chain.daml has no block that ends with: $2"
  [ -n "$out" ] || fail "daml/src/Zk/Chain.daml has no block that starts with: $1"
  printf '%s\n' "$out"
}
chain_model_lines() {
  chain_lines '        create ZkChain with' '          contracts = None; twins = None; pins = None; hashChain = None; seats = None; ..'
  chain_lines 'hashChainTag : Text' 'chainLink previous blockHash = T.sha256 (previous <> blockHash)'
  chain_lines '        -- The ratchet: a chain whose hash chain is set' '          assertMsg "a block that carries its proof'"'"'s hash carries no proofHex" (proofHex == "")'
  chain_lines '        newHashChain <- case (hashChain, proofSha256) of' '                pure (Some (chainLink seed b.blockHash))'
  chain_lines '        record <- create BlockRecord with' '        next <- create this with headNumber = b.number; headHash = b.blockHash; headStateRoot = b.stateRoot; withdrawn = tallies; hashChain = newHashChain'
  chain_lines '    choice SetChangeDelay : ContractId ZkChain' '        create this with changeDelay = newDelay'
  chain_lines '        exercise chain SetChangeDelay with newDelay; log' '        exercise chain SetChangeDelay with newDelay; log'
  chain_lines '        assertMsg "a checkpoint holds at least 2 blocks" (count >= 2)' '        assertMsg "every hash of the window must be 64 lowercase hex digits" (all (hexOfLength 64) hashes)'
  chain_lines '        let firstBlock = lastNumber + 1' '        let lastBlock = lastNumber + count'
  chain_lines '        r <- fetch lastRecord' '        assertMsg "the window'"'"'s hashes are not the ones the chain committed" (r.hashChain == Some end)'
  chain_lines '        next <- create this with lastNumber = lastBlock; lastHashChain = end' '        next <- create this with lastNumber = lastBlock; lastHashChain = end'
  chain_lines '    choice AddFoldKey : ContractId CheckpointLog' '        create this with foldKeys = filter (\k -> k.fromBlock < entry.fromBlock) foldKeys ++ [entry]'
  chain_lines '        exercise log AddFoldKey with entry' '        exercise log AddFoldKey with entry'
  chain_lines 'withLog : ZkChain' 'setLogDelay chain log delay = withLog chain log (\lg -> lg with changeDelay = delay)'
}
[[ ${ZK_CHAIN_SOURCE_SHA256:-} =~ ^[0-9a-f]{64}$ ]] || fail "ZK_CHAIN_SOURCE_SHA256 is missing from PINS or is not a SHA-256"
[ "$(chain_model_lines | sha256sum | cut -d' ' -f1)" = "$ZK_CHAIN_SOURCE_SHA256" ] || fail "a line of daml/src/Zk/Chain.daml that formal/OstiaChain/Spec.lean models changed: check the model, the vectors and the proofs against the change, then set ZK_CHAIN_SOURCE_SHA256 in PINS to the SHA-256 of 'chain_model_lines' (formal/README.md)"
[ "$(grep -cE 'hashChain[[:space:]]*=([^=]|$)' "$ROOT/daml/src/Zk/Chain.daml")" = 3 ] && [ "$(grep -cE 'ZkChain[[:space:]]+with' "$ROOT/daml/src/Zk/Chain.daml")" = 1 ] || fail "a new line of daml/src/Zk/Chain.daml makes a ZkChain or sets hashChain: check formal/OstiaChain/Spec.lean against the change (formal/README.md)"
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
# The node's test stage runs the integration tests too: it copies node/tests, and the step fails unless every tests/*.rs ran (a stage that copies only src runs the library's tests alone and passes).
test_stage=$(awk '/^FROM build AS test$/ {t=1; next} /^FROM / {t=0} t' "$ROOT/node/Dockerfile")
grep -qE '^COPY node/tests (\./)?tests/?$' <<<"$test_stage" || fail "the test stage of node/Dockerfile does not copy node/tests"
grep -q 'Running tests/' <<<"$test_stage" || fail "the test stage of node/Dockerfile does not require every integration test binary to have run"
grep -q 'pipefail' <<<"$test_stage" || fail "the test stage of node/Dockerfile does not fail when cargo test fails (no pipefail)"
# Every file outside node/ that the node's tests read is in the test stage's context (node/Dockerfile.dockerignore) and copied into the stage, and a change to it runs the node's tests (the paths of
# node.yml): the include_str!("../../...") files, the driver's `config` command the corpus test runs, and what the driver imports. The core crates guest/mldsa, guest/slhdsa and guest/frames are copied whole.
need="tests/frames/differential/diff.py builder/precheck.py $(grep -ho 'include_str!("\.\./\.\./[^"]*")' "$ROOT"/node/tests/*.rs | sed -E 's|include_str!\("\.\./\.\./(.*)"\)|\1|' | grep -vE '^guest/(mldsa|slhdsa|frames)/' | sort -u | tr '\n' ' ')"
for f in $need; do
  [ -f "$ROOT/$f" ] || fail "the node's tests read $f, which is not in the repository"
  grep -qxF "!$f" "$ROOT/node/Dockerfile.dockerignore" || fail "node/Dockerfile.dockerignore does not let $f into the build context, and the node's tests read it"
  grep -qF "$f" <<<"$test_stage" || fail "the test stage of node/Dockerfile does not copy $f, and the node's tests read it"
  [ "$(grep -cF "\"$f\"" "$ROOT/.github/workflows/node.yml")" = 2 ] || fail ".github/workflows/node.yml does not list $f in the paths of both triggers, and the node's tests read it"
done
# release_fields.rs runs the genesis fields tool on the chain's genesis (both read from ../network): they are in the context, copied into the stage, and a change to either runs the node's tests.
for f in network/mldsa-fields.py network/genesis.json; do
  grep -qxF "!$f" "$ROOT/node/Dockerfile.dockerignore" || fail "node/Dockerfile.dockerignore does not let $f into the build context, and node/tests/release_fields.rs reads it"
  grep -qF "$f" <<<"$test_stage" || fail "the test stage of node/Dockerfile does not copy $f, and node/tests/release_fields.rs reads it"
  [ "$(grep -cF "\"$f\"" "$ROOT/.github/workflows/node.yml")" = 2 ] || fail ".github/workflows/node.yml does not list $f in the paths of both triggers, and node/tests/release_fields.rs reads it"
done
# The node's chain test starts the node only through network/reth/launch.sh (peer discovery off, no peers) and checks every start with network/reth/check.sh: no Docker run of its own, no reth command line of its own.
! grep -nE 'docker (run|create)|reth node|--bootnodes|--trusted-peers|--max-peers' "$ROOT/node/tests/chain.sh" "$ROOT/node/tests/with-image.sh" || fail "node/tests starts a node or a container itself: it must go through network/reth/launch.sh"
grep -q 'repo/network/reth/launch\.sh' "$ROOT/node/tests/chain.sh" || fail "node/tests/chain.sh does not start the node through launch.sh"
grep -q 'repo/network/reth/check\.sh' "$ROOT/node/tests/chain.sh" || fail "node/tests/chain.sh does not check each start with check.sh"
# The binary's other commands run in a container that is not a node: no network, no published port (node/tests/offline.sh), and the chain test runs `re-execute` through it.
grep -q -- '--network none' "$ROOT/node/tests/offline.sh" || fail "node/tests/offline.sh does not run its container with --network none"
! grep -nE -- '(^|[[:space:]])(-p|-P|--publish|--publish-all|--network[ =]host|--net[ =]host)([[:space:]]|$)' "$ROOT/node/tests/offline.sh" || fail "node/tests/offline.sh publishes a port or shares the host network"
grep -q 'offline\.sh' "$ROOT/node/tests/chain.sh" || fail "node/tests/chain.sh does not run the binary's other commands (re-execute) through offline.sh"
# Every workflow job that runs or builds from a pinned image gets it from the pinned-images action first (cache, else pulls with retries).
python3 "$ROOT/tests/ci_images_static.py" || fail "a workflow job uses a pinned image without the pinned-images step"
# A new push cancels the run before it; a draft runs the fast checks, and ready_for_review runs the gated jobs again; the nightlies stay off ordinary pushes; formal.yml covers what the proofs pin.
python3 "$ROOT/tests/ci_triggers_static.py" || fail "the triggers of a workflow are wrong (tests/ci_triggers_static.py)"
python3 "$ROOT/tests/mldsa_worst/test_tail.py" >/dev/null 2>&1 || fail "the ML-DSA tail allowance or the prices made from it changed: run tests/mldsa_worst/test_tail.py (tests/mldsa_worst/README.md)"
python3 "$ROOT/tests/slhdsa_cost/fit.py" --self-test >/dev/null || fail "tests/slhdsa_cost/fit.py fails its worked example"
python3 "$ROOT/tests/slhdsa_cost/fit.py" --check >/dev/null || fail "tests/slhdsa_cost/data/fit.json is not what data/runs.csv gives: run tests/slhdsa_cost/fit.py"
# The protocol verifiers are rows of one table (guest/frames/src/claims.rs). Only that file calls the precompile crates' serves, gas and run (by path or through an import), and the node
# and the guest ask `protocol_verifier` per address and keep no list of addresses.
! grep -nE 'ostia_(mldsa|slhdsa)::(\{[^}]*\b)?(serves|gas|run)\b' "$ROOT"/guest/frames/src/*.rs | grep -v '/claims\.rs:' | grep -vE ':[0-9]+:[[:space:]]*//' || fail "a file of guest/frames/src other than claims.rs calls ostia_mldsa or ostia_slhdsa serves, gas or run: the three precompile_* functions of claims.rs are the one place"
! grep -nE 'KEY_LEN_|PROOF_LEN_' "$ROOT/node/src/exec/claims.rs" || fail "node/src/exec/claims.rs holds a length of its own: it takes them from the row's scheme"
! grep -rnE 'MLDSA65_VERIFIER|MLDSA87_VERIFIER|\bVERIFIERS\b' "$ROOT/node/src" "$ROOT/guest/crates/clients/reth/guest/src" || fail "the node or the guest lists the verifier addresses: they ask protocol_verifier"
# The verifier-path measurement is made by patching a copy of guest/keccak-route: its script must find every line it replaces.
vp=$(mktemp -d)
cp -R "$ROOT/guest/keccak-route/." "$vp/"
python3 "$ROOT/tests/mldsa_worst/verifier_path/patch_guest.py" "$vp" || { rm -rf "$vp"; fail "tests/mldsa_worst/verifier_path/patch_guest.py finds nothing to replace in guest/keccak-route"; }
rm -rf "$vp"
echo "static checks passed"
