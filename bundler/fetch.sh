#!/usr/bin/env bash
# Puts Rundler at its pinned commit into a new folder and applies the patches of bundler/patches to it.
#   fetch.sh <dir> [--no-patch] [--tracer-only]
#   --no-patch      leave the source as Rundler published it (the control of test/run.sh)
#   --tracer-only   check out only crates/sim/tracer and crates/types/src, without the submodules (enough for the tracer test)
# <dir> must not exist or must be empty. Without --tracer-only the submodules of the contracts and of fastlz are fetched too, each at the commit Rundler's tree records.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
UA="Rome Protocol rome@romeprotocol.com"
pin() { sed -n "s/^$1=//p" "$HERE/PINS"; }
dir=${1:?usage: fetch.sh <dir> [--no-patch] [--tracer-only]}; shift
patch=yes; tracer_only=no
for a in "$@"; do
  case $a in
    --no-patch) patch=no ;;
    --tracer-only) tracer_only=yes ;;
    *) echo "fetch.sh: unknown flag $a" >&2; exit 64 ;;
  esac
done
repo=$(pin RUNDLER_REPO); tag=$(pin RUNDLER_TAG); commit=$(pin RUNDLER_COMMIT)
[[ $commit =~ ^[0-9a-f]{40}$ ]] || { echo "FAIL: RUNDLER_COMMIT is not a full commit" >&2; exit 1; }
git() { command git -c "http.userAgent=$UA" "$@"; }

# The tag must still name the pinned commit (a lightweight tag: the tag's own id is the commit's).
named=$(git ls-remote "$repo" "refs/tags/$tag" "refs/tags/$tag^{}" | awk '{print $1}' | tail -n 1)
[ "$named" = "$commit" ] || { echo "FAIL: tag $tag names ${named:-nothing}, not $commit" >&2; exit 1; }

mkdir -p "$dir"
[ -z "$(ls -A "$dir")" ] || { echo "FAIL: $dir is not empty" >&2; exit 1; }
cd "$dir"
git init -q .
git remote add origin "$repo"
if [ "$tracer_only" = yes ]; then
  git sparse-checkout init --cone > /dev/null
  git sparse-checkout set crates/sim/tracer crates/types/src
fi
git fetch -q --depth 1 origin "$commit"
git checkout -q --detach FETCH_HEAD
[ "$(git rev-parse HEAD)" = "$commit" ] || { echo "FAIL: the checkout is not at $commit" >&2; exit 1; }

if [ "$tracer_only" = no ]; then
  # Only the submodules the build needs, with their own (forge finds forge-std for the v0_6 contracts in one of them). The spec-tests submodules use an ssh address and are not needed.
  git submodule update --init --depth 1 --recursive -- \
    crates/contracts/contracts/common/lib/forge-std \
    crates/contracts/contracts/v0_6/lib/account-abstraction crates/contracts/contracts/v0_6/lib/openzeppelin-contracts \
    crates/contracts/contracts/v0_7/lib/account-abstraction crates/contracts/contracts/v0_7/lib/openzeppelin-contracts \
    crates/contracts/contracts/v0_8/lib/account-abstraction crates/contracts/contracts/v0_9/lib/account-abstraction \
    crates/bindings/fastlz/fastlz
fi

if [ "$patch" = yes ]; then
  for p in "$HERE"/patches/*.diff; do
    git apply --check "$p"
    git apply "$p"
    echo "applied $(basename "$p")"
  done
fi
echo "rundler $tag at $commit in $dir (patches: $patch)"
