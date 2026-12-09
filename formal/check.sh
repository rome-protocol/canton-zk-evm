#!/usr/bin/env bash
# The check of formal/, in two parts that CI runs in two jobs, each on a fresh machine (.github/workflows/formal.yml). Both start the same way, before
# anything is installed and before the first Lake call: guard.sh requires formal/ to hold the files of formal/FILES and nothing else (no lakefile.lean, no
# .lake, no symbolic link, no .cargo/config.toml, translations that name the proved source), then TRUSTED, the SOURCE files and the CIRCOM file are checked, then the pinned
# tools are installed.
#   formal/check.sh proof    translates guest/mldsa, sidecar/src/select.rs and fold/acc/src/lib.rs again (formal/translate.sh: formal/config-scan.py refuses code in the three proved files that means
#                            something else in a build configuration other than the one translated, then a fresh copy of each crate made of its pinned files only, the
#                            locked packages fetched, then Charon and Aeneas each in a sandbox of its own, because cargo runs the build scripts and procedural macros
#                            of the crate's dependencies) and requires the committed translations (Types.lean and Funs.lean of the three targets) byte for byte, so that
#                            what the build of Challenge compiles is the translation of the pinned Rust; then fetches
#                            Mathlib's build cache and judges the proofs with `lake comparator` (comparator.json: every theorem of Challenge.lean is proven
#                            in Solution.lean (the five targets: the ML-DSA core, the key choice, the validator model, the Daml chain model, the fold) with the same statement as a kernel term, on no axiom but propext, Classical.choice and Quot.sound, and accepted
#                            by Lean's kernel and the five other checkers the release bundles: --paranoid). Nothing of Proofs.lean is built or loaded
#                            before that verdict, and then only inside the comparator's sandbox. After it: runs the checkers' tests (tests/guard.sh,
#                            tests/attacks.sh, tests/sandbox.sh). Needs bwrap (bubblewrap) on PATH or in COMPARATOR_BWRAP, with user namespaces allowed.
#   formal/check.sh vectors  builds the five specs (no proof), checks guest/mldsa/vectors/mldsa.json against the spec and writes
#                            guest/mldsa/vectors/mldsa-edges.json, sidecar/vectors/select.json, accounts/test/vectors/validator-authority.json,
#                            daml/vectors/zk-chain-v1.json, daml/test/src/Zk/ChainModelVectors.daml guest/frames/vectors/frames-model.json and fold/vectors/acc-lean.json again, which must be the committed ones, and checks
#                            daml/vectors/hash-chain-v1.json against the chain model. It builds and runs files outside TRUSTED (the translation, Vectors.lean)
#                            and gives no verdict on the proofs.
# This script, guard.sh, translate.sh, sandbox.sh, config-scan.py, CONFIG, TRANSLATOR, the crate files of the translation, tests/attacks.sh, tests/guard.sh, tests/sandbox.sh and
# formal.yml decide the verdict, and TRUSTED pins them: a change to any of them is a visible change to TRUSTED. FORMAL_CLEAN=1 removes formal/.lake and formal/select-crate/target (output of an earlier run) before the guard.
# Linux x86_64; needs curl, zstd, git and rustup. FORMAL_TOOLS sets where the tools go (default ~/.cache/ostia-formal).
# FORMAL_MIRROR (optional) names a mirror of the two archives, see fetch below.
set -euo pipefail
PART=${1:-}
case $PART in proof | vectors) ;; *) echo "usage: formal/check.sh proof|vectors" >&2; exit 64 ;; esac
ROOT=$(cd "$(dirname "$0")/.." && pwd)
# Before anything else, and before the first Lake call: Lake reads a lakefile.lean in place of the pinned lakefile.toml and trusts build output under
# formal/.lake, and neither is pinned. formal/guard.sh requires the files of formal/FILES and nothing else (formal/README.md).
if [ "${FORMAL_CLEAN:-}" = 1 ]; then rm -rf "$ROOT/formal/.lake" "$ROOT/formal/select-crate/target" "$ROOT/guest/frames-proved/target"; fi
"$ROOT/formal/guard.sh" clean
pin() { sed -n "s/^$1=//p" "$ROOT/PINS"; }
# The translator's pins (the Aeneas release, the SHA-256 of its bundle, the Charon commit and the Rust nightly Charon runs on) are in formal/TRANSLATOR, which TRUSTED pins:
# PINS is not pinned, so a change of those lines there would change which tool makes the translation without a visible change to TRUSTED.
tpin() { sed -n "s/^$1=//p" "$ROOT/formal/TRANSLATOR"; }
# TRUSTED and the SOURCE files first: the files below that run code of this repository, and the files they read, must be the pinned ones before anything is installed
# or fetched. A change to a trusted file is a visible change to TRUSTED, which the reviewer reads (formal/README.md).
(
  cd "$ROOT"
  sha256sum -c --quiet formal/TRUSTED || { echo "FAIL: a trusted file changed: read it, then update formal/TRUSTED (formal/README.md)" >&2; exit 1; }
  sha256sum -c --quiet formal/OstiaMldsa/SOURCE || { echo "FAIL: guest/mldsa/src/lib.rs is not the source the proof is about (formal/OstiaMldsa/SOURCE)" >&2; exit 1; }
  sha256sum -c --quiet formal/OstiaSelect/SOURCE || { echo "FAIL: sidecar/src/select.rs is not the source the proof is about (formal/OstiaSelect/SOURCE)" >&2; exit 1; }
  sha256sum -c --quiet formal/OstiaFramesProved/SOURCE || { echo "FAIL: a file of guest/frames-proved/src is not the source the proof is about (formal/OstiaFramesProved/SOURCE)" >&2; exit 1; }
  sha256sum -c --quiet formal/OstiaFold/SOURCE || { echo "FAIL: fold/acc/src/lib.rs is not the source the proof is about (formal/OstiaFold/SOURCE)" >&2; exit 1; }
  sha256sum -c --quiet formal/OstiaFold/CIRCOM || { echo "FAIL: fold/circuits/normalize.circom or aggregate.circom is not what formal/OstiaFold/Spec.lean (the namespace Circom) transcribes (formal/OstiaFold/CIRCOM)" >&2; exit 1; }
  sha256sum -c --quiet formal/OstiaValidator/SOURCE || { echo "FAIL: accounts/src/PqValidator.sol is not the file the model was written from (formal/OstiaValidator/SOURCE)" >&2; exit 1; }
)
UA='Rome Protocol rome@romeprotocol.com'
TOOLS=${FORMAL_TOOLS:-$HOME/.cache/ostia-formal}
mkdir -p "$TOOLS"
# FORMAL_MIRROR (optional) is a base URL that holds the same archives under their upstream file names (the last part of the GitHub URL, e.g.
# $FORMAL_MIRROR/aeneas-linux-x86_64.tar.gz), such as a release of this repository: an asset name cannot hold a "/" (formal/README.md, "Mirror"). It is tried
# first; a file that is not the pinned one, or a missing one, is dropped and the GitHub URL is used. The SHA-256 below is the check either way, so a mirror needs no trust.
fetch() { # url sha256 file
  if [ ! -f "$3" ] && [ -n "${FORMAL_MIRROR:-}" ]; then
    if curl -fsSL -A "$UA" -o "$3.part" "${FORMAL_MIRROR%/}/${1##*/}" && echo "$2  $3.part" | sha256sum -c --quiet -; then mv "$3.part" "$3"
    else rm -f "$3.part"; echo "note: the mirror has no pinned $(basename "$3"): using GitHub" >&2; fi
  fi
  if [ ! -f "$3" ]; then curl -fsSL -A "$UA" -o "$3.part" "$1"; mv "$3.part" "$3"; fi
  echo "$2  $3" | sha256sum -c --quiet - || { rm -f "$3"; echo "FAIL: $3 is not the pinned file" >&2; exit 1; }
}
LEAN=$(pin FORMAL_LEAN_VERSION); AREL=$(tpin FORMAL_AENEAS_RELEASE)
[ "$(cat "$ROOT/formal/lean-toolchain")" = "leanprover/lean4:v$LEAN" ] || { echo "FAIL: formal/lean-toolchain is not Lean $LEAN" >&2; exit 1; }
grep -q "rev = \"$(pin FORMAL_AENEAS_COMMIT)\"" "$ROOT/formal/lakefile.toml" || { echo "FAIL: formal/lakefile.toml is not on FORMAL_AENEAS_COMMIT" >&2; exit 1; }
# The Aeneas release that makes the translation is the nightly of the commit formal/lakefile.toml (pinned) requires: its tag ends in the first 7 characters of that commit.
[ "${AREL##*-}" = "$(pin FORMAL_AENEAS_COMMIT | cut -c1-7)" ] || { echo "FAIL: FORMAL_AENEAS_RELEASE ($AREL) is not the release of FORMAL_AENEAS_COMMIT" >&2; exit 1; }
if [ ! -x "$TOOLS/lean-$LEAN/bin/lake" ]; then
  fetch "https://github.com/leanprover/lean4/releases/download/v$LEAN/lean-$LEAN-linux.tar.zst" "$(pin FORMAL_LEAN_LINUX_AMD64_SHA256)" "$TOOLS/lean.tar.zst"
  mkdir -p "$TOOLS/lean-$LEAN" && tar --zstd -xf "$TOOLS/lean.tar.zst" -C "$TOOLS/lean-$LEAN" --strip-components=1 && rm "$TOOLS/lean.tar.zst"
