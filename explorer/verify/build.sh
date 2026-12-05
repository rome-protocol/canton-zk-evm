#!/bin/sh
# Builds the Verify check for WebAssembly, in its two builds, and puts the files where the explorer serves them from: explorer/public/verify/. The pages' build
# (`npm run build`) then copies them to dist/verify/. Needs Rust's wasm32-unknown-unknown target (`rustup target add wasm32-unknown-unknown`).
#   zk_explorer_verify.wasm        the PLONK check alone: what a block that is not in a STARK range downloads.
#   zk_explorer_verify_stark.wasm  the same with the STARK check in it (ZisK's STARK verifier, most of the size): what a block of a STARK range downloads.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out="$here/../public/verify"
built="$here/target/wasm32-unknown-unknown/release/zk_explorer_verify.wasm"
mkdir -p "$out"
cargo build --locked --release --target wasm32-unknown-unknown --manifest-path "$here/Cargo.toml"
cp "$built" "$out/zk_explorer_verify.wasm"
cargo build --locked --release --target wasm32-unknown-unknown --features stark --manifest-path "$here/Cargo.toml"
cp "$built" "$out/zk_explorer_verify_stark.wasm"
for f in zk_explorer_verify.wasm zk_explorer_verify_stark.wasm; do
  echo "explorer/public/verify/$f: $(wc -c < "$out/$f" | tr -d ' ') bytes"
done
