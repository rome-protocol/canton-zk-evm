# ostia-leansphincs

The leanSPHINCS verifier, in the 160-bit set that Ethereum's EIP-8141 verifier at `0x81a3` takes: a 40-byte public key, a 40-byte message, a 6,772-byte signature (n = 20, Keccak-256, WOTS+C and FORS in a three-layer hypertree, 920 Keccak-f permutations a check). It wraps `lean_sphincs` of leanVM (https://github.com/leanEthereum/leanVM) and adds nothing to the scheme.

Nothing here is wired into the node or the guest binary yet: this crate is the check, its tests and its measured cost.

## Public items

- `verify(key: &[u8], message: &[u8], signature: &[u8]) -> bool`: false unless the three have exactly 40, 40 and 6,772 bytes; otherwise leanVM's `verify` on them, the message unchanged. It allocates nothing.
- `claim::verify_claim(input: &[u8]) -> bool`: the claim of `0x81a3`, `0x28 0x28 || key || message || signature`, 6,854 bytes, the one place that knows this form (see below).
- `PUB_KEY_SIZE`, `MESSAGE_LEN`, `SIG_SIZE`: leanVM's own constants, re-exported.

## The pin

`lean_sphincs` is taken from git, with default features off (no signer, no `std`, no allocation), at leanVM commit `9e2be15fa108cebd2b374f20e7e5955af6cacdbf` (tag `bindings-v0.25.0`). That is the rev the Hegota devnet-1 build of an Ethereum execution client pins. Against the rev `465a2ebbd5333012253fdf8265acd94eba98f2f4` the cost was first measured at, `verify`, `from_bytes`, every constant, the hashing, FORS and WOTS+C code, the Keccak-f code and the known-answer and reject files are identical; the reference file differs in its header line only. The cost is measured again at this rev. Moving the pin is one line in `Cargo.toml` (and the lock, the vendored folder and `tests/data`); measure again if the new rev changes `verify` or a parameter.

The crate has its own `rust-toolchain.toml` (1.96.0): leanVM's `keccak256` uses `cfg_select!`, which is stable from Rust 1.95, and the repository's toolchain is 1.94.1.

## The claim

`claim.rs` follows the form of EIP-8141's pull request 12932 (the 160-bit set), which the execution clients' Hegota devnet-1 runs: the claim is exactly 6,854 bytes and starts with the length bytes `0x28 0x28`. The pull request was merged on 2026-12-21; the 144-bit row (`0x24 0x20`, 5,716 bytes) is the earlier draft, which no 160-bit check can take, and `verify_claim` refuses it. When the EIP settles, this module is the only place that changes.

## Vectors (`tests/data`)

The first three are leanVM's own files at the pin (`crates/lean_sphincs/tests/lean_sphincs/*.hex`), copied byte for byte (`git hash-object` is the blob id at that commit). Copyright (c) 2026 leanEthereum, licensed under MIT or Apache-2.0 at your option; the licence texts are in `guest/bin/guests/stateless-validator-reth/vendor/keccak256/` and the repository's NOTICE records this:

| File | SHA-256 | Git blob | Holds |
|---|---|---|---|
| tests/data/known_answer.hex | `36de3fc35da014653adf9b31152243c7a0dabe196dcc70dacf3cbe67e3893b3a` | `a0acc78e13bb1fadbbaabbd7e8666ca4f90b16c8` | the key of seed S[i] = 37 i + 11 and its signature of the message m[i] = 7 i + 3 (the message is derived, not in the file) |
| tests/data/known_answer_rejects.hex | `f8a787435bfbe20b252699babeb5f7d7b42491e3306552e96cc5e0b08161b1e6` | `c305d1429ab77a106bab4900bb59bc2919f99f2e` | 21 inputs, each the known answer with one field changed; all refused |
| tests/data/reference.hex | `cf20ff08b7939f8d2d4aae5183ce1bfcb8e8c74375d760284b37284c140893cb` | `f645a1b06a46a6c2ad9dcace2207b427807b190f` | 37 answers of the reference implementation (ethereum/lean-sphincs): 10 accepted, 27 refused |
| tests/data/eip8141-mixed-signatures.json | `53fb15a8025ff9d513bf3f8008b9277e703a70e23294aa2685b72d317fb6b32e` | `85dfea4b98a204fd591b77617ac53b0aec5bdb04` | the mixed-signatures frame of EIP-8141: `assets/eip-8141/mixed-signatures.json` of https://github.com/ethereum/EIPs at commit `9d3f9505124460a9c2bfe1b5e3a78b052c1b16c1`, CC0 |
| tests/data/lean-sphincs-Tests-Spec.lean | `26f10698265215017d2cb2790b7c7728ee80f8445202e0a5b8bc82cfeb5f4795` | `3fee12b736f1e9f14aa272d45c896e327063ffec` | the keys, signatures and verdicts of the scheme the EIP pins: `formal/Tests/Spec.lean` of https://github.com/ethereum/lean-sphincs at commit `27c690a43fef4df2077002ab50bbbd0fd5c79f49` (upstream SHA-256 `3d3938965e5c052a1d9aa66d55d1e87500d3311381b67447d70e0ded9b8b9c2c`, git blob `8d595adf32476d7443a9e374a612c86576c0699e`), with one rename for the repository's push check: the identifier `secretKey` is `skTest` (2 lines, the definition and its one use); no test reads it. Copyright (c) 2026, MIT or Apache-2.0 at your option |

