#!/usr/bin/env bash
# The whole check of formal/: installs the pinned tools, translates guest/mldsa again and requires the committed translation
# byte for byte, builds every proof, requires the axiom list in OstiaMldsa/axioms.txt, checks vectors/mldsa.json against the
# spec and writes vectors/mldsa-edges.json again, which must be the committed one. Linux x86_64; needs curl, zstd, git and rustup.
# FORMAL_TOOLS sets where the tools go (default ~/.cache/ostia-formal). FORMAL_MIRROR (optional) names a mirror of the two archives, see fetch below.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
pin() { sed -n "s/^$1=//p" "$ROOT/PINS"; }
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
sha256sum -c --quiet formal/OstiaMldsa/SOURCE || { echo "FAIL: guest/mldsa/src/lib.rs is not the source the proof is about (formal/OstiaMldsa/SOURCE)" >&2; exit 1; }
echo "== translate guest/mldsa again"
KEEP=$(mktemp -d)
cp formal/OstiaMldsa/Types.lean formal/OstiaMldsa/Funs.lean "$KEEP/"
formal/extract.sh "$A"
for f in Types Funs; do
  diff -u "$KEEP/$f.lean" "formal/OstiaMldsa/$f.lean" || { echo "FAIL: the committed $f.lean is not what the pinned tools make" >&2; exit 1; }
done
rm -rf "$KEEP"
cd formal
echo "== fetch Mathlib's build cache and build every proof"
lake exe cache get
lake build
echo "== axioms"
lake env lean OstiaMldsa/Axioms.lean > "${TMPDIR:-/tmp}/axioms.$$"
diff -u OstiaMldsa/axioms.txt "${TMPDIR:-/tmp}/axioms.$$" || { echo "FAIL: a theorem depends on an axiom outside OstiaMldsa/axioms.txt" >&2; exit 1; }
rm -f "${TMPDIR:-/tmp}/axioms.$$"
echo "== vectors"
lake env lean --run OstiaMldsa/Vectors.lean check "$ROOT/guest/mldsa/vectors/mldsa.json"
lake env lean --run OstiaMldsa/Vectors.lean edges | cmp - "$ROOT/guest/mldsa/vectors/mldsa-edges.json" || { echo "FAIL: vectors/mldsa-edges.json is not what the spec makes" >&2; exit 1; }
echo "formal: all checks passed"
