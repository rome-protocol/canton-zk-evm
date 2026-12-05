#!/usr/bin/env bash
# Build the DAR in one of its two forms. The only difference is the Ostia.SeatSidecar module (sidecar/<form>.daml).
#   build.sh stub      the form the Daml Script tests run against: the sidecar's answers come from a small table. It builds with the
#                      sdk-version and target of daml.yaml, or with SDK_VERSION and TARGET if given (as for external).
#   build.sh external  the form a Canton node runs: Ostia.SeatSidecar calls DA.ExternalCall. It needs a Daml toolchain that has
#                      DA.ExternalCall; give it with SDK_VERSION (and optionally TARGET, default 2.4: the first Daml-LF version with the
#                      external call). network/canton/build-dar.sh does this for canton-zk-evm with the toolchain pinned in PINS.
# Writes dist/ostia-seat-<form>.dar. The stub form's package is named ostia-seat-stub, so it can never be mistaken for, or loaded in
# place of, the real one. The build happens in a copy under build/, so the sources stay clean.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
form=${1:?usage: build.sh stub|external}
b=$here/build/$form
rm -rf "$b"; mkdir -p "$b" "$here/dist"
cp -r "$here/src" "$b/src"
cp "$here/sidecar/$form.daml" "$b/src/Ostia/SeatSidecar.daml"
cp "$here/daml.yaml" "$b/daml.yaml"
if [ "$form" = stub ]; then
  sed -i.bak "s|^name: ostia-seat\$|name: ostia-seat-stub|" "$b/daml.yaml"
fi
if [ "$form" = external ]; then
  sed -i.bak "s|^sdk-version:.*|sdk-version: ${SDK_VERSION:?external form needs SDK_VERSION}|; s|--target=2.1|--target=${TARGET:-2.4}|" "$b/daml.yaml"
elif [ -n "${SDK_VERSION:-}" ]; then
  sed -i.bak "s|^sdk-version:.*|sdk-version: $SDK_VERSION|; s|--target=2.1|--target=${TARGET:-2.4}|" "$b/daml.yaml"
fi
rm -f "$b/daml.yaml.bak"
(cd "$b" && dpm build -o "$here/dist/ostia-seat-$form.dar")
