# ostia-slhdsa

The SLH-DSA-SHA2 precompile rules that the node and the guest must agree on, in one small crate: the input layout, the gas, the signature check and the activation rule. Both call `run` and nothing else, so they cannot drift. No revm, no alloc, no unsafe; the check is `slh-dsa` 0.2.0, unmodified.

It is its own workspace, like `../mldsa/`: `cd guest/slhdsa && cargo test --locked`. Nothing serves it yet: the engines' adapters and the precompile rows come later.

## What it does

- **Addresses.** SLH-DSA-SHA2-128s at `0x15` (`ADDR_SLHDSA128S`), -192s at `0x16` (`ADDR_SLHDSA192S`), -256s at `0x17` (`ADDR_SLHDSA256S`). Any other address: `run` returns `UnknownAddress` at any gas limit and `gas` is `u64::MAX`.
- **Input.** `public key || signature || message`, any message length, empty context (pure SLH-DSA, FIPS 205, external interface). Fixed part: 7,888 bytes for -128s (32 + 7,856), 16,272 for -192s (48 + 16,224), 29,856 for -256s (64 + 29,792).
- **Output.** Always 32 bytes: byte 31 is 1 for a valid signature, otherwise every byte is 0. The only error is running out of gas. An invalid check costs the same as a valid one.
- **Malformed input** (shorter than the fixed part). 32 zero bytes at the base gas; no check runs.
- **Gas.** `base + per_word * ceil(message bytes / 32)`, message bytes = input length minus the fixed part (never below 0), the same per-word price at every set, capped at `u64::MAX`, never wrapping and never falling as the input grows. Charged before the check: `run` returns `OutOfGas` if `gas_limit` is lower, and no check runs.
- **Activation.** `serves(addr, settings, block_timestamp)` is true when there are settings, the timestamp is at least `settings.time` and the address is one of the three. `run` does not look at the time.

```rust
pub const ADDR_SLHDSA128S: u8 = 0x15;
pub const ADDR_SLHDSA192S: u8 = 0x16;
pub const ADDR_SLHDSA256S: u8 = 0x17;
pub struct Settings { pub time: u64, pub base128s: u64, pub base192s: u64, pub base256s: u64, pub per_word: u64 }
pub enum Error { OutOfGas, UnknownAddress }
pub fn serves(addr: u8, s: Option<&Settings>, block_timestamp: u64) -> bool;
pub const fn sizes(addr: u8) -> Option<(usize, usize)>;   // (public key, signature): (32, 7856), (48, 16224), (64, 29792)
pub fn gas(addr: u8, s: &Settings, input_len: usize) -> u64;
pub fn run(addr: u8, s: &Settings, input: &[u8], gas_limit: u64) -> Result<(u64 /* gas used */, [u8; 32]), Error>;
// feature "config"
pub fn settings_from_config(config: &serde_json::Value) -> Result<Option<Settings>, ConfigError>;
pub enum ConfigError { NotAConfig, NotAnObject, MissingKey(&'static str), UnknownKey, BadValue(&'static str) }
```

Features: `config` (the reader, needs an allocator for `serde_json`) and `vectors` (the vector tool, needs std). With no features the crate has one dependency, `slh-dsa` without its default features, and nothing in its tree can allocate or draw random numbers (the `test` job checks the tree).

## Settings (feature `config`)

The settings are values of the chain config, never constants. `settings_from_config(&Value)` reads them from `config.ostiaSlhDsa`:

```json
"ostiaSlhDsa": {"time": 1800000000, "base128s": 1000, "base192s": 2000, "base256s": 3000, "perWord": 6}
```

Exactly these five keys, each an unsigned 64-bit integer, or no `ostiaSlhDsa` at all (`Ok(None)`). A missing key, an unknown key, a value that is not a `u64`, an `ostiaSlhDsa` that is not an object and a config that is not an object each give their own error, so the node and the guest stop alike. The numbers above only show the form: the prices of a chain are set in its chain config.

## Tests and vectors

