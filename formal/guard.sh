#!/usr/bin/env bash
# The files Lake reads, checked before the first Lake call. `lake` builds what it finds in formal/: a lakefile.lean is read in place of the
# pinned lakefile.toml (and runs, also under `lake exe cache get`, outside the sandbox), and build output under formal/.lake is taken as built when
# its .trace and .hash files match. So the files in formal/ are an allowlist, formal/FILES (itself pinned in formal/TRUSTED), and nothing else may be there.
#   formal/guard.sh tracked   what git tracks under formal/ is exactly formal/FILES: no other file, none missing, no symbolic link or submodule, no
#                             lakefile.lean, nothing under a .lake directory. Needs git only (tests/static.sh runs this).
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

[ "$MODE" = clean ] || exit 0
# What is present: no formal/.lake before the first Lake call (an earlier run's output, or a restored cache, would be trusted), no lakefile.lean, no
# symbolic link, and no file or directory that is not a tracked one.
if [ -e formal/.lake ] || [ -L formal/.lake ]; then fail "formal/.lake exists before the first Lake call: Lake would take what is in it as built (a fresh checkout has none; remove it, or run formal/check.sh with FORMAL_CLEAN=1)"; fi
present_other=$(find formal -name lakefile.lean | sorted | sed -n 1p)
[ -z "$present_other" ] || fail "formal/ holds a lakefile.lean: Lake reads it in place of the pinned lakefile.toml: $present_other"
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
