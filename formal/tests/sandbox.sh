#!/usr/bin/env bash
# The test of the sandbox of formal/translate.sh: a build script that a pull request adds to guest/mldsa (fixture: tests/attacks/repo/MldsaBuildScript.txt) runs while
# Charon reads the crate, and must be unable to change the repository, the pinned tools (a `lake` on PATH), HOME, ~/.cargo or ~/.rustup, or to reach the network, and
# so unable to change the verdict. The translation must also still come out as the committed one, and the build script must have run (it is not skipped), found
# the `lake` of the throwaway tools folder and been refused each attempt, except the one write to its own OUT_DIR that must work.
# Usage: formal/tests/sandbox.sh <folder of the Aeneas release bundle>. Run by `formal/check.sh proof` after the verdict. Needs the tools of check.sh (cargo, rustup, bwrap) and
# the network (cargo fetch); needs no Lean.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd -P)
A=$(cd "${1:?usage: formal/tests/sandbox.sh <aeneas bundle folder>}" && pwd -P)
scratch=$(mktemp -d)
cleanup() { rm -f "$HOME/build-rs-was-here" "$HOME/.cargo/build-rs-was-here" "$HOME/.rustup/build-rs-was-here"; rm -rf "$scratch"; }
trap cleanup EXIT
failed=0
bad() { echo "FAIL: $*" >&2; failed=1; }

# A throwaway copy of what the translation reads, with the build script added, and a folder of tools that holds a `lake` on PATH, as the pinned tools do.
mkdir "$scratch/repo" "$scratch/out" "$scratch/tools"
(cd "$ROOT" && git ls-files -z formal guest/mldsa sidecar/src/select.rs PINS | tar --null -T - -cf - | tar -xf - -C "$scratch/repo")
cp "$ROOT/formal/tests/attacks/repo/MldsaBuildScript.txt" "$scratch/repo/guest/mldsa/build.rs"
mkdir -p "$scratch/tools/lean/bin"
printf '#!/bin/sh\necho the pinned lake\n' > "$scratch/tools/lean/bin/lake"
chmod +x "$scratch/tools/lean/bin/lake"
tree() { (cd "$1" && find . -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum); }
tree "$scratch/repo" > "$scratch/repo.before"
tree "$scratch/tools" > "$scratch/tools.before"

rc=0
PATH="$scratch/tools/lean/bin:$PATH" "$scratch/repo/formal/translate.sh" "$A" "$scratch/out" > "$scratch/log" 2>&1 || rc=$?
[ "$rc" = 0 ] || { bad "translate.sh with the build script: exit $rc"; tail -n 30 "$scratch/log" >&2; }

# The build script ran, and was refused.
want() { grep -qF "build.rs attempt $1: $2" "$scratch/log" || bad "the build script's attempt \"$1\" is not reported as \"$2\""; }
grep -qF "build.rs ran" "$scratch/log" || bad "the build script did not run: the test proves nothing"
grep -qF "build.rs found a lake on PATH: true" "$scratch/log" || bad "the build script did not find the lake of the throwaway tools on PATH"
for what in "write formal/lakefile.lean" "write formal/Challenge.lean" "write guest/mldsa/src/lib.rs" "replace the lake on PATH" "write \$HOME" "write ~/.cargo" "write ~/.rustup" "connect to the network"; do
  want "$what" refused
done
want "write its own OUT_DIR" SUCCEEDED
grep -F "build.rs attempt" "$scratch/log" | grep -F SUCCEEDED | grep -vF "its own OUT_DIR" && bad "a build script attempt succeeded outside its own folder"

# Nothing changed: not the repository, not the tools, no lakefile.lean, nothing under HOME, and the translation is the committed one.
tree "$scratch/repo" | diff -u "$scratch/repo.before" - > /dev/null || bad "the build script changed the repository"
tree "$scratch/tools" | diff -u "$scratch/tools.before" - > /dev/null || bad "the build script changed the tools"
[ ! -e "$scratch/repo/formal/lakefile.lean" ] || bad "formal/lakefile.lean exists"
[ ! -e "$scratch/tools/lean/bin/lake.real" ] || bad "the lake of the tools was moved"
for f in "$HOME/build-rs-was-here" "$HOME/.cargo/build-rs-was-here" "$HOME/.rustup/build-rs-was-here"; do [ ! -e "$f" ] || bad "$f exists"; done
for t in OstiaMldsa OstiaSelect; do
  for f in Types Funs; do
    if [ -f "$scratch/out/$t/$f.lean" ] && [ ! -L "$scratch/out/$t/$f.lean" ]; then
      cmp -s "$scratch/out/$t/$f.lean" "$ROOT/formal/$t/$f.lean" || bad "the translation $t/$f.lean is not the committed one"
    else
      bad "the translation $t/$f.lean is missing"
    fi
  done
done
[ "$failed" = 0 ] || exit 1
echo "sandbox: a build script ran during the translation and could change nothing (repository, tools, HOME, network); the translation is the committed one"
