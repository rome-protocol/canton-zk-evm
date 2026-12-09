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
#   CargoConfig     a tracked .cargo/config.toml in guest/mldsa or fold/acc, a tracked .cargo/config at the repository root (cargo reads both when Charon runs it), and a
#                   present one that git does not track
#   SourceFile      a translation whose Source: comments name another file than the proved one, and a SOURCE file that names another path
#   CircomFile      formal/OstiaFold/CIRCOM with a line dropped or pointing at another file than the two circom templates
#   WrapperSwap     formal/select-crate/src/lib.rs pointing at a frozen copy of select.rs, the translation made again from it, TRUSTED made again: refused by the
#                   Source: comments; and the same without making TRUSTED again: refused as a changed trusted file
#   PinnedFile      each of the files of the translation (the select crate's lib.rs, Cargo.toml and Cargo.lock, the Cargo.toml and Cargo.lock of guest/mldsa and of fold/acc, TRANSLATOR,
#                   translate.sh), changed without TRUSTED: refused as a changed trusted file, before anything is fetched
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
bad() { echo "FAIL: $*" >&2; failed=$((failed + 1)); }

fresh() { # a throwaway repository: the tracked files of formal/ and PINS, and the other files TRUSTED and the SOURCE files name, nothing else
  rm -rf "$scratch/repo" "$scratch/tools"; mkdir "$scratch/repo"
  git ls-files -z formal PINS guest/frames-proved guest/mldsa/Cargo.toml guest/mldsa/Cargo.lock guest/mldsa/src/lib.rs sidecar/src/select.rs fold/acc/Cargo.toml fold/acc/Cargo.lock fold/acc/src/lib.rs .github/workflows/formal.yml | tar --null -T - -cf - | tar -xf - -C "$scratch/repo"
  git -C "$scratch/repo" init -q
  git -C "$scratch/repo" add -f .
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

# refused_trusted NAME REASON: what guard.sh accepts, and TRUSTED refuses: check.sh proof and vectors must each exit 1 and say REASON before anything is fetched
refused_trusted() {
  local name=$1 want=$2 rc part before=$failed
  rc=0; run formal/guard.sh clean || rc=$?
  [ "$rc" = 0 ] || bad "$name: guard.sh clean must accept it, but exit $rc: $(tail -n 3 "$scratch/out")"
  for part in proof vectors; do
    rc=0; run formal/check.sh "$part" || rc=$?
    if [ "$rc" = 1 ] && grep -qF "$want" "$scratch/out" && [ ! -e "$scratch/tools" ]; then :; else
      bad "$name: check.sh $part: exit $rc, and the output does not say \"$want\" before anything is fetched: $(tail -n 3 "$scratch/out")"
    fi
  done
  [ "$failed" != "$before" ] || echo "refused, as it must be: $name ($want)"
}

# The control: the files git tracks pass, in both modes, and the files TRUSTED pins are the ones of the throwaway.
fresh
rc=0; run formal/guard.sh clean || rc=$?; [ "$rc" = 0 ] || bad "control: guard.sh clean refuses the tracked files: $(tail -n 3 "$scratch/out")"
rc=0; run formal/guard.sh tracked || rc=$?; [ "$rc" = 0 ] || bad "control: guard.sh tracked refuses the tracked files: $(tail -n 3 "$scratch/out")"
rc=0; run sha256sum -c --quiet formal/TRUSTED || rc=$?; [ "$rc" = 0 ] || bad "control: the throwaway does not hold the files TRUSTED pins: $(tail -n 3 "$scratch/out")"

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

fresh
mkdir -p "$scratch/repo/guest/mldsa/.cargo"; printf '[build]\nrustc-wrapper = "/tmp/wrapper"\n' > "$scratch/repo/guest/mldsa/.cargo/config.toml"
git -C "$scratch/repo" add -f .
refused CargoConfig yes "a cargo configuration file"

fresh
mkdir -p "$scratch/repo/.cargo"; printf '[build]\nrustc-wrapper = "/tmp/wrapper"\n' > "$scratch/repo/.cargo/config"
git -C "$scratch/repo" add -f .
refused CargoConfigAtRoot yes "a cargo configuration file"

fresh
mkdir -p "$scratch/repo/fold/acc/.cargo"; printf '[build]\nrustc-wrapper = "/tmp/wrapper"\n' > "$scratch/repo/fold/acc/.cargo/config.toml"
git -C "$scratch/repo" add -f .
refused CargoConfigFold yes "a cargo configuration file"

fresh
mkdir -p "$scratch/repo/formal/select-crate/.cargo"; printf '[build]\nrustc-wrapper = "/tmp/wrapper"\n' > "$scratch/repo/formal/select-crate/.cargo/config.toml"
refused PresentCargoConfig no "a cargo configuration file"

fresh
sed 's#src/\.\./\.\./\.\./sidecar/src/select\.rs#src/../../../sidecar/src/select_proved.rs#' formal/OstiaSelect/Funs.lean > "$scratch/repo/formal/OstiaSelect/Funs.lean"
refused SourceFile yes "not the proved file"

fresh
sed 's#  sidecar/src/select.rs#  sidecar/src/select_proved.rs#' formal/OstiaSelect/SOURCE > "$scratch/repo/formal/OstiaSelect/SOURCE"
refused SourceNamesAnotherPath yes "formal/OstiaSelect/SOURCE must name sidecar/src/select.rs"

# The crate guest/frames-proved holds only the proved files: a build script, a file of src/ that SOURCE does not list, a cargo configuration file, and a translation that
# names a file that is not one of them are each refused before anything is fetched.
fresh
echo 'fn main() {}' > "$scratch/repo/guest/frames-proved/build.rs"
git -C "$scratch/repo" add -f .
refused FramesBuildScript yes "the crate holds only the proved files"

fresh
printf '//! extra\n' > "$scratch/repo/guest/frames-proved/src/extra.rs"
git -C "$scratch/repo" add -f .
refused FramesFileNotInSource yes "formal/OstiaFramesProved/SOURCE must list every file of guest/frames-proved/src"

fresh
mkdir -p "$scratch/repo/guest/frames-proved/.cargo"; printf '[build]\nrustc-wrapper = "/tmp/wrapper"\n' > "$scratch/repo/guest/frames-proved/.cargo/config.toml"
git -C "$scratch/repo" add -f .
refused FramesCargoConfig yes "a cargo configuration file"

fresh
sed "s#Source: 'src/anchors.rs'#Source: 'src/anchors_copy.rs'#" formal/OstiaFramesProved/Funs.lean > "$scratch/repo/formal/OstiaFramesProved/Funs.lean"
grep -q anchors_copy "$scratch/repo/formal/OstiaFramesProved/Funs.lean" || bad "FramesSourceComment: the fixture did not change Funs.lean"
refused FramesSourceComment yes "not a proved file of guest/frames-proved"

fresh
sed 's#  fold/circuits/aggregate.circom#  fold/circuits/aggregate_proved.circom#' formal/OstiaFold/CIRCOM > "$scratch/repo/formal/OstiaFold/CIRCOM"
refused CircomNamesAnotherPath yes "formal/OstiaFold/CIRCOM must name exactly fold/circuits/normalize.circom and fold/circuits/aggregate.circom"

fresh
head -n 1 formal/OstiaFold/CIRCOM > "$scratch/repo/formal/OstiaFold/CIRCOM"
refused CircomDropsALine yes "formal/OstiaFold/CIRCOM must name exactly"

# The wrapper swap: lib.rs points at a frozen copy of select.rs, which is then changed; the translation is made again from it (its Source: comments name the copy),
# and TRUSTED is made again. A changed trusted file is visible in the diff, so this is the attacker's best case; the Source: comments refuse it.
fresh
cp sidecar/src/select.rs "$scratch/repo/sidecar/src/select_proved.rs"
sed -i.bak 's#\.\./\.\./\.\./sidecar/src/select\.rs#../../../sidecar/src/select_proved.rs#' "$scratch/repo/formal/select-crate/src/lib.rs"
sed -i.bak 's#src/\.\./\.\./\.\./sidecar/src/select\.rs#src/../../../sidecar/src/select_proved.rs#' "$scratch/repo/formal/OstiaSelect/Types.lean" "$scratch/repo/formal/OstiaSelect/Funs.lean"
rm -f "$scratch/repo/formal/select-crate/src/lib.rs.bak" "$scratch/repo/formal/OstiaSelect/Types.lean.bak" "$scratch/repo/formal/OstiaSelect/Funs.lean.bak"
grep -q select_proved "$scratch/repo/formal/select-crate/src/lib.rs" || bad "WrapperSwap: the fixture did not change lib.rs"
# shellcheck disable=SC2046
(cd "$scratch/repo" && sha256sum $(sed 's/^[0-9a-f]*  //' formal/TRUSTED) > formal/TRUSTED.new && mv formal/TRUSTED.new formal/TRUSTED)
git -C "$scratch/repo" add -f .
refused WrapperSwapWithTrustedMadeAgain yes "not the proved file"

fresh
sed -i.bak 's#\.\./\.\./\.\./sidecar/src/select\.rs#../../../sidecar/src/select_proved.rs#' "$scratch/repo/formal/select-crate/src/lib.rs"; rm -f "$scratch/repo/formal/select-crate/src/lib.rs.bak"
refused_trusted WrapperSwap "a trusted file changed"

for f in formal/select-crate/src/lib.rs formal/select-crate/Cargo.toml formal/select-crate/Cargo.lock guest/mldsa/Cargo.toml guest/mldsa/Cargo.lock guest/frames-proved/Cargo.toml guest/frames-proved/Cargo.lock fold/acc/Cargo.toml fold/acc/Cargo.lock formal/TRANSLATOR formal/translate.sh formal/sandbox.sh formal/tests/sandbox.sh; do
  grep -q "  $f\$" formal/TRUSTED || bad "PinnedFile: formal/TRUSTED does not list $f"
  fresh
  printf '\n' >> "$scratch/repo/$f"
  refused_trusted "PinnedFile $f" "a trusted file changed"
done

[ "$failed" = 0 ] || exit 1
echo "guard: every attack on the files Lake reads is refused before the first Lake call"
