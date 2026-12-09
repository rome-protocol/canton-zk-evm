#!/usr/bin/env bash
# The files Lake reads, checked before the first Lake call. `lake` builds what it finds in formal/: a lakefile.lean is read in place of the
# pinned lakefile.toml (and runs, also under `lake exe cache get`, outside the sandbox), and build output under formal/.lake is taken as built when
# its .trace and .hash files match. So the files in formal/ are an allowlist, formal/FILES (itself pinned in formal/TRUSTED), and nothing else may be there.
#   formal/guard.sh tracked   what git tracks under formal/ is exactly formal/FILES: no other file, none missing, no symbolic link or submodule, no
#                             lakefile.lean, nothing under a .lake directory; no .cargo/config.toml in or above a translated crate; and the translations name the proved
#                             source file in every Source: comment about the crate. Needs git only (tests/static.sh runs this).
#   formal/guard.sh clean     the same, and what is present in formal/ is exactly the tracked files too, with no formal/.lake: the state of a fresh
#                             checkout, which is what formal/check.sh requires before it makes a Lake call.
# Exit 1 and the reason on stderr when the check fails. After a change of the files in formal/: git ls-files formal | LC_ALL=C sort > formal/FILES
# (formal/README.md, "How to check it"), then update formal/TRUSTED.
set -euo pipefail
export LC_ALL=C
MODE=${1:-}
case $MODE in tracked | clean) ;; *) echo "usage: formal/guard.sh tracked|clean" >&2; exit 64 ;; esac
ROOT=$(cd "$(dirname "$0")/.." && pwd -P)
cd "$ROOT"
fail() { echo "FAIL: $*" >&2; exit 1; }
git rev-parse --is-inside-work-tree > /dev/null 2>&1 && [ "$(git rev-parse --show-toplevel)" = "$ROOT" ] || fail "$ROOT is not the top of a git checkout: formal/guard.sh needs git to know which files are tracked"
[ -f formal/FILES ] || fail "formal/FILES is missing"
sorted() { sort; }

# What git tracks under formal/: regular files only (mode 100644 or 100755, stage 0).
bad_mode=$(git ls-files -s -- formal | awk '$1 != "100644" && $1 != "100755" || $3 != 0 { sub(/^[^\t]*\t/, ""); print }')
if [ -n "$bad_mode" ]; then
  while IFS= read -r p; do
    if [ "$(git ls-files -s -- "$p" | cut -c1-6 | sed -n 1p)" = 120000 ]; then fail "$p is a symbolic link: formal/ may hold regular files only"; fi
  done <<< "$bad_mode"
  fail "a path under formal/ is not a regular file (a submodule, or an unmerged path): $(echo "$bad_mode" | sed -n 1p)"
fi
tracked=$(git -c core.quotepath=off ls-files -z -- formal | tr '\0' '\n' | sorted)
listed=$(sorted < formal/FILES)
# What no allowlist may admit: a lakefile.lean (Lake reads it in place of lakefile.toml) and anything under .lake (Lake trusts matching build output).
if grep -E '(^|/)lakefile\.lean$' <<< "$tracked" > /dev/null; then fail "formal/ holds a lakefile.lean: Lake reads it in place of the pinned lakefile.toml: $(grep -E '(^|/)lakefile\.lean$' <<< "$tracked" | sed -n 1p)"; fi
if grep -E '(^|/)\.lake(/|$)' <<< "$tracked" > /dev/null; then fail "build output under formal/.lake is tracked: Lake takes it as built when its .trace and .hash files match: $(grep -E '(^|/)\.lake(/|$)' <<< "$tracked" | sed -n 1p)"; fi
extra=$(comm -23 <(echo "$tracked") <(echo "$listed"))
[ -z "$extra" ] || fail "$(echo "$extra" | sed -n 1p) is tracked but is not in formal/FILES: read it, then add it to formal/FILES and update formal/TRUSTED (formal/README.md)"
missing=$(comm -13 <(echo "$tracked") <(echo "$listed"))
[ -z "$missing" ] || fail "$(echo "$missing" | sed -n 1p) is in formal/FILES but git does not track it"

