# Temporary copy of the ML-DSA core crate

`src/` and `vectors/mldsa.json` are a snapshot of `guest/mldsa` (the crate that holds the EIP-8355 input, the gas, the check and the activation rule),
taken before that crate was merged, with the same API. The node's `Cargo.toml` points here only until it merges.

When `guest/mldsa` is on `main`: delete this folder, point `ostia-mldsa` in `../Cargo.toml` at `../guest/mldsa`, and point `../tests/vectors.rs` at its `vectors/mldsa.json`.
