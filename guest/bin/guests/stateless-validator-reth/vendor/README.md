# vendor

`libcrux-sha3/` is libcrux-sha3 0.0.12 as published on crates.io (SHA-256 `90b0cf80f6519037036d7a6ccfb9e0e38364584f185c03ee53a09f593578fa32`), with the change in `libcrux-sha3-0.0.12-zisk-keccak.patch` applied. This guest's `Cargo.toml` takes it with `[patch.crates-io]`; no other crate in the repository does, so the node and the ML-DSA crate's own builds use the crates.io crate.

The change, in `src/generic_keccak.rs` and `src/lib.rs`:

- In the zkVM (the target the guest ELF is built for), `keccakf1600` of the portable one-lane state of 64-bit words calls ZisK's `syscall_keccak_f`, which ZisK's keccak-f accelerator runs. On any other target the function is the crate's own, unchanged.
- The one `unsafe` block is that call (the extern block it goes through is declared in it). `#![forbid(unsafe_code)]` of the crate's root is now `#![deny(unsafe_code)]`, because `forbid` cannot be relaxed for one function; the one function has `#[allow(unsafe_code)]`, so the compiler still refuses any other unsafe code.

`tests/libcrux_sha3_vendor.sh` (run by CI) makes the copy again from the crates.io file and the patch and fails on any difference, on a second unsafe block, and on any other manifest or lock in the repository that patches libcrux-sha3. `tests/keccak_route_zisk.sh` runs the routed function, the crate's own function and the accelerator on the same states in ZisK's emulator, and the known-answer, ML-DSA and NIST vectors through the routed and the plain build. See `../../../../README.md` ("libcrux-sha3's Keccak-f").

The crate is Apache-2.0 (its `Cargo.toml`); `NOTICE` at the root of the repository names the modified files.
