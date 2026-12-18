# leansphincs

A WebAssembly leanSPHINCS (160-bit) signer for a quantum account: key generation, signing and verification, behind a plain C interface. It is the scheme Ethereum's EIP-8141 verifies at address `0x81a3`, with the parameters of the verifier crate in `guest/leansphincs`. **It is not wired into the Snap yet**: nothing in the Snap imports it, and the Snap's manifest, permissions and bundle are unchanged.

No JavaScript or WebAssembly signer exists upstream (leanVM's bindings are native only), so this crate builds `lean_sphincs`'s own key generation and signing for `wasm32-unknown-unknown`. It adds no hash and no randomness: `lean_sphincs` does all of the scheme's work, and signing is deterministic.

## The pin

`lean_sphincs` from leanVM at `9e2be15fa108cebd2b374f20e7e5955af6cacdbf` (tag `bindings-v0.25.0`), default features (key generation and signing need `std`). It is the rev of `guest/leansphincs`; if that rev moves, this one follows. Rust 1.96.0 (`rust-toolchain.toml`: leanVM's `keccak256` needs a toolchain that has `cfg_select!`).

`guest/leansphincs/tests/data/known_answer.hex` (the verifier crate's copy, which the tests here read) is leanVM's `crates/lean_sphincs/tests/lean_sphincs/known_answer.hex` at the pin, byte for byte (git blob `a0acc78e13bb1fadbbaabbd7e8666ca4f90b16c8`): line 1 is the public key of the seed `S[i] = 37 i + 11`, line 2 its signature of `m[i] = 7 i + 3`. Copyright (c) 2026 leanEthereum, licensed under MIT or Apache-2.0 at your option; the repository's NOTICE records it.

## The interface

Sizes are fixed: seed 32, public key 40, message 40, signature 6,772 bytes. The message is the EIP-8141 signing hash (SHAKE256/320), computed elsewhere; the module signs the 40 bytes it is given.

The module has no imports and defines exactly `memory`, `alloc`, `dealloc`, `keygen`, `sign`, `verify`, `free_key` and `signature_limit` (rustc also lists its two memory-layout constants, `__data_end` and `__heap_base`, for every wasm32 cdylib):

| Export | Does |
|---|---|
| `alloc(len)`, `dealloc(ptr, len)` | Room in the module's memory for an input or an output. |
| `keygen(seed_ptr, pk_out_ptr)` | Writes the 40-byte public key and returns the key's handle. |
| `sign(handle, msg_ptr, sig_out_ptr)` | Writes the 6,772-byte signature. |
| `verify(pk_ptr, msg_ptr, sig_ptr)` | 1 or 0. |
| `free_key(handle)` | Drops the key; `lean_sphincs` wipes the seed (best effort). |
| `signature_limit()` | `lean_sphincs::SIGNATURE_LIMIT`. |

`../src/leansphincs.ts` is the loader and the whole of the JavaScript surface:

```ts
loadLeanSphincs(wasm: BufferSource): Promise<LeanSphincs>
interface LeanSphincs { signatureLimit: number; keygen(seed: Uint8Array): Signer; verify(publicKey, message, signature): boolean }
interface Signer { publicKey: Uint8Array; sign(message: Uint8Array): Uint8Array; free(): void }
```

Lengths are checked once, in the loader: `keygen` and `sign` throw a `RangeError` for a wrong length, and `verify` returns `false`. `sign` after `free` throws.

## State

A `Signer` is the state of one key: the whole expanded key (41,244 bytes: the kept top tree's 2,047 nodes of 20 bytes, 40,940 bytes; the 10 surrogates and the root, 220 bytes; SK.seed, SK.prf and PK.seed, 84 bytes) in the module's memory, one per key, with no global. Signing does not change it, so there is no next state to carry: the same message gives the same signature, and the state signs again as it is. The state's serialized form is the 32-byte seed, as in leanVM's own binding, and restoring it is `keygen(seed)` (the key's whole secret is that seed; the expanded key cannot be serialized without re-coding the signer).

## The limit

A key takes at most **130,687** signing requests: `pub const SIGNATURE_LIMIT: u64 = 130_687;` in `crates/lean_sphincs/src/lib.rs` line 51 at the pin, exposed as `signatureLimit`. It counts requests, not distinct messages: a repeat counts. The module does not count; counting signatures per key belongs to the Snap's wiring.

## Build and test

```
cargo test --locked        # the exported functions against the known answer and lean_sphincs itself
./build.sh                 # dist/leansphincs.wasm (not committed)
LEANSPHINCS_WASM_REQUIRED=1 LEANSPHINCS_WASM=$PWD/leansphincs/dist/leansphincs.wasm npx vitest run test/leansphincs.test.ts   # from ../, in Node
```

The Node tests skip unless `LEANSPHINCS_WASM` is set; with `LEANSPHINCS_WASM_REQUIRED=1` a missing file fails. Seeds and messages are derived, never literal: `S[i] = 37 i + 11`, `m_j[i] = (7 i + 3 + j) mod 256`, so `m_0` is the known-answer message.

| Test | Checks |
|---|---|
| N1 (native) | The known-answer seed gives line 1, `m_0` gives line 2, and `lean_sphincs::verify` accepts them. |
| N2 | One bit flipped at the first, middle or last byte of the message or the signature: verify gives 0. |
| N3 | One handle signs `m_1` to `m_10`; each signature equals `lean_sphincs::sign` and verifies; `m_0` still gives line 2. |
| N4 | `signature_limit()` is 130,687. |
| W1 (Node, the built file) | No imports; exactly the eight names (and the two layout constants); `signatureLimit` is 130687. |
| W2 | The built module's public key and signature equal lines 1 and 2, and its `verify` accepts them. With N1 this is the native cross-check: signing is deterministic, so these are the native bytes at the pin. |
| W3 | The flips of N2, and in the public key, give `false`. |
| W4 | As N3, each signature checked by the module's `verify`. |
| W5 | Seeds of 0, 31 and 33 bytes and messages of 39 and 41 throw `RangeError`; wrong-length keys, messages and signatures verify `false`; `sign` after `free` throws. |

## Measurements

Node 22.24.0 on a 64-bit Linux x86 build machine; the file built by `./build.sh` (release, opt-level 3, LTO).

| | |
|---|---|
| `leansphincs.wasm` | 58,554 bytes raw, 25,605 bytes with `gzip -9` |
| `keygen` | median of 10: 336.5 ms (330 to 473 ms) |
| `sign` | median of 10 (`m_0` to `m_9`, one key): 45.1 ms (43 to 51 ms) |
| State of one key | 41,244 bytes (from the types) |
| Linear memory | 1,114,112 bytes after load; 6,815,744 after `keygen`; 6,815,744 after 10 signatures (WebAssembly memory does not shrink, so the figure after `keygen` is the high-water mark of building the tree) |
