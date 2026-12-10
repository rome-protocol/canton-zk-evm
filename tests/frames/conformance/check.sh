#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
# The fixtures this folder holds are the files their manifests record: the sample of the port's fixtures (sample/SHA256SUMS, each file one of the fill's own) and the filled
# adapter vectors (ar/MANIFEST.sha256, written by ar/rules.py). Every file listed is there with its hash, and no other .json file is in either folder. The invalid blocks
# (blocks/) are checked by the node's test, which builds them again.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
check() { # DIR LISTFILE LISTBASE
  local dir=$1 list=$2 base=$3 want have
  ( cd "$dir" && sha256sum -c "$list" > /dev/null ) || { ( cd "$dir" && sha256sum -c "$list" ) >&2; exit 1; }
  want=$(cut -d' ' -f3 "$dir/$list" | LC_ALL=C sort)
  have=$(cd "$dir/$base" && find . -name '*.json' | sed 's|^\./||' | LC_ALL=C sort)
  [ "$want" = "$have" ] || { echo "the files of $dir/$base are not the ones $list lists" >&2; diff <(echo "$want") <(echo "$have") >&2; exit 1; }
}
check "$here/sample" SHA256SUMS .
echo "sample: ok"
# The adapter vectors' manifest names paths relative to ar/fixtures.
( cd "$here/ar/fixtures" && sha256sum -c ../MANIFEST.sha256 > /dev/null ) || { ( cd "$here/ar/fixtures" && sha256sum -c ../MANIFEST.sha256 ) >&2; exit 1; }
want=$(cut -d' ' -f3 "$here/ar/MANIFEST.sha256" | LC_ALL=C sort)
have=$(cd "$here/ar/fixtures" && find . -name '*.json' | sed 's|^\./||' | LC_ALL=C sort)
[ "$want" = "$have" ] || { echo "the files of ar/fixtures are not the ones ar/MANIFEST.sha256 lists" >&2; diff <(echo "$want") <(echo "$have") >&2; exit 1; }
echo "ar: ok"
