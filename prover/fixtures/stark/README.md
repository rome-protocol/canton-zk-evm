# Proofs of three blocks, both kinds

Three consecutive blocks of a throwaway chain, each with its proof as a plain STARK and as the wrapped PLONK proof, for the tests of the proof check (the sidecar's, the explorer's, the builder's). `prover/fixtures/` has one block with a wrapped proof only; these have both kinds of proof for the same blocks, so a test can present a block with the proof of the other kind.

| File | What it is |
|---|---|
| `block<N>.json` | the block, in the format of `../block1.json`: its hash, its header and its transaction list in the block's own encoding (the header hashes to `hash`, each transaction to its hash) |
| `block<N>.stark` | the plain STARK of the block, as `cargo-zisk remote prove -e <guest ELF> -i <input>` saves it (no `--plonk`, no `--minimal`; the Poseidon1 key): 369,776 bytes. It verifies with `cargo-zisk verify -p block<N>.stark` and with the `zisk-verifier` crate under the release's compiled-in key and the program key below |
| `block<N>.wrapped-proof.hex` | the wrapped PLONK proof of the same block as `prover/prove-one.sh` writes it: 1,344 bytes as hex, the four fields one after the other (`proofBytes`, `programVK`, `rootCVadcopFinal`, `publicValues`) |
| `manifest.json` | the list the sidecar's real-proof tests read (`sidecar/tests/stark_real.rs`): `programVK` and `rootC` (the pins above, 64 hex each) and `cases`, one per block with `name`, `proof` (the `.stark` file), `number`, `blockHash`, `header` and `txs` (hex, copied from `block<N>.json`) |
| `SHA256SUMS` | the SHA-256 of each file |

## Facts

| | |
|---|---|
| ZisK | 1.4.0-alpha at `ZISK_COMMIT` of `PINS` (64a1f166), GPU build, Poseidon1 proving key |
| Guest | the ELF `prover/build-guest.sh` builds, SHA-256 `GUEST_ELF_SHA256` of `PINS` |
| `programVK` | `GUEST_PROGRAM_VK` of `PINS` (`0xce6eccb4...98fe`), in every proof of both kinds |
| `rootC` | `GUEST_ROOT_C` of `PINS` (`0xe9414e13...6e66`), the Poseidon1 `vadcop_final` key, also the one compiled into `zisk-verifier` |
| Chain | chain id 770101, the guest's own chain settings; the genesis is `network/genesis.json` plus funded throwaway accounts and one test contract. The keys were not kept |
| Public values | in both kinds the 64 slots hold the block hash in the one layout the sidecar accepts (`sidecar/src/lib.rs` `committed_hash`); checked for all six proofs |

| Block | Hash | Parent | Transactions | Gas used |
|---|---|---|---|---|
| 1 | `0xf935ccc6...3c40` | `0xef1af1ea...6137` | 1 (a plain transfer) | 21,000 |
| 2 | `0xa59f7a8f...0fe5` | block 1 | 1 (a token transfer) | 91,089 |
| 3 | `0x3c542043...8cd` | block 2 | 3 (a swap and two plain transfers) | 139,849 |

The full hashes are in the `.json` files.

## Notes

- To run the sidecar's real-proof tests on these files, name this folder in `SIDECAR_STARK_FIXTURES` (the tests look in `sidecar/tests/fixtures/stark/` otherwise) and run `cargo test --test stark_real -- --ignored`. The tests are not wired to this folder by this change.

- **A STARK is not a function of the block.** Each proving job draws its own random seed, so two proofs of the same block are different valid proofs; these files are one proof each, and the hashes in `SHA256SUMS` are of these bytes.
- The three blocks are consecutive, so a test can place a switch between two of them (a block of one kind, then the next of the other) and use a proof of one kind for a block of the other.
- These proofs belong to this chain only: its block hashes are not any other chain's.
