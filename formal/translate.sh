#!/usr/bin/env bash
# Translates the proved Rust to Lean, with everything that runs code of the repository inside a sandbox. Usage:
#   formal/translate.sh <folder of the Aeneas release bundle (aeneas, charon, charon-driver, rust-toolchain)> <existing folder for the output> [mldsa|select ...]
# The output is <folder>/OstiaMldsa/{Types,Funs}.lean and <folder>/OstiaSelect/{Types,Funs}.lean; nothing is written under the repository.
# Why: Charon runs cargo, and cargo runs the build scripts and procedural macros of the crate and of its dependencies (libcrux-macros, build.rs of the
# others) and reads .cargo/config.toml. That is code a pull request controls (a build.rs in guest/mldsa, a changed dependency), and it must not run
# outside a sandbox before the verdict. In order:
#   1. refuses a .cargo/config.toml (or .cargo/config) in either crate's folder or any folder above it up to the repository root;
#   2. `cargo fetch --locked` for each crate, outside the sandbox: it reads Cargo.toml and the pinned Cargo.lock and downloads the locked packages
#      into a CARGO_HOME of its own; it runs no code of any package;
#   3. runs formal/extract.sh (Charon, which runs cargo, then Aeneas) in `bwrap`: the whole filesystem read-only (so the repository, the tools, HOME,
#      ~/.cargo and ~/.rustup are), only a fresh temporary folder (the target folder, the CARGO_HOME of step 2, TMPDIR) and the output folder writable, a
#      new session, every namespace unshared (so no network), cargo offline, a cleared environment, and the sandbox dies with this script.
# formal/check.sh compares the output with the committed Types.lean and Funs.lean. Needs bwrap (bubblewrap) on PATH or in COMPARATOR_BWRAP.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd -P)
fail() { echo "FAIL: $*" >&2; exit 1; }
[ $# -ge 2 ] || { echo "usage: formal/translate.sh <aeneas bundle folder> <output folder> [mldsa|select ...]" >&2; exit 64; }
A=$(cd "$1" && pwd -P)
OUT=$(cd "$2" && pwd -P)
shift 2
[ $# -gt 0 ] || set -- mldsa select
TC=$(sed -n 's/^channel *= *"\(.*\)"/\1/p' "$A/rust-toolchain")
[ -n "$TC" ] || fail "$A/rust-toolchain names no channel"
BWRAP=${COMPARATOR_BWRAP:-bwrap}
command -v "$BWRAP" > /dev/null || fail "bwrap (bubblewrap) is needed: the translation runs the build scripts of the crates' dependencies, and runs them in a sandbox"
crate_of() { case $1 in mldsa) echo "$ROOT/guest/mldsa" ;; select) echo "$ROOT/formal/select-crate" ;; *) echo "unknown target $1" >&2; exit 64 ;; esac; }

# 1. cargo reads .cargo/config.toml of the folder it runs in and of every folder above (it can name a linker, a rustc wrapper, a source to replace the
#    registry with, a runner). None is allowed in the folders the repository controls.
for t in "$@"; do
  d=$(crate_of "$t")
  while :; do
    for f in "$d/.cargo/config.toml" "$d/.cargo/config"; do
      if [ -e "$f" ] || [ -L "$f" ]; then fail "${f#"$ROOT"/} is a cargo configuration file in or above a translated crate: cargo reads it, and it can run a program of its own"; fi
    done
    [ "$d" != "$ROOT" ] || break
    d=$(dirname "$d")
  done
done

# 2. the locked packages, fetched outside the sandbox (no package code runs)
W=$(mktemp -d)
trap 'rm -rf "$W"' EXIT
mkdir "$W/cargo-home" "$W/target" "$W/tmp"
for t in "$@"; do
  (cd "$(crate_of "$t")" && RUSTUP_TOOLCHAIN=$TC CARGO_HOME=$W/cargo-home cargo fetch --locked)
done

# 3. Charon and Aeneas, in the sandbox
"$BWRAP" --die-with-parent --new-session --unshare-all \
  --ro-bind / / --dev /dev --proc /proc \
  --bind "$W" "$W" --bind "$OUT" "$OUT" \
  --clearenv \
  --setenv PATH "$PATH" --setenv HOME "${HOME:-/nonexistent}" --setenv LANG C --setenv TMPDIR "$W/tmp" \
  --setenv CARGO_HOME "$W/cargo-home" --setenv CARGO_TARGET_DIR "$W/target" --setenv CARGO_NET_OFFLINE true \
  --setenv RUSTUP_HOME "${RUSTUP_HOME:-${HOME:-/nonexistent}/.rustup}" --setenv RUSTUP_TOOLCHAIN "$TC" \
  "$ROOT/formal/extract.sh" "$A" "$OUT" "$@"
