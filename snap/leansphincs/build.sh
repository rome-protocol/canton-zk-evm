#!/bin/sh
# Builds the leanSPHINCS signer for WebAssembly and puts it at snap/leansphincs/dist/leansphincs.wasm (not committed). Run it in this folder, so that
# rustup reads rust-toolchain.toml (channel and the wasm32-unknown-unknown target).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$here/dist"
cargo build --locked --release --target wasm32-unknown-unknown --manifest-path "$here/Cargo.toml"
cp "$here/target/wasm32-unknown-unknown/release/ostia_leansphincs_signer.wasm" "$here/dist/leansphincs.wasm"
echo "snap/leansphincs/dist/leansphincs.wasm: $(wc -c < "$here/dist/leansphincs.wasm" | tr -d ' ') bytes"
