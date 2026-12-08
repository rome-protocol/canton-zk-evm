#!/usr/bin/env bash
# Build the stub-form DAR, then run the Daml Script tests (test/) against it in memory. SDK_VERSION and TARGET pick another toolchain
# than daml.yaml's (the pinned one is DAML_SDK_VERSION and DAML_TARGET in PINS). The stand-in caller (caller/src) is compiled inside the
# test package, so the tests and the three-participant test use one source for it.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
"$here/build.sh" stub
t=$here/build/test
rm -rf "$t"; mkdir -p "$t"
cp -r "$here/test/src" "$t/src"
cp -r "$here/caller/src/." "$t/src/"
sed "s|__DAR__|$here/dist/ostia-seat-stub.dar|" "$here/test/daml.yaml" > "$t/daml.yaml"
if [ -n "${SDK_VERSION:-}" ]; then
  sed -i.bak "s|^sdk-version:.*|sdk-version: $SDK_VERSION|; s|--target=2.1|--target=${TARGET:-2.4}|" "$t/daml.yaml"
  rm -f "$t/daml.yaml.bak"
fi
# shellcheck disable=SC2086  # DAML_TEST_ARGS is a list of flags, e.g. --show-coverage (daml/coverage/README.md)
(cd "$t" && dpm test ${DAML_TEST_ARGS:-})
