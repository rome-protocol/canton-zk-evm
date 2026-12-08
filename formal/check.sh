#!/usr/bin/env bash
# The whole check of formal/: installs the pinned tools, translates guest/mldsa and sidecar/src/select.rs again and requires the
# committed translations byte for byte, builds every proof, requires the axiom lists in OstiaMldsa/axioms.txt and
# OstiaSelect/axioms.txt, OstiaValidator/axioms.txt and OstiaChain/axioms.txt, checks guest/mldsa/vectors/mldsa.json against the spec and writes
# guest/mldsa/vectors/mldsa-edges.json, sidecar/vectors/select.json, accounts/test/vectors/validator-authority.json, daml/vectors/zk-chain-v1.json and
# daml/test/src/Zk/ChainModelVectors.daml again, which must be the committed ones, and checks daml/vectors/hash-chain-v1.json against the model.
# Linux x86_64; needs curl, zstd, git and rustup.
# FORMAL_TOOLS sets where the tools go (default ~/.cache/ostia-formal).
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
pin() { sed -n "s/^$1=//p" "$ROOT/PINS"; }
UA='Rome Protocol rome@romeprotocol.com'
TOOLS=${FORMAL_TOOLS:-$HOME/.cache/ostia-formal}
mkdir -p "$TOOLS"
fetch() { # url sha256 file
  if [ ! -f "$3" ]; then curl -fsSL -A "$UA" -o "$3.part" "$1"; mv "$3.part" "$3"; fi
  echo "$2  $3" | sha256sum -c --quiet - || { rm -f "$3"; echo "FAIL: $3 is not the pinned file" >&2; exit 1; }
}
LEAN=$(pin FORMAL_LEAN_VERSION); AREL=$(pin FORMAL_AENEAS_RELEASE)
[ "$(cat "$ROOT/formal/lean-toolchain")" = "leanprover/lean4:v$LEAN" ] || { echo "FAIL: formal/lean-toolchain is not Lean $LEAN" >&2; exit 1; }
grep -q "rev = \"$(pin FORMAL_AENEAS_COMMIT)\"" "$ROOT/formal/lakefile.toml" || { echo "FAIL: formal/lakefile.toml is not on FORMAL_AENEAS_COMMIT" >&2; exit 1; }
if [ ! -x "$TOOLS/lean-$LEAN/bin/lake" ]; then
  fetch "https://github.com/leanprover/lean4/releases/download/v$LEAN/lean-$LEAN-linux.tar.zst" "$(pin FORMAL_LEAN_LINUX_AMD64_SHA256)" "$TOOLS/lean.tar.zst"
  mkdir -p "$TOOLS/lean-$LEAN" && tar --zstd -xf "$TOOLS/lean.tar.zst" -C "$TOOLS/lean-$LEAN" --strip-components=1 && rm "$TOOLS/lean.tar.zst"
fi
if [ ! -x "$TOOLS/aeneas-$AREL/aeneas" ]; then
  fetch "https://github.com/AeneasVerif/aeneas/releases/download/$AREL/aeneas-linux-x86_64.tar.gz" "$(pin FORMAL_AENEAS_LINUX_AMD64_SHA256)" "$TOOLS/aeneas.tar.gz"
  mkdir -p "$TOOLS/aeneas-$AREL" && tar -xzf "$TOOLS/aeneas.tar.gz" -C "$TOOLS/aeneas-$AREL" && rm "$TOOLS/aeneas.tar.gz"
fi
A=$TOOLS/aeneas-$AREL
export PATH=$TOOLS/lean-$LEAN/bin:$PATH
grep -q "^$(pin FORMAL_CHARON_COMMIT)\$" <("$A/charon" version | sed -n 's/.*(\([0-9a-f]*\)).*/\1/p') || { echo "FAIL: the bundled Charon is not FORMAL_CHARON_COMMIT" >&2; exit 1; }
TC=$(sed -n 's/^channel *= *"\(.*\)"/\1/p' "$A/rust-toolchain")
[ "$TC" = "$(pin FORMAL_CHARON_RUST_TOOLCHAIN)" ] || { echo "FAIL: Charon wants $TC, PINS says $(pin FORMAL_CHARON_RUST_TOOLCHAIN)" >&2; exit 1; }
rustup toolchain install "$TC" --profile minimal -c rustc-dev,llvm-tools,rust-src >/dev/null

cd "$ROOT"
sha256sum -c --quiet formal/OstiaValidator/SOURCE || { echo "FAIL: accounts/src/PqValidator.sol is not the file the model was written from (formal/OstiaValidator/SOURCE)" >&2; exit 1; }
for t in OstiaMldsa OstiaSelect; do
  sha256sum -c --quiet "formal/$t/SOURCE" || { echo "FAIL: the Rust source is not the one the proof is about (formal/$t/SOURCE)" >&2; exit 1; }
done
echo "== translate guest/mldsa and sidecar/src/select.rs again"
KEEP=$(mktemp -d)
for t in OstiaMldsa OstiaSelect; do mkdir "$KEEP/$t"; cp "formal/$t/Types.lean" "formal/$t/Funs.lean" "$KEEP/$t/"; done
formal/extract.sh "$A"
for t in OstiaMldsa OstiaSelect; do
  for f in Types Funs; do
    diff -u "$KEEP/$t/$f.lean" "formal/$t/$f.lean" || { echo "FAIL: the committed $t/$f.lean is not what the pinned tools make" >&2; exit 1; }
  done
done
rm -rf "$KEEP"
cd formal
echo "== fetch Mathlib's build cache and build every proof"
lake exe cache get
lake build
echo "== axioms"
for t in OstiaMldsa OstiaSelect OstiaValidator OstiaChain; do
  lake env lean "$t/Axioms.lean" > "${TMPDIR:-/tmp}/axioms.$$"
  diff -u "$t/axioms.txt" "${TMPDIR:-/tmp}/axioms.$$" || { echo "FAIL: a theorem depends on an axiom outside $t/axioms.txt" >&2; exit 1; }
  rm -f "${TMPDIR:-/tmp}/axioms.$$"
done
echo "== vectors"
lake env lean --run OstiaMldsa/Vectors.lean check "$ROOT/guest/mldsa/vectors/mldsa.json"
lake env lean --run OstiaMldsa/Vectors.lean edges | cmp - "$ROOT/guest/mldsa/vectors/mldsa-edges.json" || { echo "FAIL: vectors/mldsa-edges.json is not what the spec makes" >&2; exit 1; }
lake env lean --run OstiaSelect/Vectors.lean | cmp - "$ROOT/sidecar/vectors/select.json" || { echo "FAIL: sidecar/vectors/select.json is not what the spec makes" >&2; exit 1; }
lake env lean --run OstiaValidator/Vectors.lean | cmp - "$ROOT/accounts/test/vectors/validator-authority.json" || { echo "FAIL: accounts/test/vectors/validator-authority.json is not what the model makes" >&2; exit 1; }
lake env lean --run OstiaChain/Vectors.lean json | cmp - "$ROOT/daml/vectors/zk-chain-v1.json" || { echo "FAIL: daml/vectors/zk-chain-v1.json is not what the model makes" >&2; exit 1; }
lake env lean --run OstiaChain/Vectors.lean daml | cmp - "$ROOT/daml/test/src/Zk/ChainModelVectors.daml" || { echo "FAIL: daml/test/src/Zk/ChainModelVectors.daml is not what the model makes" >&2; exit 1; }
lake env lean --run OstiaChain/Vectors.lean check "$ROOT/daml/vectors/hash-chain-v1.json"
echo "formal: all checks passed"