fi
export PATH=$TOOLS/lean-$LEAN/bin:$PATH
# The checker is `lake comparator` of this Lean release, with its exporter (leanexport) and kernel checker (leanchecker): the commit is pinned too.
grep -q "commit $(pin FORMAL_LEAN_COMMIT)" <(lean --version) || { echo "FAIL: the installed Lean is not FORMAL_LEAN_COMMIT: $(lean --version)" >&2; exit 1; }

cd "$ROOT/formal"
if [ "$PART" = proof ]; then
  echo "== translate guest/frames-proved, guest/mldsa, sidecar/src/select.rs and fold/acc/src/lib.rs again (the packages fetched, then Charon and Aeneas in a sandbox), and require the committed translations (before any build)"
  AREL_DIR=$TOOLS/aeneas-$AREL
  if [ ! -x "$AREL_DIR/aeneas" ]; then
    fetch "https://github.com/AeneasVerif/aeneas/releases/download/$AREL/aeneas-linux-x86_64.tar.gz" "$(tpin FORMAL_AENEAS_LINUX_AMD64_SHA256)" "$TOOLS/aeneas.tar.gz"
    mkdir -p "$AREL_DIR" && tar -xzf "$TOOLS/aeneas.tar.gz" -C "$AREL_DIR" && rm "$TOOLS/aeneas.tar.gz"
  fi
  grep -q "^$(tpin FORMAL_CHARON_COMMIT)\$" <("$AREL_DIR/charon" version | sed -n 's/.*(\([0-9a-f]*\)).*/\1/p') || { echo "FAIL: the bundled Charon is not FORMAL_CHARON_COMMIT" >&2; exit 1; }
  TC=$(sed -n 's/^channel *= *"\(.*\)"/\1/p' "$AREL_DIR/rust-toolchain")
  [ "$TC" = "$(tpin FORMAL_CHARON_RUST_TOOLCHAIN)" ] || { echo "FAIL: Charon wants $TC, formal/TRANSLATOR says $(tpin FORMAL_CHARON_RUST_TOOLCHAIN)" >&2; exit 1; }
  rustup toolchain install "$TC" --profile minimal -c rustc-dev,llvm-tools,rust-src >/dev/null
  # The translation is made in a folder of its own and only compared: nothing it makes is copied into formal/, and nothing of what it ran is trusted.
  FRESH=$(mktemp -d)
  ./translate.sh "$AREL_DIR" "$FRESH"
  for t in OstiaMldsa OstiaSelect OstiaFramesProved OstiaFold; do
    for f in Types Funs; do
      { [ -f "$FRESH/$t/$f.lean" ] && [ ! -L "$FRESH/$t/$f.lean" ]; } || { echo "FAIL: the translation made no regular file $t/$f.lean" >&2; exit 1; }
      diff -u "$t/$f.lean" "$FRESH/$t/$f.lean" || { echo "FAIL: the committed $t/$f.lean is not what the pinned tools make" >&2; exit 1; }
    done
  done
  rm -rf "$FRESH"
