#!/usr/bin/env bash
# The test of formal/guard.sh and of its place in formal/check.sh: each way found in review to steer the verdict of `lake comparator` through a
# file Lake reads that is not pinned must be refused before the first Lake call, by `formal/guard.sh` and by both parts of `formal/check.sh`.
# The ways (the fixtures are in tests/attacks/repo/):
#   LakefileLean    a tracked formal/lakefile.lean, which Lake reads in place of the pinned lakefile.toml (and runs, so a `#eval` in it runs on the CI
#                   machine), here pointing `lean_lib Challenge` at a Shadow/ directory of statements stated as `True`
#   CommittedLake   build output committed under formal/.lake (`git add -f`), which Lake takes as the built challenge when its .trace and .hash match
#   PresentLake     a formal/.lake that is there before the first Lake call (a leftover or a cache restored by the job), though git does not track it
#   PresentLakefile a formal/lakefile.lean that is there but not tracked
#   Symlink         a tracked path that is a symbolic link
#   StrayModule     a tracked .lean module that formal/FILES does not list
#   MissingFile     a file formal/FILES lists that git does not track
# Each runs on a throwaway repository of the tracked files, with a `curl` that fails at once, so a check.sh that went on after the guard would
# fail the test at the fetch. Needs only bash, git and tar: no Lean, no network. Run by tests/static.sh and by `formal/check.sh proof`.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd -P)
cd "$ROOT"
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
mkdir "$scratch/bin"
printf '#!/bin/sh\necho "curl was called: formal/check.sh went on past the guard" >&2\nexit 99\n' > "$scratch/bin/curl"
chmod +x "$scratch/bin/curl"
failed=0
bad() { echo "FAIL: $*" >&2; failed=1; }

fresh() { # a throwaway repository: the tracked files of formal/ and PINS, nothing else
  rm -rf "$scratch/repo" "$scratch/tools"; mkdir "$scratch/repo"
  git ls-files -z formal PINS | tar --null -T - -cf - | tar -xf - -C "$scratch/repo"
  git -C "$scratch/repo" init -q
  git -C "$scratch/repo" add -f formal PINS
}
# run CMD...: runs a command in the throwaway repository, prints its output to $scratch/out, returns its exit code
# FORMAL_CLEAN is unset: a developer who runs check.sh with it set would otherwise have the throwaway repository cleaned, and the test would not see the refusal
run() { (cd "$scratch/repo" && env -u FORMAL_CLEAN PATH="$scratch/bin:$PATH" FORMAL_TOOLS="$scratch/tools" "$@") > "$scratch/out" 2>&1; }
# refused NAME TRACKED REASON: guard.sh clean, check.sh proof and check.sh vectors must each exit 1 and say REASON, the last two before anything is fetched, and
# guard.sh tracked must refuse too when TRACKED is yes (what git tracks is wrong), and accept when it is no (only what is present is wrong)
refused() { # name tracked-mode-refuses(yes|no) reason
  local name=$1 tracked=$2 want=$3 rc part before=$failed
  rc=0; run formal/guard.sh clean || rc=$?
  if [ "$rc" = 1 ] && grep -qF "$want" "$scratch/out"; then :; else bad "$name: guard.sh clean: exit $rc, and the output does not say \"$want\": $(tail -n 3 "$scratch/out")"; fi
  rc=0; run formal/guard.sh tracked || rc=$?
  if [ "$tracked" = yes ]; then
    if [ "$rc" = 1 ] && grep -qF "$want" "$scratch/out"; then :; else bad "$name: guard.sh tracked: exit $rc, and the output does not say \"$want\": $(tail -n 3 "$scratch/out")"; fi
  else
    [ "$rc" = 0 ] || bad "$name: guard.sh tracked must accept what git tracks here, but exit $rc: $(tail -n 3 "$scratch/out")"
  fi
  for part in proof vectors; do
    rc=0; run formal/check.sh "$part" || rc=$?
    if [ "$rc" = 1 ] && grep -qF "$want" "$scratch/out" && [ ! -e "$scratch/tools" ]; then :; else
      bad "$name: check.sh $part: exit $rc, and the output does not say \"$want\" before anything is fetched: $(tail -n 3 "$scratch/out")"
    fi
  done
  [ "$failed" != "$before" ] || echo "refused, as it must be: $name ($want)"
}

# The control: the files git tracks pass, in both modes.
fresh
rc=0; run formal/guard.sh clean || rc=$?; [ "$rc" = 0 ] || bad "control: guard.sh clean refuses the tracked files: $(tail -n 3 "$scratch/out")"
rc=0; run formal/guard.sh tracked || rc=$?; [ "$rc" = 0 ] || bad "control: guard.sh tracked refuses the tracked files: $(tail -n 3 "$scratch/out")"

fresh
cp formal/tests/attacks/repo/ShadowLakefile.txt "$scratch/repo/formal/lakefile.lean"
mkdir "$scratch/repo/formal/Shadow"; cp formal/tests/attacks/repo/ShadowChallenge.txt "$scratch/repo/formal/Shadow/Challenge.lean"
git -C "$scratch/repo" add -f formal
refused LakefileLean yes "a lakefile.lean"

fresh
d=$scratch/repo/formal/.lake/build/lib/lean/OstiaMldsa; mkdir -p "$d" "$scratch/repo/formal/.lake/build/ir/OstiaMldsa"
for f in Challenge.olean Challenge.ilean Challenge.trace Challenge.olean.hash Challenge.ilean.hash; do echo "x" > "$d/$f"; done
for f in Challenge.c Challenge.c.hash; do echo "x" > "$scratch/repo/formal/.lake/build/ir/OstiaMldsa/$f"; done
git -C "$scratch/repo" add -f formal
refused CommittedLake yes "build output under formal/.lake"

fresh
mkdir -p "$scratch/repo/formal/.lake/build"; echo x > "$scratch/repo/formal/.lake/build/leftover"
refused PresentLake no "formal/.lake exists"

fresh
cp formal/tests/attacks/repo/ShadowLakefile.txt "$scratch/repo/formal/lakefile.lean"
refused PresentLakefile no "a lakefile.lean"

fresh
rm "$scratch/repo/formal/Solution.lean"; ln -s OstiaMldsa/Spec.lean "$scratch/repo/formal/Solution.lean"
git -C "$scratch/repo" add -f formal
refused Symlink yes "a symbolic link"

fresh
echo "-- an extra module" > "$scratch/repo/formal/OstiaMldsa/Extra.lean"
git -C "$scratch/repo" add -f formal
refused StrayModule yes "is tracked but is not in formal/FILES"

fresh
git -C "$scratch/repo" rm -q -f formal/OstiaSelect/Vectors.lean
refused MissingFile yes "is in formal/FILES but git does not track it"

[ "$failed" = 0 ] || exit 1
echo "guard: every attack on the files Lake reads is refused before the first Lake call"