| File | What it pins |
|---|---|
| `tests/acvp.rs` | NIST's ACVP vectors (below) |
| `tests/differential.rs` | `run` against `fips205` 0.5.0 on every vector of `vectors/slhdsa.json` and on mutated copies |
| `tests/vectors.rs` | the word and the gas of every vector of `vectors/slhdsa.json`, one gas short and exact |
| `tests/edges.rs` | the sizes, the gas table by hand, the caps, unknown addresses, the gas limit one short, short inputs, activation |
| `tests/random.rs` | seeded random and awkward inputs: never a panic, always a word of 0 or 1 at the crate's gas |
| `tests/config.rs` | one case per error of the reader and the valid case |
| `src/kani.rs` | the Kani proofs (below) |
| `fuzz/` | the fuzz target of `run`, seeded from the vectors |

**NIST.** `tests/data/acvp-sigver.json` is made by `tests/data/acvp-fetch.sh` from usnistgov/ACVP-Server at commit `c719d09ba78c58c8a2083f0967c23fafb2e088bc`, `gen-val/json-files/SLH-DSA-sigVer-FIPS205/`; the script checks both source files by SHA-256 and git blob id, and keeps the SLH-DSA-SHA2 `s` sets: 42 pure external cases (14 per set) and 42 internal ones. The pre-hash cases are left out. The three pure cases with an empty context go through `run`; all 42 pure cases go through slh-dsa's `try_verify_with_context` with their own context, and the 42 internal ones through its `slh_verify_internal`.

| File | SHA-256 |
|---|---|
| tests/data/acvp-sigver.json | `6e98482288e9bc4db12a0a9d4c9b1903e072d673f86fd559a98f301a4c5ba5b4` |

**Own vectors.** `vectors/slhdsa.json` is written by `cargo run --locked --release --features vectors --bin slhdsa-vectors > vectors/slhdsa.json`, from a fixed public seed, signed by `fips205` (the deterministic variant: no random generator is drawn). Its head carries the settings its gas is under (time 100, base 1,000, 2,000 and 3,000, 6 per word). Each case's word and gas come from how it was made (signed, then mutated), never from a call to `run` or to slh-dsa. For each set: valid inputs at message lengths 0, 1, 31, 32, 33, 1,024 and 102,400 and at the edges of the message hash's blocks; a flipped bit in the signature (first, middle and last byte), in the message and in the key; an all-zero key and signature; empty, 1-byte and fixed-part-minus-1 inputs; and the set's valid input at the other two addresses. The `vectors` job makes the file again and fails on any difference.

## Proofs

Kani (`KANI_VERSION` of `../../PINS`) proves the rules of `run`, `gas`, `sizes` and `serves` in `src/kani.rs`, with `cargo kani --lib -Z stubbing --harness <name>`. The one private function that calls slh-dsa is replaced per harness: by a stub that fails the proof if it is called (an unknown address, out of gas, a short input), or by one that returns any bool. What is proved is the crate's own code for every address, settings and gas limit, and, in R2, for every input length (the other harnesses cap the input at 29,920 bytes, the fixed part of 0x17 and 64 bytes of message, which is the bound of R7), for the rules R0 to R5, R7 and R8 (R6 has no harness): an unknown address is `UnknownAddress`; `sizes` is the sizes; the gas is the formula in `u128` capped at `u64::MAX`; out of gas exactly when the limit is below the gas; the answer is a word and the gas is the gas; a short input runs no check; `run` never panics; `serves` and the time. slh-dsa's own code, on any key and signature, is covered by the random test and the fuzz job, which are evidence, not a proof.

Each harness is its own CI step under `timeout 600`. On a 16-core build host the proofs of R0, R1, R5, R7 and `serves` take a few seconds. The four that multiply a symbolic price by a symbolic length (R2, R3, R4 and the time harness of R8) take from seconds to several minutes, depending on the host and on the solver's luck: R3, R4 and the time harness name kissat, which was much faster for them in isolation (6 to 212 seconds of solving) and slower for R2. R2's takes about 8.5 minutes alone with the default solver and did not finish in 600 seconds beside other proofs, so it is the step at risk of the limit.

## Pins

| What | Pin |
|---|---|
| `slh-dsa` (the check) | `=0.2.0` |
| `fips205` (the second implementation and the signer of the vector tool; in neither engine's build) | `=0.5.0` |
| NIST ACVP-Server | `c719d09ba78c58c8a2083f0967c23fafb2e088bc` |
| Kani | `KANI_VERSION=0.68.0` in `../../PINS` |
| `serde_json` | `>=1.0.154, <2` (a range, so that each lock holds one exact release) |
| cargo-fuzz, nightly | 0.13.2, `nightly-2026-11-25` (the `fuzz` job) |
