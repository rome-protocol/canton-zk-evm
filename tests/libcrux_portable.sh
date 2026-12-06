#!/usr/bin/env bash
# prover/check-libcrux-portable.sh on made-up target folders: it passes only where the libcrux build scripts left no SIMD cfg, and has something to read.
set -euo pipefail
HERE=$(cd "$(dirname "$0")/.." && pwd)
CHECK=$HERE/prover/check-libcrux-portable.sh
fail() { echo "FAIL: $*" >&2; exit 1; }
WORK=$(mktemp -d); trap 'rm -rf "$WORK"' EXIT
# out DIR CRATE [LINE]: a build script output of CRATE in DIR/release/build.
out() { mkdir -p "$1/release/build/$2-0123456789abcdef"; printf '%s\n' 'cargo:rerun-if-changed=build.rs' ${3:+"$3"} > "$1/release/build/$2-0123456789abcdef/output"; }
good() { for c in libcrux-ml-dsa libcrux-sha3 libcrux-intrinsics libcrux-secrets; do out "$1" "$c"; done; }

good "$WORK/ok"
"$CHECK" "$WORK/ok" >/dev/null || fail "a target folder with no SIMD cfg was refused"

good "$WORK/simd256"; out "$WORK/simd256" libcrux-ml-dsa 'cargo:rustc-cfg=feature="simd256"'
rc=0; msg=$("$CHECK" "$WORK/simd256" 2>&1) || rc=$?
[ "$rc" -ne 0 ] || fail "simd256 in the libcrux-ml-dsa output was accepted"
grep -q 'simd256' <<<"$msg" || fail "no reason given for simd256: $msg"

good "$WORK/simd128"; out "$WORK/simd128" libcrux-intrinsics 'cargo:rustc-cfg=feature="simd128"'
"$CHECK" "$WORK/simd128" >/dev/null 2>&1 && fail "simd128 in the libcrux-intrinsics output was accepted"

# one SIMD output among several (another profile's build) is enough to refuse
good "$WORK/two"; mkdir -p "$WORK/two/debug/build/libcrux-sha3-fedcba9876543210"
printf '%s\n' 'cargo:rustc-cfg=feature="simd256"' > "$WORK/two/debug/build/libcrux-sha3-fedcba9876543210/output"
"$CHECK" "$WORK/two" >/dev/null 2>&1 && fail "a SIMD output of another profile was accepted"

# nothing to read: no libcrux-ml-dsa output at all (the check must not pass on an empty folder), or no folder
mkdir -p "$WORK/empty/release/build"
"$CHECK" "$WORK/empty" >/dev/null 2>&1 && fail "an empty target folder passed"
good "$WORK/nomldsa"; rm -r "$WORK"/nomldsa/release/build/libcrux-ml-dsa-*
msg=$("$CHECK" "$WORK/nomldsa" 2>&1) && fail "a target folder with no libcrux-ml-dsa output passed"
grep -q 'libcrux-ml-dsa' <<<"$msg" || fail "no reason given for the missing output: $msg"
"$CHECK" "$WORK/none" >/dev/null 2>&1 && fail "a missing folder passed"
# a crate whose name only starts with libcrux-ml-dsa is not libcrux-ml-dsa
good "$WORK/prefix"; rm -r "$WORK"/prefix/release/build/libcrux-ml-dsa-*; out "$WORK/prefix" libcrux-ml-dsa-extra
"$CHECK" "$WORK/prefix" >/dev/null 2>&1 && fail "libcrux-ml-dsa-extra was taken for libcrux-ml-dsa"
echo "libcrux portable check: ok"
