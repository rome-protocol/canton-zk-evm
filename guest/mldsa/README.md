# ostia-mldsa

The ML-DSA precompile rules that the node and the guest must agree on, in one small crate: the [EIP-8355](https://eips.ethereum.org/EIPS/eip-8355) input layout, the gas, the signature check and the activation rule. Both call `run` and nothing else, so they cannot drift. No revm, no alloc, no unsafe; the check is libcrux-ml-dsa 0.0.12, unmodified, portable path only.

The precompiles at `0x12` and `0x13` are live on Ostia TestNet since 13:42:00 UTC on 7 December 2026; `0x14` is served only from its own time, `time87`, and only when the settings carry it. It is its own workspace, like `../rules/`: `cd guest/mldsa && cargo test --locked`.

## What it does

- **Addresses.** ML-DSA-44 at `0x12` (`ADDR_MLDSA44`), ML-DSA-65 at `0x13` (`ADDR_MLDSA65`), ML-DSA-87 at `0x14` (`ADDR_MLDSA87`). With no ML-DSA-87 in the settings (`l87` is `None`), `0x14` is not served: `run` returns `UnknownAddress` and `gas` is `u64::MAX`, as for any other address.
- **Input.** `public key || signature || message`, compressed key, any message length, empty context (EIP-8355). Fixed part: 3,732 bytes for -44 (1,312 + 2,420), 5,261 for -65 (1,952 + 3,309), 7,219 for -87 (2,592 + 4,627).
- **Output.** Always 32 bytes: word 1 for a valid signature, word 0 for an invalid or malformed one. The only error is running out of gas. An invalid check costs the same as a valid one.
- **Malformed input** (shorter than the fixed part). EIP-8355 says it returns 32 zero bytes without reverting and costs the base gas (its gas formula clamps the message length at 0). That is what `run` does, so there is no `Malformed` error.
- **Gas.** `base + per_word * ceil(message bytes / 32)`, message bytes = input length minus the fixed part, saturating at `u64::MAX`, never wrapping and never falling as the input grows. The per-word price is the same at every level. Charged before the check: `run` returns `OutOfGas` if `gas_limit` is lower, and no check runs. `gas` for an unknown address is `u64::MAX`.
- **Activation.** `active(settings, block_timestamp)` is true when there are settings and the timestamp is at least `settings.time`: that is `0x12` and `0x13`. `active87` is true when the settings carry ML-DSA-87 and the timestamp is at least its `time87`: that is `0x14`. No settings: never. `serves(addr, settings, block_timestamp)` is the one question the adapters ask per address (`active` for `0x12` and `0x13`, `active87` for `0x14`, no for any other address). An address that is not served is left out of the precompile set, so it is an ordinary account, exactly as before the switch. `run` does not look at the time.

```rust
pub const ADDR_MLDSA44: u8 = 0x12;
pub const ADDR_MLDSA65: u8 = 0x13;
pub const ADDR_MLDSA87: u8 = 0x14;
pub struct Level87 { pub time87: u64, pub base87: u64 }
pub struct Settings { pub time: u64, pub base44: u64, pub base65: u64, pub per_word: u64, pub l87: Option<Level87> }
pub fn active(s: Option<&Settings>, block_timestamp: u64) -> bool;   // 0x12 and 0x13
pub fn active87(s: Option<&Settings>, block_timestamp: u64) -> bool; // 0x14
pub fn serves(addr: u8, s: Option<&Settings>, block_timestamp: u64) -> bool;
pub const fn sizes(addr: u8) -> Option<(usize, usize)>;             // (key, signature) bytes
pub fn gas(addr: u8, s: &Settings, input_len: usize) -> u64;
pub fn run(addr: u8, s: &Settings, input: &[u8], gas_limit: u64) -> Result<(u64 /* gas used */, [u8; 32]), Error>;
pub enum Error { OutOfGas, UnknownAddress }
```

## Settings (feature `config`)

The settings are values of the chain config, never constants. With the `config` feature (which needs an allocator for `serde_json`), `settings_from_genesis(json)` and `settings_from_config(&Value)` read them from `config.ostiaMlDsa`:

```json
"ostiaMlDsa": {"time": 1800000000, "base44": 39168, "base65": 65720, "perWord": 42}
```

```json
"ostiaMlDsa": {"time": 1800000000, "base44": 39168, "base65": 65720, "perWord": 42, "time87": 1800003600, "base87": 112000}
```

The four keys, and `time87` and `base87` together or neither; or no `ostiaMlDsa` at all (`Ok(None)`). With neither of the two, `0x14` is never served, so a node or guest that has this crate replays the blocks of a chain that has no ML-DSA-87 exactly as before. A missing key (one of `time87` and `base87` without the other included), an unknown key, a value that is not an unsigned 64-bit integer, a `time87` below `time`, or an `ostiaMlDsa` that is not an object is an error, so the node and the guest stop alike. The gas values above are the provisional ones; they are final only when set in the chain config before activation.

| Total gas at message size | ML-DSA-44 | ML-DSA-65 | ML-DSA-87 |
|---|---|---|---|
| 32 B | 39,210 | 65,762 | 112,042 |
| 1 KB | 40,512 | 67,064 | 113,344 |
| 100 KB | 173,568 | 200,120 | 246,400 |

The table is the gas of the first entry above (the keys of `ostiaMlDsa` as they are). `0x14` is not served with them until `time87`.

### Gas by block time

The crate's `Settings` are one price list. A chain that changes the prices at a moment says so in a list `prices` inside `ostiaMlDsa`, which the crate's own reader refuses as an unknown key: it is read by the `ostia-frames` crate (`MlDsaSchedule`, `mldsa_schedule_from_config`), which keeps the first entry as the settings above and each later entry as `{"time", "base44", "base65", "base87", "perWord"}`:

```json
"ostiaMlDsa": {"time": 1800000000, "base44": 39168, "base65": 65720, "perWord": 42, "time87": 1800003600, "base87": 112000,
               "prices": [{"time": 1800003600, "base44": 24057, "base65": 37380, "base87": 56743, "perWord": 6}]}
```

A block is priced by the last entry whose `time` is not above its timestamp, and the node and the guest pass those settings to `run`, which is unchanged. `time` and `time87`, the moments at which the addresses start to exist, never change; only the prices do. With no list the schedule is the one entry, so every committed block replays exactly as before. The times are strictly increasing from `time`, there are at most four entries, and a list needs `time87` and `base87`. With an `ostiaFrames` rule set, the first entry's `time` is the rule set's `time` and `time87` is too (one moment for the release), and each rule set's verifier gas is judged against the prices in force while it is. `vectors/mldsa-prices.json` has the same vectors as `vectors/mldsa.json` at the prices of the release.

| Gas | ML-DSA-44 | ML-DSA-65 | ML-DSA-87 | per 32-byte word |
|---|---|---|---|---|
| first entry (`0x12` and `0x13` live since 7 December 2026) | 39,168 | 65,720 | 112,000 (never served) | 42 |
| from the EIP-8141 release | 24,057 | 37,380 | 56,743 | 6 |

The prices of the release are a measurement, with a stated margin and a stated tail allowance. Each price is the search's (the base at 0 bytes of message plus the margin); where one call in a real block on the final guest costs more than that, the price is that cost plus the same margin (24,057 = 23,986 + 71 and 37,380 = 37,289 + 91); `0x14` is within the search's price, so it stays at 56,743:

| | ML-DSA-44 | ML-DSA-65 | ML-DSA-87 |
|---|---|---|---|
| base at 0 B (rule below) | 23,835 | 37,196 | 56,608 |
| highest excess the search found | 40 | 50 | 84 |
| one more accelerated permutation | 16 | 16 | 16 |
| tail allowance | 15 | 25 | 35 |
| margin | 71 | 91 | 135 |
| price from the search | 23,906 | 37,287 | 56,743 |
| one call in a real block (rule above) | 23,986 | 37,289 | 56,695 |
| **price from the release** | **24,057** | **37,380** | **56,743** |

The cost of one call in a real block is in `../../tests/frames/differential/RESULTS-real-block-prices-2026-12-11.md`: the call's cost in units divided by 2,669.6, rounded up.

**Method.** The ZisK cost units of one check at 0 bytes of message on the build with libcrux-sha3's Keccak-f routed to ZisK's accelerator (`../README.md`), divided by 2,669.6 cost units per gas (KZG point evaluation, the highest cost per gas among the six precompiles the design names), rounded up: 23,835 for ML-DSA-44, 37,196 for -65 and 56,608 for -87; and 6 gas for each 32-byte word, which is the larger of 6 and 13,688 / 2,669.6 = 5.13. The margin of each level is the highest cost found by a worst-case search above that figure plus the 6 gas of each message word, in gas (units divided by 2,669.6, rounded up), plus 16 gas for one more accelerated permutation (41,513 units), plus the tail allowance below: 71 for -44 (40 + 16 + 15), 91 for -65 (50 + 16 + 25) and 135 for -87 (84 + 16 + 35).

**The search.** It ran the check in `ziskemu` on the routed build over 41,154 cases (13,718 for each level): random keys with valid signatures (2,800 for each level, at 0 and 32 bytes), valid signatures at 41 message lengths around the SHAKE block boundaries (0, 1, 31, 32, 33, 69 to 73, 135 to 137, 205 to 208, 271 to 273, 341 to 343, 1,000 to 1,025, 100 KB and others), and invalid forms (a flipped bit in each part, a random challenge, the largest hint section, a wrong key or message, all zeros or random bytes). It also searched for the keys and challenges that make the check do the most work: the matrix of a key is drawn from SHAKE128 of its first 32 bytes and a challenge's polynomial from SHAKE256 of its first bytes, with rejection sampling, so a search over 17.6 to 61 million key seeds and 724 to 900 million challenges (counted natively) picked the worst, and the check was run on them. The highest excess was 40 gas at -44, 50 at -65 and 84 at -87, all with the worst key and the worst challenge together; at the search's prices no case of the search costs more than its price (the smallest slack is 31 gas at -44, 41 at -65 and 51 at -87: the 16 gas of the permutation and the tail allowance). The cost differs from key to key by up to 104 gas at -87.

**The tail allowance.** The search is a measurement, and a longer search over key seeds and challenges finds a key or a challenge that costs a little more. The allowance covers what a search of 2^40 key seeds and challenges (over a thousand times the largest search above, work anyone can count natively) would add, so that no key such a search could find is cheaper to prove per gas than the rule allows. Both scores have an exact distribution, and `../../tests/mldsa_worst/tail.py` works the allowance out from it; the histograms of the directed search (`../../tests/mldsa_worst/data/`: for each level and each input, how many random tries had each score) are the check, bin by bin.

1. The score of a key seed is the extra 24-byte chunks that ExpandA draws over its k x l matrix entries. An entry draws chunks of eight 23-bit candidates until 256 are below q, and a candidate is rejected with probability 8191 / 2^23, so an entry needs m extra chunks or fewer with probability P(Bin(256 + 8m, 8191 / 2^23) <= 8m); the score is that distribution convolved k x l times (16, 30 and 56 entries), about a binomial of k x l tries with probability 0.221271. The score of a challenge is the bytes SampleInBall rejects: for each i from 256 - tau to 255 the count of rejected bytes is geometric with rejection probability (255 - i) / 256, and the score is their sum (tau is 39, 49 and 60).
2. The highest score whose probability of that score or above, times 2^40, is at least 1 is the highest a search of 2^40 tries is expected to find. Key seeds: 16, 25 and 37 extra chunks at -44, -65 and -87, against the 14, 21 and 30 the search found (2, 4 and 7 steps). Challenges: 26, 33 and 41 rejected bytes against the 22, 29 and 36 found (4, 4 and 5 steps). Each histogram is within 3.5 standard deviations of its exact distribution in every bin with 1,000 or more expected tries.
3. A step of the key seed is an extra 24-byte chunk, 12,300 cost units (the highest slope of cost against score in the directed run, 12,233, rounded up; 12,081, 7,951 and 12,233 measured at the three levels). A step of the challenge is a rejected byte, 1,300 units (106, 1,189 and 206 measured). At 2,669.6 units per gas the steps cost 11.16, 20.38 and 34.69 gas.
4. Rounded up to the next multiple of 5 gas: 15, 25 and 35.

It is an extrapolation of the search to a larger one, not a proof: one more key-seed step is 4.6 gas, and the rounding leaves 3.8, 4.6 and 0.3 gas over the figure. The producer's pre-check, not gas, is what bounds the work of a block (`../../node/README.md`).

## Test vectors

`vectors/mldsa-prices.json` is `vectors/mldsa.json` with the gas of the prices of the release (its `settings` are the release's); the inputs and the answers are the same. It is made by `mldsa-vectors prices`, and `PINS` records its SHA-256 (`MLDSA_PRICES_VECTORS_SHA256`). The crate's tests, the node's and the guest adapter's replay both files.

`vectors/mldsa.json` holds the `settings` it was made for (`base44`, `base65`, `base87`, `perWord`) and a list of vectors with the fields `addr` (`"0x12"`, `"0x13"` or `"0x14"`), `input` (hex), `output` (hex, the 32-byte word) and `gas`. It covers, for the three levels: valid signatures with messages of 0, 1, 31, 32, 33, 69, 70, 71 (around the end of SHAKE256's first 136-byte block, which ends at message byte 70), 1,024 and 102,400 bytes; a flipped bit in the signature (start, middle, end), in the message, a wrong key, an all-zero key and signature; malformed inputs (empty, 1 byte, 100 bytes, one byte short of the fixed part); and each level's valid input given to the other two addresses. The node's and the guest's tests replay the file.

It is made by `src/bin/mldsa-vectors.rs` from a fixed public seed, with the expected word and gas worked out from the construction, not by calling `run`:

```
cargo run --locked --release --features vectors --bin mldsa-vectors > vectors/mldsa.json
```

CI makes the file again and fails on any difference.

### NIST ACVP vectors

`tests/data/acvp-sigver.json` is made by `tests/data/acvp-fetch.sh` from NIST's `ML-DSA-sigVer-FIPS204` vectors in [usnistgov/ACVP-Server](https://github.com/usnistgov/ACVP-Server) at commit `c719d09ba78c58c8a2083f0967c23fafb2e088bc` (path `gen-val/json-files/ML-DSA-sigVer-FIPS204`). The script checks the two source files against these SHA-256 values before it uses them:

| File | SHA-256 |
|---|---|
| prompt.json | `c079f98addbde09bb8a577fa37683fa592a32e82ea116f1de21c91eda8c8c9bb` |
| expectedResults.json | `09404115e6ae01df4d7da39d26923f5e7d0f4f4aa8337968e06151ec322e4013` |
| tests/data/acvp-sigver.json | `4bac154ac8465ad3d7ab913e72ef799928664c001134540a44c640234a978e26` |

The file keeps the ML-DSA-44, ML-DSA-65 and ML-DSA-87 groups: 45 vectors of the pure external interface (15 per level) and 45 of the internal interface with the message given (15 per level). The pre-hash and external-mu groups are left out, as the precompile serves none of them. Of the pure external vectors only 4 use the empty context the precompile fixes (2 at -44, 1 at -65, 1 at -87), so those go through `run`; all 45 go through libcrux's `verify` with their own context. The 45 internal vectors go through libcrux's `verify_internal`, which needs libcrux's `acvp` feature, turned on here only by this crate's `acvp` feature (tests: `cargo test --locked --all-features`; never in a build the node or the guest uses).

## Claim signer

`src/bin/pq-claim-signer.rs` (feature `signer`, which adds `sha3` =0.10.9 for Keccak-256) is the signer tool of the post-quantum claim issuer in `../../rwa/`. It builds the claim message and the admin message the contract builds, signs them with ML-DSA-65 (empty context) and prints the message, the call input and, for a claim, the `addClaim` arguments (scheme 3, the key id as the signature field).

```
cargo run --release --features signer --bin pq-claim-signer -- pubkey --seed-file F
cargo run --release --features signer --bin pq-claim-signer -- claim  --seed-file F --chain-id N --issuer 0xA --identity 0xA --topic N --serial N --issued-at T --payload 0xHEX
cargo run --release --features signer --bin pq-claim-signer -- admin  --seed-file F --chain-id N --issuer 0xA --action N --nonce N --deadline N (--argument 0xW | --new-key-seed-file F)
```

A seed file holds the 32-byte seed as 64 hex characters and must be mode 600 (the tool refuses a file that group or other can read). The tool prints no seed. Signing takes its randomness from the operating system.

`vectors/claims.json` is made by `pq-claim-signer vectors` from fixed public seeds (nothing in it is secret, and it holds no signing key): the keys' public halves and ids, three claims and ten admin actions with their messages, signatures and call inputs, for the deployer's first contract. The contract's tests read it. CI makes it again and fails on any difference.

## Other tests

- Unit tests in `src/lib.rs`: the parse at the fixed part -1, +0, +1, +31, +32, +33; gas against every row of the table; the gas cap; the activation rule; `OutOfGas` one short and success at exactly the gas.
- `tests/random.rs`: random and awkward inputs never panic, the answer is always a 32-byte word of 0 or 1, gas never falls as the input grows.
- `tests/differential.rs`: the answers match a second implementation, fips204 0.5.0 (all three levels), on every file vector and on mutated copies of the valid ones.
- `tests/config.rs`: the settings parser.
- `tests/edges.rs`: replays `vectors/mldsa-edges.json`, which the Lean spec writes (`../../formal/`): gas at edge lengths and settings up to `u64::MAX` (with and without ML-DSA-87), unknown addresses, `0x14` with no ML-DSA-87 in the settings, and `run` with gas limits one short, exact and `u64::MAX`. The node's and the guest's tests replay it too, and `PINS` records its SHA-256 (`MLDSA_EDGES_SHA256`).
- `fuzz/`: a cargo-fuzz target over key, signature and message of any bytes for the three levels, never a panic (`../../formal/README.md`, "Fuzzing `verify`", has the command and the record of a run). Not part of `cargo test`; the CI job `fuzz` runs it for 300 seconds on 4 workers from the vectors as seeds, on a pull request that is ready for review and on `main`.
- `../../formal/`: a Lean proof, for every input, that `run`, `gas`, `active`, `active87` and `serves` never fail and return exactly what the spec says, for the three addresses (`formal/README.md`).
- `benches/native.rs`: `cargo bench --bench native` times `run` on valid inputs at 0 B, 32 B, 1 KB and 100 KB of message for the three levels.

## Pins

Direct dependencies are pinned with `=`, except serde_json: it is a range, so that the node's lock can hold a fixed release (1.0.157, for RUSTSEC-2026-0649 and -0650) while the guest's locks keep 1.0.154 until the guest is next rebuilt. Each `Cargo.lock` holds one exact version and the checksums of all of them; the table gives this crate's.

| Crate | Version | Checksum in `Cargo.lock` | Use |
|---|---|---|---|
| libcrux-ml-dsa | =0.0.12, `default-features = false`, features `mldsa44`, `mldsa65`, `mldsa87` | `dd80cac96e7f4a231afcb3369332c3f0718dfba76cf03312506f4388c9de91fa` | the check |
| serde_json | >=1.0.154, <2 (feature `config`, `alloc` only); 1.0.157 in this crate's lock | `debc07d7854b58dfc9e9b75c1ed833dbc8fa7e5a1458fc0c7e33d217567eb9cc` | reading the chain config |
| fips204 | =0.5.0 (dev only) | `a823e139c2d539b1b735d31cdce8b0b356671585eac3d54dec79d1d15052093b` | the second implementation |

EIP-8355 was read as the file `EIPS/eip-8355.md` of `ethereum/EIPs` at commit `54e1f09368557d380f08e44c3db6155355a4771c` (SHA-256 of the file `01207bab5558e0692ba295b81a64e1d349f634a3b6dc127433fc3f4d31aed714`). It is a Draft; the layout and the two addresses here do not move with it.

Rust 1.94.1, the repository's `rust-toolchain.toml`.
