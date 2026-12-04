#!/usr/bin/env bash
# The sources under src/ are Apache-2.0 and declare their own interfaces: they import no T-REX, ONCHAINID or OpenZeppelin file
# (T-REX and ONCHAINID are GPL-3.0): a source imports only files beside it, and every file says Apache-2.0 on its first line.
set -euo pipefail
cd "$(dirname "$0")"
if grep -rnE '^\s*import\b' src | grep -vE '(from|import) "\./'; then
  echo "FAIL: a file under src/ imports a file that is not in src/; rwa/ sources declare their own interfaces" >&2
  exit 1
fi
while IFS= read -r f; do
  [ "$(head -n 1 "$f")" = "// SPDX-License-Identifier: Apache-2.0" ] || { echo "FAIL: $f does not start with the Apache-2.0 identifier" >&2; exit 1; }
done < <(find src -name '*.sol')
