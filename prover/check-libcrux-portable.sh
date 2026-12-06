#!/usr/bin/env bash
# Checks that libcrux was built on its one portable path: no SIMD cfg in the output of any libcrux-* build script under TARGET_DIR/*/build (or TARGET_DIR/build).
#   check-libcrux-portable.sh TARGET_DIR
# libcrux-ml-dsa, -sha3 and -intrinsics turn their SIMD code on from build.rs (a compiler cfg, `cargo:rustc-cfg=feature="simd256"` on x86_64 and simd128 on
# aarch64) unless LIBCRUX_DISABLE_SIMD128=1 and LIBCRUX_DISABLE_SIMD256=1 are set, and `cargo tree -e features` cannot show that. The output files can.
set -euo pipefail
[ $# -eq 1 ] || { echo "usage: $0 TARGET_DIR" >&2; exit 64; }
fail() { echo "FAIL: $*" >&2; exit 1; }
[ -d "$1" ] || fail "no target folder $1"
outputs=$(find "$1" -path '*/build/libcrux-*/output' -type f | sort)
for c in libcrux-ml-dsa libcrux-sha3 libcrux-intrinsics; do
  grep -q "/build/$c-[0-9a-f]*/output\$" <<<"$outputs" || fail "no build script output of $c under $1 (the check has nothing to read: build first, with the build scripts run)"
done
while read -r f; do
  if grep -q simd "$f"; then echo "FAIL: $f turns on SIMD code:" >&2; grep simd "$f" >&2; exit 1; fi
done <<<"$outputs"
echo "libcrux: $(wc -l <<<"$outputs" | tr -d ' ') build script outputs under $1, none turns on SIMD code"
