#!/usr/bin/env bash
# Tests audit-lock.sh's scan against a stand-in cargo-audit: a clean scan passes, a finding fails, and a scan that could not update, open or download
# the crates.io index fails even though cargo-audit itself exited 0.
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
dir="$(mktemp -d)"
trap 'rm -rf "$dir"' EXIT
mkdir "$dir/bin"
fake() { # fake <exit code> <text printed>
  printf '#!/bin/sh\necho "%s"\nexit %s\n' "$2" "$1" > "$dir/bin/cargo-audit"
  chmod +x "$dir/bin/cargo-audit"
}
run() { PATH="$dir/bin:$PATH" "$here/audit-lock.sh" scan Cargo.lock > "$dir/out" 2>&1; }

fake 0 "Scanning Cargo.lock for vulnerabilities"
run || { echo "FAIL: a clean scan must pass"; cat "$dir/out"; exit 1; }

fake 1 "error: 1 vulnerability found!"
if run; then echo "FAIL: a finding must fail the scan"; exit 1; fi

fake 0 "warning: couldn't update crates.io index: network is unreachable"
if run; then echo "FAIL: a scan that could not update the index must fail"; exit 1; fi
grep -q "yanked-crate check did not run" "$dir/out" || { echo "FAIL: the failure must say why"; exit 1; }

for text in "warning: couldn't open crates.io index: not a git repository" "warning: Failed to download crates.io index. Data may be missing or stale when checking for yanked packages."; do
  fake 0 "$text"
  if run; then echo "FAIL: a scan with '$text' must fail"; exit 1; fi
  grep -q "yanked-crate check did not run" "$dir/out" || { echo "FAIL: the failure must say why"; exit 1; }
done

fake 1 "warning: couldn't update crates.io index: network is unreachable"
if run; then echo "FAIL: both at once must fail"; exit 1; fi
echo "audit-lock.sh: all cases pass"
