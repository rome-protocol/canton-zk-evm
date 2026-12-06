#!/usr/bin/env bash
# Puts each test dependency named in PINS into lib/<name> at exactly its pinned commit, and fails if a folder holds another commit.
set -euo pipefail
cd "$(dirname "$0")"
while IFS='=' read -r key value; do
  [[ $key == DEP_* ]] || continue
  name=${key#DEP_}; url=${value%@*}; commit=${value##*@}
  [[ $commit =~ ^[0-9a-f]{40}$ ]] || { echo "FAIL: $name is not pinned to a full commit" >&2; exit 1; }
  if [ ! -d "lib/$name/.git" ]; then
    mkdir -p "lib/$name"
    git -C "lib/$name" init -q
    git -C "lib/$name" remote add origin "$url"
    git -c http.userAgent="Rome Protocol rome@romeprotocol.com" -C "lib/$name" fetch -q --depth 1 origin "$commit"
    git -C "lib/$name" checkout -q --detach FETCH_HEAD
  fi
  [ "$(git -C "lib/$name" rev-parse HEAD)" = "$commit" ] || { echo "FAIL: lib/$name is not at $commit" >&2; exit 1; }
done < PINS
