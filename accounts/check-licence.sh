#!/usr/bin/env bash
# The sources under src/ are Apache-2.0. They import only files beside them, and two Nexus files, NexusProxy.sol and lib/Initializable.sol (MIT, with the OpenZeppelin files NexusProxy imports, MIT).
# The EntryPoint (GPL-3.0) is imported by no source; tests load it from its artifact. Run deps.sh first.
set -euo pipefail
cd "$(dirname "$0")"
if grep -rnE '^\s*import\b' src | grep -vE '(from|import) "\./' | grep -vE 'import \{NexusProxy\} from "nexus/utils/NexusProxy.sol";' | grep -vE 'import \{INIT_SLOT\} from "nexus/lib/Initializable.sol";'; then
  echo "FAIL: a file under src/ imports a file that is not beside it (the only allowed outside imports are nexus/utils/NexusProxy.sol and nexus/lib/Initializable.sol)" >&2
  exit 1
fi
while IFS= read -r f; do
  [ "$(head -n 1 "$f")" = "// SPDX-License-Identifier: Apache-2.0" ] || { echo "FAIL: $f does not start with the Apache-2.0 identifier" >&2; exit 1; }
done < <(find src frames -name '*.sol' -o -name '*.yul')
# What the two outside imports bring in is MIT.
head -n 3 lib/nexus/LICENSE | grep -q 'MIT License' || { echo "FAIL: lib/nexus/LICENSE is not the MIT licence" >&2; exit 1; }
for f in lib/nexus/contracts/utils/NexusProxy.sol lib/nexus/contracts/lib/Initializable.sol lib/openzeppelin-contracts/contracts/proxy/Proxy.sol lib/openzeppelin-contracts/contracts/proxy/ERC1967/ERC1967Utils.sol; do
  [ "$(head -n 1 "$f")" = "// SPDX-License-Identifier: MIT" ] || { echo "FAIL: $f is not MIT" >&2; exit 1; }
done
echo "licence check: PASS"