# A cargo configuration file in a folder of either translated crate, or above it up to the repository root: cargo would read it if it ran there (it can name a linker,
# a rustc wrapper or a runner, or replace the registry). None is allowed. formal/translate.sh does not rely on this: it translates a fresh copy of each crate made of its
# pinned files only, so no such file is in the copy.
for d in guest/mldsa guest/frames-proved guest formal/select-crate fold/acc fold formal .; do
  hit=$(git -c core.quotepath=off ls-files -- "$d/.cargo/config.toml" "$d/.cargo/config" | sed -n 1p)
  [ -z "$hit" ] || fail "$hit is a cargo configuration file in or above a translated crate: cargo reads it, and it can run a program of its own"
done
# The translations name the file they translate: every Source: comment of Types.lean and Funs.lean that is about the crate itself names the proved file, and no other
# (a crate whose lib.rs points at a copy of the file would name that copy). This is a check on the committed translation, and one more reason to see a changed wrapper; what keeps
# the translation to the pinned files is formal/translate.sh, which copies only files that formal/TRUSTED and the SOURCE files pin (the Cargo.toml of each crate, which chooses
# its build script, features and targets, among them). The comments that are not about the crate are the Rust standard library (/rustc/library/...) and libcrux-ml-dsa 0.0.12
# (its types, which TypesExternal.lean models).
[ "$(sed 's/^[0-9a-f]*  //' formal/OstiaMldsa/SOURCE)" = guest/mldsa/src/lib.rs ] || fail "formal/OstiaMldsa/SOURCE must name guest/mldsa/src/lib.rs"
[ "$(sed 's/^[0-9a-f]*  //' formal/OstiaSelect/SOURCE)" = sidecar/src/select.rs ] || fail "formal/OstiaSelect/SOURCE must name sidecar/src/select.rs"
# The crate guest/frames-proved holds only the proved files: its Cargo.toml, its Cargo.lock and the files of src/ that formal/OstiaFramesProved/SOURCE lists, which are all of them. A
# build.rs, a README, a folder of tests or any other file there is a file that is not what the proof is about.
frames_src=$(git -c core.quotepath=off ls-files -- guest/frames-proved/src | sorted)
[ -n "$frames_src" ] && [ "$(sed 's/^[0-9a-f]*  //' formal/OstiaFramesProved/SOURCE)" = "$frames_src" ] || fail "formal/OstiaFramesProved/SOURCE must list every file of guest/frames-proved/src, and no other"
frames_other=$(git -c core.quotepath=off ls-files -- guest/frames-proved | grep -vxE 'guest/frames-proved/(Cargo\.toml|Cargo\.lock|src/[a-z0-9_]+\.rs)' | sed -n 1p || true)
[ -z "$frames_other" ] || fail "$frames_other is in guest/frames-proved: the crate holds only the proved files (Cargo.toml, Cargo.lock and src/*.rs)"
frames_allowed=$(sed 's#^[0-9a-f]*  guest/frames-proved/##' formal/OstiaFramesProved/SOURCE)
for f in Types Funs; do
  file=formal/OstiaFramesProved/$f.lean
  [ -f "$file" ] || continue
  while IFS= read -r line; do
    src=${line#*Source: \'}
    src=${src%%\'*}
    case $src in
      /rustc/library/*) ;;
      *) grep -qxF "$src" <<< "$frames_allowed" || fail "$file has a Source: comment that names $src, not a proved file of guest/frames-proved" ;;
    esac
  done < <(grep -F "Source:" "$file")
  if grep -F "Source:" "$file" | grep -qvF "Source: '"; then fail "$file has a Source: comment of a form this check does not read"; fi
done
[ "$(sed 's/^[0-9a-f]*  //' formal/OstiaFold/SOURCE)" = fold/acc/src/lib.rs ] || fail "formal/OstiaFold/SOURCE must name fold/acc/src/lib.rs"
# The two circom templates Spec.lean transcribes: formal/OstiaFold/CIRCOM names exactly these two files (nothing else pins them, and a change that dropped or re-pointed a line
# would leave the hash check with nothing to compare).
[ "$(sed 's/^[0-9a-f]*  //' formal/OstiaFold/CIRCOM)" = "$(printf 'fold/circuits/normalize.circom\nfold/circuits/aggregate.circom')" ] || fail "formal/OstiaFold/CIRCOM must name exactly fold/circuits/normalize.circom and fold/circuits/aggregate.circom, in that order"
for pair in OstiaMldsa:src/lib.rs OstiaSelect:src/../../../sidecar/src/select.rs OstiaFold:src/lib.rs; do
  for f in Types Funs; do
    file=formal/${pair%%:*}/$f.lean
    [ -f "$file" ] || continue
    while IFS= read -r line; do
      src=${line#*Source: \'}
      src=${src%%\'*}
      case $src in
        "${pair#*:}") ;;
        /rustc/library/*) ;;
        /cargo/registry/src/*/libcrux-ml-dsa-0.0.12/src/*) ;;
        *) fail "$file has a Source: comment that names $src, not the proved file ${pair#*:}" ;;
      esac
    done < <(grep -F "Source:" "$file")
    if grep -F "Source:" "$file" | grep -qvF "Source: '"; then fail "$file has a Source: comment of a form this check does not read"; fi
  done
done

[ "$MODE" = clean ] || exit 0
# What is present: no formal/.lake before the first Lake call (an earlier run's output, or a restored cache, would be trusted), no lakefile.lean, no
# symbolic link, and no file or directory that is not a tracked one.
if [ -e formal/.lake ] || [ -L formal/.lake ]; then fail "formal/.lake exists before the first Lake call: Lake would take what is in it as built (a fresh checkout has none; remove it, or run formal/check.sh with FORMAL_CLEAN=1)"; fi
present_other=$(find formal -name lakefile.lean | sorted | sed -n 1p)
[ -z "$present_other" ] || fail "formal/ holds a lakefile.lean: Lake reads it in place of the pinned lakefile.toml: $present_other"
for d in guest/mldsa guest/frames-proved guest formal/select-crate fold/acc fold formal .; do
  for f in "$d/.cargo/config.toml" "$d/.cargo/config"; do
    if [ -e "$f" ] || [ -L "$f" ]; then fail "$f is a cargo configuration file in or above a translated crate: cargo reads it, and it can run a program of its own"; fi
  done
done
link=$(find formal -type l | sorted | sed -n 1p)
[ -z "$link" ] || fail "$link is a symbolic link: formal/ may hold regular files only"
present=$(find formal ! -type d | sorted)
untracked=$(comm -23 <(echo "$present") <(echo "$tracked"))
[ -z "$untracked" ] || fail "$(echo "$untracked" | sed -n 1p) is in formal/ but git does not track it: a fresh checkout is required (formal/check.sh with FORMAL_CLEAN=1 removes formal/.lake and formal/select-crate/target)"
gone=$(comm -13 <(echo "$present") <(echo "$tracked"))
[ -z "$gone" ] || fail "$(echo "$gone" | sed -n 1p) is tracked but is not in formal/ (deleted or changed in the working tree)"
dirs_want=$(awk '{ n = split($0, a, "/"); p = a[1]; d[p] = 1; for (i = 2; i < n; i++) { p = p "/" a[i]; d[p] = 1 } } END { for (k in d) print k }' <<< "$tracked" | sorted)
dirs_have=$(find formal -type d | sorted)
[ "$dirs_want" = "$dirs_have" ] || fail "formal/ holds a directory that no tracked file is in: $(comm -13 <(echo "$dirs_want") <(echo "$dirs_have") | sed -n 1p)"
echo "formal/guard.sh: formal/ is the tracked files and nothing else ($MODE)"
