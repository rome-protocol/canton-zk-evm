#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
# The port's fixtures (tests/frames/eels/fixtures, the .tar.xz archives of the fill) unpacked for the engines' replay.
#
#   tests/frames/conformance/full.sh OUT      unpacks them into OUT (blockchain_tests/ and state_tests/, the layout of a fill) and prints the number of cases that must replay
#
# The archives must hold exactly the files of the port's manifest (pack.py verify), and the manifest must be the one `full.count` was made for: the count is how many cases
# each engine replays from them, with none skipped. When the port's fixtures change, replay them in both engines and record the new manifest hash and count in `full.count`.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
out=${1:?usage: full.sh OUT}
python3 -I "$root/tests/frames/eels/pack.py" verify >&2
python3 -I "$root/tests/frames/eels/pack.py" unpack "$out" >&2
read -r pinned count < "$here/full.count"
have=$(sha256sum "$root/tests/frames/eels/fixtures/MANIFEST.sha256" | cut -d' ' -f1)
[ "$have" = "$pinned" ] || { echo "the port's fixtures (manifest $have) are not the ones full.count was made for ($pinned): replay them in both engines and record the new hash and count" >&2; exit 1; }
echo "$count"
