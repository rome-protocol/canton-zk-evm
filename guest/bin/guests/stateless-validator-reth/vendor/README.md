# vendor

`libcrux-sha3/` is libcrux-sha3 0.0.12 as published on crates.io (SHA-256 `90b0cf80f6519037036d7a6ccfb9e0e38364584f185c03ee53a09f593578fa32`), with the change in `libcrux-sha3-0.0.12-zisk-keccak.patch` applied. This guest's `Cargo.toml` takes it with `[patch.crates-io]`; no other crate in the repository does, so the node and the ML-DSA crate's own builds use the crates.io crate.

The change, in `src/generic_keccak.rs` and `src/lib.rs`:

- In the zkVM (the target the guest ELF is built for), `keccakf1600` of the portable one-lane state of 64-bit words calls ZisK's `syscall_keccak_f`, which ZisK's keccak-f accelerator runs. On any other target the function is the crate's own, unchanged.
- The one `unsafe` block is that call (the extern block it goes through is declared in it). `#![forbid(unsafe_code)]` of the crate's root is now `#![deny(unsafe_code)]`, because `forbid` cannot be relaxed for one function; the one function has `#[allow(unsafe_code)]`, so the compiler still refuses any other unsafe code.

`tests/libcrux_sha3_vendor.sh` (run by CI) makes the copy again from the crates.io file and the patch and fails on any difference, on a second unsafe block, and on any other manifest or lock in the repository that patches libcrux-sha3. `tests/keccak_route_zisk.sh` runs the routed function, the crate's own function and the accelerator on the same states in ZisK's emulator, and the known-answer, ML-DSA and NIST vectors through the routed and the plain build. See `../../../../README.md` ("libcrux-sha3's Keccak-f").

The crate is Apache-2.0 (its `Cargo.toml`); `NOTICE` at the root of the repository names the modified files.

`sha2/` is sha2 0.11.0 as published on crates.io (SHA-256 `446ba717509524cb3f22f17ecc096f10f4822d76ab5c0b9822c5f9c284e825f4`), with the change in `sha2-0.11.0-zisk-sha256.patch` applied. This guest's `Cargo.toml` takes it with `[patch.crates-io]`; it meets only requirements of sha2 0.11 (the one slh-dsa has), so the guest's other users of sha2 (0.10.9) keep the crates.io crate and nothing in the guest takes this copy until slh-dsa is added. No other crate in the repository patches sha2.

The change, in `src/sha256.rs` only:

- A first arm of the crate's `cfg_if`, for the zkVM (the target the guest ELF is built for, the same `cfg` as libcrux-sha3's patch): the compression of each 64-byte block calls ZisK's `syscall_sha256_f`, which ZisK's SHA-256 accelerator runs. On any other target the crate's own backend is chosen, unchanged.
- The two `unsafe` lines are the extern declaration of that one function and the call; the arguments are two arrays of 64-bit words that the arm builds on its own stack, so the 8-byte alignment the accelerator asks for holds.

`tests/libcrux_sha3_vendor.sh` (run by CI) checks this copy like libcrux-sha3's: the crates.io file plus the patch, byte for byte; two `unsafe` lines among the patch's added lines; the arm's `cfg` is libcrux-sha3's; the arm is the one whose cost was measured (`tests/slhdsa_cost/patch/sha2-0.11.0-sha256f.patch`); no other manifest patches sha2; every other lock holds sha2 from crates.io; this binary's lock holds sha2 0.10.9 from crates.io and 0.11.0 as the patch. `tests/keccak_route_zisk.sh` (SHA-256 parts 1 and 2) runs the crate's own compression, the routed copy and the accelerator on the same states and blocks, and NIST's SHA2-256 known answers through the routed and the plain build, in ZisK's emulator.

The crate is MIT OR Apache-2.0 (its `Cargo.toml`); `NOTICE` at the root of the repository names the modified file.