The first three hold 59 vectors: 11 valid, 48 invalid. The 37 rows of `reference.hex` equal, byte for byte, the 37 `python_*` vectors of `evm/test/LeanSphincs.t.sol` at lean-sphincs `27c690a4`, the rev the EIP pins. The file `reference.hex` in this rev has every row in full (no changed-bytes rows); the test parser fails on any other form.

## Tests

`cargo test` (in this folder):

- `tests/vectors.rs`: the known answer is accepted, all 21 rejects are refused, all 37 reference cases have their verdict, each through `verify` and through `verify_claim`.
- `tests/edges.rs`: one flipped bit at the first, middle and last byte of the key, the message and the signature is refused; each field at every length from 0 to its size plus one, except its size, is refused.
- `tests/claim.rs`: the good claim; claims of 0, 1, 2, 81, 82 and 6,853 bytes and of 6,855; the prefixes `[40, 41]`, `[41, 40]`, `[36, 32]`, `[32, 32]`; the earlier draft's 144-bit form.
- `tests/eip8141.rs`: the 0x81a3 input of the EIP's frame (its resolved claim, then the signature of its raw transaction, 6,854 bytes) is accepted, and one flipped bit at each of nine places (key, message and signature) is refused; the spec's own accepts (2) and rejects (6) of `formal/Tests/Spec.lean` have their verdicts through `verify` and `verify_claim`.
- `tests/no_alloc.rs`: a counting global allocator sees no allocation in `verify` and `verify_claim` over every vector of the first three files.
- No test signs: every input is a vector of the files, or a change of one.

## Proofs and fuzz

- `src/kani.rs`, run as `cargo kani --lib -Z stubbing --harness <name>` (Kani as in `PINS`), with the one call into leanVM stubbed: `k1_...` `verify` calls the scheme if and only if the lengths are 40, 40 and 6,772, with exactly those bytes (compared by address), and answers false otherwise; `k2_...` `verify_claim` calls it if and only if the input has 6,854 bytes and starts with 40, 40, with the first and last byte of each field at its offset (2..42, 42..82 and 82..; the fields have their sizes by their types). leanVM's own verify is not proved here; its evidence is the vectors and the fuzz target.
- `fuzz/`: `verify` on any bytes (each field padded to its size) and `verify_claim` on the raw bytes never panic, and the claim of three fields answers what `verify` answers. `fuzz/seed.sh <folder>` writes the vectors as seeds; run as `cargo +nightly-2026-11-25 fuzz run verify --debug-assertions <seeds> -- -max_total_time=300 -max_len=32768 -jobs=4 -workers=4` (cargo-fuzz 0.13.2).

## Cost in the zkVM

On the zkVM target, leanVM's Keccak-f runs on ZisK's accelerator: `guest/bin/guests/stateless-validator-reth/vendor/keccak256` is leanVM's crate at the pin with the Keccak-f patch (`vendor/README.md`). `tests/leansphincs_cost` builds a ZisK guest that runs `verify_claim` n times and measures every vector at n = 0 and n = 1 in ZisK's emulator (`measure.sh`, run on a build machine; `check.py` re-checks the committed `data/runs.csv`). 

Measured on ZisK 1.4.0-alpha (the commit of `PINS`; `measure.sh` refuses another emulator), 2026-12-18, at the rev above:

| | |
|---|---|
| The 11 valid vectors, one check (units at n = 1 minus units at n = 0) | 57,996,368 to 58,014,946 (the known answer: 58,002,067) |
| Keccak-f calls of the accelerator in one check | 920 on every valid vector, the scheme's own count |
| Gas at 2,669.6 units a gas (`guest/mldsa/README.md`) | 21,732 at the highest valid vector |
| The most expensive invalid vector | 58,002,211 (920 Keccak-f); the cheapest 13,102,646 (192): the valid case is the highest |
| Verdicts | all 59 right at n = 1, and 0 accepted at n = 0, in the routed program (118 runs) |
| The program with no check (n = 0) | 285,244,808 (ZisK's floor and the program's fixed part) |

`check.py` pins the band: for each valid vector, one check costs 57.5 M to 58.6 M units and adds exactly 920 Keccak-f calls. The first measurement of this check, at the earlier rev, was 57.5 M: its program read the input once, outside the loop, so its n = 0 run did the parsing (about 0.45 M units); this program takes the claim whole inside the loop, so the cost of one check includes the parsing. The totals at n = 1 differ by about 17 thousand units. Outside the band are: the same check with software Keccak (420.1 M at the earlier rev), the 144-bit set (51.1 M), and a price of 23,500 gas (62.7 M). The band holds for ZisK's cost model of `PINS` and for this rev's code; a new pin of leanVM or of ZisK is measured again.
