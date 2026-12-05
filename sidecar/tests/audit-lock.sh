#!/usr/bin/env bash
# The supply-chain scan of a Cargo.lock, shared by the sidecar's and the explorer module's jobs, so the two cannot differ.
#
#   audit-lock.sh install        puts the pinned cargo-audit (checked against its SHA-256 before use) in $RUNNER_TEMP/bin and on the job's PATH.
#   audit-lock.sh scan <lock>    runs it on <lock> with warnings denied (an unmaintained, unsound or yanked crate fails like a vulnerability does).
#                                Run it from the sidecar folder: sidecar/.cargo/audit.toml, which names the one advisory ignored and why, is read from there.
#
# The yanked-crate check needs the crates.io index. When cargo-audit cannot update or open it, or fails to download it, it warns and goes on without that check, and the
# scan would pass without having looked for yanked crates: the scan fails on those warnings instead.
set -euo pipefail

case "${1:-}" in
  install)
    asset=cargo-audit-x86_64-unknown-linux-musl-v0.23.0
    curl -SLf --retry 3 -o "$RUNNER_TEMP/$asset.tgz" "https://github.com/rustsec/rustsec/releases/download/cargo-audit%2Fv0.23.0/$asset.tgz"
    echo "4f01c74ed84b2dffd0b1d37012a62cdf2a92c96e25bdf8eec7fcc0d4d3eb7811  $RUNNER_TEMP/$asset.tgz" | sha256sum -c -
    tar -xzf "$RUNNER_TEMP/$asset.tgz" -C "$RUNNER_TEMP"
    mkdir -p "$RUNNER_TEMP/bin"
    install -m 755 "$RUNNER_TEMP/$asset/cargo-audit" "$RUNNER_TEMP/bin/cargo-audit"
    echo "$RUNNER_TEMP/bin" >> "$GITHUB_PATH"
    ;;
  scan)
    lock="${2:?usage: audit-lock.sh scan <Cargo.lock>}"
    out="$(mktemp)"
    trap 'rm -f "$out"' EXIT
    status=0
    cargo-audit audit --file "$lock" --deny warnings > "$out" 2>&1 || status=$?
    cat "$out"
    if grep -qF -e "couldn't update crates.io index" -e "couldn't open crates.io index" -e "Failed to download crates.io index" "$out"; then
      echo "audit-lock.sh: cargo-audit could not update, open or download the crates.io index, so the yanked-crate check did not run. Failing instead of passing without it." >&2
      exit 1
    fi
    exit "$status"
    ;;
  *)
    echo "usage: audit-lock.sh install | scan <Cargo.lock>" >&2
    exit 2
    ;;
esac