fi
[ ! -e .lake ] || { echo "FAIL: formal/.lake exists before the first Lake call" >&2; exit 1; }
echo "== fetch Mathlib's build cache"
lake exe cache get

if [ "$PART" = vectors ]; then
  echo "== build the six specs (no proof)"
  lake build OstiaMldsa.Spec OstiaSelect.Spec OstiaValidator.Spec OstiaChain.Spec OstiaFramesProved.Spec OstiaFold.Spec
  echo "== vectors"
  lake env lean --run OstiaMldsa/Vectors.lean check "$ROOT/guest/mldsa/vectors/mldsa.json"
  lake env lean --run OstiaMldsa/Vectors.lean edges | cmp - "$ROOT/guest/mldsa/vectors/mldsa-edges.json" || { echo "FAIL: vectors/mldsa-edges.json is not what the spec makes" >&2; exit 1; }
  lake env lean --run OstiaSelect/Vectors.lean | cmp - "$ROOT/sidecar/vectors/select.json" || { echo "FAIL: sidecar/vectors/select.json is not what the spec makes" >&2; exit 1; }
  lake env lean --run OstiaFramesProved/Vectors.lean | cmp - "$ROOT/guest/frames/vectors/frames-model.json" || { echo "FAIL: guest/frames/vectors/frames-model.json is not what the model of the frame rules makes" >&2; exit 1; }
  lake env lean --run OstiaValidator/Vectors.lean | cmp - "$ROOT/accounts/test/vectors/validator-authority.json" || { echo "FAIL: accounts/test/vectors/validator-authority.json is not what the model makes" >&2; exit 1; }
  lake env lean --run OstiaChain/Vectors.lean json | cmp - "$ROOT/daml/vectors/zk-chain-v1.json" || { echo "FAIL: daml/vectors/zk-chain-v1.json is not what the model makes" >&2; exit 1; }
  lake env lean --run OstiaFold/Vectors.lean | cmp - "$ROOT/fold/vectors/acc-lean.json" || { echo "FAIL: fold/vectors/acc-lean.json is not what the spec and the transcription of the circuit make" >&2; exit 1; }
  lake env lean --run OstiaChain/Vectors.lean daml | cmp - "$ROOT/daml/test/src/Zk/ChainModelVectors.daml" || { echo "FAIL: daml/test/src/Zk/ChainModelVectors.daml is not what the model makes" >&2; exit 1; }
  lake env lean --run OstiaChain/Vectors.lean check "$ROOT/daml/vectors/hash-chain-v1.json"
  echo "formal: the vector files are what the specs and models make"
  exit 0
fi

# The verdict: the build of Challenge, then of Solution (both Proofs.lean), each in the sandbox, and the comparison of the two exports outside it.
# Before this point the only files built are the pinned ones and the translations (Types.lean and Funs.lean, which the step above required to be what the
# pinned tools make of the pinned Rust, made in a sandbox); no Proofs.lean is built or loaded.
echo "== lake comparator: the proofs against the pinned statements (comparator.json), replayed by every kernel the release bundles"
lake comparator --paranoid --config comparator.json
echo "== the guard's test: every attack on the files Lake reads is refused before the first Lake call"
tests/guard.sh
echo "== the checker's test: every sample in tests/attacks/ is rejected"
tests/attacks.sh
echo "== the sandbox's test: no file a pull request controls reaches cargo, and the sandboxes of Charon and Aeneas refuse what a program in them tries"
tests/sandbox.sh "$AREL_DIR"
echo "formal: all checks passed"
