# ostia-frames

The frame transaction rules that the node and the guest must agree on, in one pure crate: [EIP-8141](https://eips.ethereum.org/EIPS/eip-8141) at the pinned revision `d44d2fd4d748a6b5620529e377349d865e9fc7f0`, with Ostia's profile. It holds every rule that decides whether a frame transaction is valid, what it costs and who pays, and both ML-DSA protocol verifiers. Each engine plugs it in through an adapter and passes in one function: keccak.

It is its own workspace, like `../mldsa/`: `cd guest/frames && cargo test --locked`. The decisions that the Lean work covers (approval and the frame loop, the nonce start check, the gas anchors and the settlement, the signature hash's preimage, the check of both verifiers; `formal/README.md` says which are proved on the Rust and which on a model) are in the crate `../frames-proved/`, which this crate re-exports and which has no dependency, no feature and no build script (`formal/README.md`, "What is proven: the frame rules"). The codec, the static rules, the claim set, the opcodes, the receipt, the settings and the glue to `ostia-mldsa` are here.

No reth, revm or alloy types, no `dyn`, no `String`, no unsafe code, no allocation (`#![no_std]`, `#![forbid(unsafe_code)]`): fixed arrays and plain integers. A decoded transaction borrows from the bytes it was decoded from, so a 7,283-byte proof frame is never copied. CI checks the crate for a bare-metal RISC-V target as well as natively.

## What it holds

| Module | What |
|---|---|
| types, codec | `FrameTx`, `Frame`, `Mode`, `U256`; `decode` (strict canonical RLP: no leading zero in an integer, no non-minimal length, no trailing byte), `encode`, `encoded_len` |
| static rules | `static_checks` (every static rule of the EIP and the profile, then the EIP-7825 cap), `check_start` (chain id, nonce), `anchors` (intrinsic cost, calldata floor, standard gas limit, maximum gas) |
| hashes | `sig_hash`, `tx_hash`, `tx_hash_from_digests`; keccak is passed as `Keccak = fn(&[&[u8]]) -> Word`, fed the pieces of the preimage, never one buffer |
| fees | `fees` (`required_max_fee`, `max_priority_fee`, `max_cost`, the value `GASPRICE` returns), `settle`, `block_gas_used`, `fits_block`, `is_dead`, `value_charge` |
| approval | `approve` (every decision of `APPROVE`), `default_code` (the default code of an account with no code) |
| frame loop | `FrameLoop`: the approval context, atomic batches and their skip set, statuses and usage, as a step function over the result of each frame |
| claims | `claim_set` and `ClaimSet::has` (`HASCLAIM`), `resolve_claim`, `eval_proof_frame` |
| verifiers | `VERIFIERS` (the table: a row is an address and a `Scheme`, a `SchemeId` with its key and signature lengths), `protocol_verifier` (the row at an address and its gas under the rules in force), `verify_claim`: ML-DSA-65 at `0x7713` and ML-DSA-87 at `0x7714`, and from rule set 2 SLH-DSA-SHA2-128s at `0x7715` |
| opcodes | `OPS` (operands and fixed gas of the six opcodes), `txparam`, `frameparam`, `framedata` |
| pure context | `pure_allows`, `PURE_CLASSES`, `PURE_STATICCALL`: the allow-list of the opcodes that run in a contract verifier's pure context, which both engines build their table from |
| receipt | `encode_receipt`, `receipt_len`, `unroll_receipts` |
| settings | `RuleEntry` (the gas of each row it holds), `Settings`, `Rules` (the entry in force and the ML-DSA and SLH-DSA settings the rows run on), `rules_at` (the activation rule), `min_verifier_gas`; with the `config` feature `settings_from_config` and `settings_from_genesis` |

## The profile (rule set 1)

The EIP as written, except:

- **One gas dimension.** Every `limits.state` is 0, gas is priced by Osaka's schedule, and the block counts what the payer is charged. The calldata floor uses Osaka's rate of 10 gas per token, not the EIP's 16.
- **New-account charge.** Where the EIP charges state gas for an account that does not exist, the charge is 25,000 execution gas for an account that is dead in EIP-161's sense: no code, nonce 0, balance 0.
- **No blob hashes.** `blob_versioned_hashes` must be empty. The hashes still decode and hash.
- **Two ML-DSA protocol verifiers in place of the EIP's three.** `0x7713` (ML-DSA-65) and `0x7714` (ML-DSA-87) are claim-only addresses. `0x81a1` to `0x81a3` are ordinary accounts, so a claim to one of them does not hold, and the default code of an account with no code cannot approve.
- **Empty `nonce_keys`.** A transaction with any is invalid.

## The pure context

A contract verifier runs in the pure context of the EIP. The list of what runs there is an allow-list (`pure_allows`), by class (`PURE_CLASSES`): arithmetic, comparison and bitwise, `KECCAK256`, `CALLVALUE` and call data, the verifier's own code, return data, stack and memory, jumps and `JUMPDEST`, `MCOPY` and `PUSH0`, `PUSH`, `DUP` and `SWAP`, `DUPN`, `SWAPN` and `EXCHANGE`, `RETURN`, `REVERT` and `INVALID`, and `STATICCALL` to an active precompile (the engine checks the target: the low twenty bytes of the address operand, as the call instruction takes it). Every other opcode halts the verifier, whether or not the base fork defines it: an instruction that a later fork adds halts there until the list names it. The list is what the EIP leaves of the opcodes of Amsterdam, the fork it is written on: the opcodes that read nothing outside their operands, memory, code, call data and return data and write no state (`tests/pure_context.rs` works it out from the EIP's ban list, on Amsterdam and on Osaka). `SLOTNUM` is on the ban list and halts; `DUPN`, `SWAPN` and `EXCHANGE` (EIP-8024, the same fork) are not, so they run on an Amsterdam base and halt on Osaka, which does not define them. The node's and the guest's tests replay one vector for each class, every opcode off the list, and the three on both bases.

## The verifiers

The protocol verifiers are the rows of one table, `VERIFIERS` (`claims.rs`): an address, and the signature scheme that checks its claims (`SchemeId`), whose key and signature lengths are the precompile crate's own (`ostia_mldsa::sizes` for `0x13` and `0x14`, `ostia_slhdsa::sizes` for `0x15`). The rows are code, in strictly increasing order of address; `vectors/verifiers.json` writes the table (`frames-vectors verifiers`). A rule set holds the rows it lists, each with its gas: a claim-only address of a block is exactly an address whose row the rule set in force holds, and an address that a later rule set does not hold is an ordinary account from its time. A new scheme is a new `SchemeId` and a new row, with no change to `ostia-frames-proved` or to the proofs.

Input `key (32) || msg (32) || proof`. `key` is the keccak-256 of the public key. The proof is the public key followed by the signature: exactly 5,261 bytes at ML-DSA-65 (1,952 + 3,309) and 7,219 at ML-DSA-87 (2,592 + 4,627). The claim holds if and only if the proof has that length, the keccak of its first bytes is `key`, the ML-DSA check of FIPS 204 with the empty context over the 32-byte `msg` accepts (through `ostia_mldsa::run`, libcrux-ml-dsa 0.0.12 unmodified), and the frame's gas after its entry access (100) covers the configured gas. A proof frame is charged its whole limit whatever the verifier used.

The gas of each verifier is a value of the chain config (`ostiaFrames`), never a constant, and may not be below the cost of the precompile it runs for the proof and a message word, plus the keccak of the key (`min_verifier_gas`): 66,158 for ML-DSA-65 on the first entry of `ostiaMlDsa` (the live settings), and 37,782 on the prices of the release (37,380 + 6 + 396). The reader judges each rule set against the prices in force at its time and against every later price entry that starts before the next rule set.

SLH-DSA-SHA2-128s at `0x7715` runs through `ostia_slhdsa::run` at address `0x15` (a proof of 7,888 bytes: a key of 32 and a signature of 7,856), under the settings of `ostiaSlhDsa`, which `Rules` carries beside the ML-DSA settings (`None` for a chain with no `ostiaSlhDsa`). Only a rule set 2 entry lists the row (`"0x7715": G`), and only from the time at which `0x15` is served (`PrecompileNotServed` before it, and with no `ostiaSlhDsa`). The gas of `0x7715` may not be below `0x15`'s gas for the 7,920-byte input plus the keccak of the key: base + 1 word + 36, which is 31,179 on the release's figures (31,113 + 30 + 36), where 31,200 is set. Under a rule set that does not list the row, a claim to `0x7715` is a contract verifier's, which an account with no code cannot satisfy.

ML-DSA-87 runs through `ostia_mldsa::run` at address `0x14`, which that crate serves when its settings carry `time87` and `base87`. With settings that carry neither, no claim to `0x7714` holds (fail closed), and the config reader refuses an `ostiaFrames` entry on such settings. The gas of `0x7714` may not be below `0x14`'s gas for the 7,251-byte input plus the keccak of the key: 112,558 on the first entry of `ostiaMlDsa` (112,600 is set there), and 57,265 on the prices of the release (56,743 + 6 + 516).

## Settings

```json
"ostiaFrames": [{"rev": 1, "time": 1800000000, "mldsa65Gas": 66200, "mldsa87Gas": 112600}]
```

From `rev` 2 an entry lists the rows it holds, by address, instead of the two keys:

```json
"ostiaFrames": [{"rev": 2, "time": 1800000000, "verifiers": {"0x7713": 66200, "0x7714": 112600}}]
```

A key of `verifiers` is a row's address as `0x` and its lower-case hex without leading zeros (`UnknownVerifier` for any other key); the map is a non-empty object of unsigned integers. Every row listed needs its precompile served at the entry's `time` (`PrecompileNotServed`), and its gas may not be below the row's floor (`VerifierGasBelowCost`). Exactly `rev` 1 and `rev` 2 are read (`UnknownRev`), and a list may start at either.

At most four entries, strictly increasing in `rev` and in `time`; each entry has exactly its revision's keys: `rev`, `time`, `mldsa65Gas` and `mldsa87Gas` at `rev` 1, and `rev`, `time` and `verifiers` at `rev` 2. A block uses the entry with the greatest `time` not above its timestamp; before the first `time`, or with no field, a type `0x06` transaction is not a transaction type: `rules_at` returns `None`. The field needs `ostiaMlDsa` with its `time87` and `base87` (the verifiers run on its settings), and a row may not be listed by an entry that starts before its precompile is served (`ostiaMlDsa.time` for `0x7713`, `ostiaMlDsa.time87` for `0x7714`, `ostiaSlhDsa.time` for `0x7715`). Both engines stop on any `ConfigError`, so they stop alike.

A price list in `ostiaMlDsa` (`ostia_mldsa` prices by block time, `guest/mldsa/README.md`, "Gas by block time") is read beside the field: the new prices, `time87` and rule set 1 all start at the same moment, so the first price entry's `time` and `time87` must equal the first rule set's `time` (`PriceTimeNotRuleSetTime`, `Time87NotRuleSetTime`), and a price list with no rule set is refused (`PricesNeedRuleSet`). The reader takes the schedule (`MlDsaSchedule`, `schedule.rs`) and judges each rule set's verifier gas against the prices in force while it is. `rules_at` is given the settings of the block, `MlDsaSchedule::at(timestamp)`; the engines call it so.

## Vectors

| File | What |
|---|---|
| `vectors/eip8141-transaction-hash-vectors.json` | The EIP's five hash vectors at the pinned revision, unchanged. SHA-256 `3a5360d7a05b1139e922e84ea5a9d1f4efe0c6f032a3a99df54b395c5316200d`. |
| `vectors/frames.json` | Transactions and the answers the rules must give: hashes, malformed encodings, static rules, fees, settlement, the whole approval table, scripted frame loops, receipts, the activation rule, the values of the opcodes. |
| `vectors/claims65.json` | ML-DSA-65 proof frames with real signatures: valid, wrong key hash, short and long proofs, too little gas, another message, the other level's proof, flipped bits, and targets that are not protocol verifiers. |
| `vectors/claims87.json` | The same cases for ML-DSA-87 at `0x7714` (proof of 7,219 bytes), with real signatures. |
| `vectors/claims-slh128s.json` | The same cases for SLH-DSA-SHA2-128s at `0x7715` (proof of 7,888 bytes), with real signatures. Its head holds the key's seed (48 bytes: SK.seed, SK.prf and PK.seed) and the settings the cases were made for: the ML-DSA prices, the `ostiaSlhDsa` figures and the gas of the three rows. |
| `vectors/verifiers.json` | The table of verifiers: each row's address, precompile, and key and signature lengths. |

`src/bin/frames-vectors.rs` writes the last five. Every expected value in `frames.json`, `claims65.json`, `claims87.json` and `claims-slh128s.json` is worked out there from its own RLP writer and plain arithmetic, not by calling the crate. `verifiers.json` is the crate's `VERIFIERS` written out; `tests/verifiers.rs` holds the file to the design's values and to the precompile crate's sizes:

```
cargo run --locked --release --features vectors --bin frames-vectors > vectors/frames.json
cargo run --locked --release --features vectors --bin frames-vectors -- claims > vectors/claims65.json
cargo run --locked --release --features vectors --bin frames-vectors -- claims87 > vectors/claims87.json
cargo run --locked --release --features vectors --bin frames-vectors -- claims-slh128s > vectors/claims-slh128s.json
cargo run --locked --release --features vectors --bin frames-vectors -- verifiers > vectors/verifiers.json
```

CI makes both again from the fixed seed and fails on any difference. The crate's tests replay the claim files; the node's and the guest's adapters are to replay them as well. The ML-DSA crate's own `vectors/mldsa.json` is replayed through the ML-DSA-65 verifier for every vector whose message is 32 bytes.
