# Temporary copy of the ML-DSA core crate

`src/` and `vectors/mldsa.json` are a snapshot of `guest/mldsa` (the crate that holds the EIP-8355 input, the gas, the check and the activation rule),
taken before that crate was merged, with the same API. The node's `Cargo.toml` points here only until it merges.

When `guest/mldsa` is on `main`: delete this folder and point `ostia-mldsa` in `../Cargo.toml` at `../guest/mldsa`. The image builds from the `node/` context, so the
Docker context (in `../Dockerfile` and `.github/workflows/node.yml`) must widen to include `guest/mldsa`, and `guest/mldsa/**` goes into the workflow's `paths`.
The vectors path moves from `stub-mldsa/vectors/mldsa.json` to `guest/mldsa/vectors/mldsa.json` in `../src/evm.rs` (the `include_str!`) and in `../tests/chain.sh` (`VECTORS`).
