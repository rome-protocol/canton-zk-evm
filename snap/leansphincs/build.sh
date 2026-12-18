#!/bin/sh
# Builds the leanSPHINCS signer for WebAssembly and puts it at snap/leansphincs/dist/leansphincs.wasm (not committed). It runs from this folder, where
# rustup reads rust-toolchain.toml (channel and the wasm32-unknown-unknown target).
set -eu
cd "$(dirname "$0")"
mkdir -p dist
cargo build --locked --release --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/ostia_leansphincs_signer.wasm dist/leansphincs.wasm
echo "snap/leansphincs/dist/leansphincs.wasm: $(wc -c < dist/leansphincs.wasm | tr -d ' ') bytes"
