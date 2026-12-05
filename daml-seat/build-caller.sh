#!/usr/bin/env bash
# TEST ONLY. Builds the stand-in caller (caller/) against dist/ostia-seat-external.dar with the toolchain in PINS, for the three-participant
# test. Run build.sh external first. Prints nothing on stdout; writes dist/ostia-seat-test-caller.dar.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
: "${SDK_VERSION:?set SDK_VERSION}"
b=$here/build/caller
rm -rf "$b"; mkdir -p "$b"
cp -r "$here/caller/src" "$b/src"
sed "s|__SDK__|$SDK_VERSION|; s|__TARGET__|${TARGET:-2.4}|; s|__SEAT_DAR__|$here/dist/ostia-seat-external.dar|" "$here/caller/daml.yaml" > "$b/daml.yaml"
(cd "$b" && dpm build -o "$here/dist/ostia-seat-test-caller.dar")
