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

`keccak256/` is the keccak256 crate of leanVM (https://github.com/leanEthereum/leanVM, `crates/keccak256`, commit `9e2be15fa108cebd2b374f20e7e5955af6cacdbf`, tag bindings-v0.25.0), which `guest/leansphincs`'s `lean_sphincs` hashes with, with the change in `keccak256-9e2be15f-zisk-keccak.patch` applied (SHA-256 `83296c3bd45a349870faaba9c5614f7034768076ce78c0edf288486c65f81e1d`). The patch is the one whose cost was measured; its comment says "cost measurement only", and it is now the routing that ships: the cost test and the guest take this copy, and the numbers in `tests/leansphincs_cost/data/runs.csv` are for it. The only manifest that patches keccak256 is `tests/leansphincs_cost/guest/Cargo.toml`: this guest binary's manifest and lock do not name keccak256 (nothing in it uses it yet), and `guest/leansphincs` builds leanVM's crate from git, unchanged.

The change, in `src/lanes.rs` only, at the top of `permute` (the function every Keccak-f of the crate goes through):

- In the zkVM (`target_os = "zkvm"`, `target_vendor = "zisk"`) and for the one-state lane (`u64`), the permutation calls ZisK's `syscall_keccak_f` on the state in place, in the crate's own lane order. On any other target the function is the crate's own, unchanged.
- The patch's added lines have one `unsafe extern "C"` block and one `unsafe` call. The crate has unsafe code of its own (its AVX-512 and vector code), so the check is on the patch's added lines, not on the whole crate.

The copy is the crate's `src/` and the two licence files as published, with the patch applied, and a `Cargo.toml` that is the crate's with its workspace settings written out (the version and edition of leanVM's `[workspace.package]`) and its `[lints]`, `[dev-dependencies]` and `[[bench]]` left out; its benchmark folder is not copied. One more change, to `src/lib.rs`: a closure of the crate's own tests (the one that searches a nonce, three lines) has a new name, `probe`, because secret scanners read its old name followed by an assignment as a credential assignment. It is test code: no line the cost test builds changes. `tests/libcrux_sha3_vendor.sh` (run by CI) makes the copy again from leanVM at that commit and the patch, and fails on any difference, on a patch that is not the measured one, on a third line with `unsafe` among the added lines, on any manifest but the cost test's that patches keccak256, and on a lock that has keccak256 other than as the check says (`guest/leansphincs`'s locks: from git at that commit; the cost test's lock: the patch). It does not require the arm's `cfg` to be libcrux-sha3's: the cost test's count of 920 Keccak-f calls a check shows that the routing is on in the zkVM.

The crate has no licence field: leanVM's repository carries `LICENSE-MIT` and `LICENSE-APACHE` at its top, and both are in the folder. `NOTICE` at the root of the repository names the modified file.

