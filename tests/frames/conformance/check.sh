#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
# The sample of the port's fixtures is what SHA256SUMS records: every file listed is there and has its hash, and no other .json file is in the folder.
set -euo pipefail
cd "$(dirname "$0")/sample"
sha256sum -c SHA256SUMS
want=$(cut -d' ' -f3 SHA256SUMS | LC_ALL=C sort)
have=$(find . -name '*.json' | sed 's|^\./||' | LC_ALL=C sort)
[ "$want" = "$have" ] || { echo "the sample's files are not the ones SHA256SUMS lists" >&2; diff <(echo "$want") <(echo "$have") >&2; exit 1; }
echo "sample: ok"
