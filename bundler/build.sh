#!/usr/bin/env bash
# Builds the Rundler image: the pinned release plus bundler/patches. Heavy (a full Rust build): run it on the build VM, never on a laptop.
#   build.sh [image-name]      default name: ostia-rundler:<RUNDLER_TAG>-ostia
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/.." && pwd)
pin() { sed -n "s/^$1=//p" "$HERE/PINS"; }
rootpin() { sed -n "s/^$1=//p" "$ROOT/PINS"; }
name=${1:-ostia-rundler:$(pin RUNDLER_TAG)-ostia}
src=$(mktemp -d)
trap 'rm -rf "$src"' EXIT
"$HERE/fetch.sh" "$src/rundler"
docker build -f "$HERE/Dockerfile" --build-context "tests=$HERE/test" \
  --build-arg "BUILD_IMAGE=$(pin BUNDLER_BUILD_IMAGE)" --build-arg "RUNTIME_IMAGE=$(pin BUNDLER_RUNTIME_IMAGE)" \
  --build-arg "NODE_VERSION=$(rootpin NODE_VERSION)" --build-arg "NODE_SHA256=$(rootpin NODE_SHA256)" \
  --build-arg "YARN_VERSION=$(pin YARN_VERSION)" --build-arg "YARN_SHA256=$(pin YARN_SHA256)" \
  --build-arg "FORGE_VERSION=$(pin FORGE_VERSION)" --build-arg "FORGE_SHA256=$(pin FORGE_LINUX_AMD64_SHA256)" \
  -t "$name" "$src/rundler"
echo "built $name"
