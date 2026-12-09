# Replaying the frame transaction fixtures in both engines

The node and the proven program (the guest) each replay the Ethereum execution-spec fixtures that the frame transaction work fills (`tests/frames/eels/`),
and every case must give what the fixture says: the state root, the receipts root, the gas used, the logs bloom and, for an invalid case, a refusal.

| | Where | How |
|---|---|---|
| the reader | `fixture.rs` | One file, included by both harnesses with `#[path]`: state tests and blockchain tests, the specs' own format. It depends on `serde_json`, `alloy-primitives`, `alloy-rlp` and `alloy-trie` only. |
| the node | `node/tests/conformance.rs` | reth's block executor over the node's primitives and EVM (`OstiaEvmConfig`): the pre-execution changes, each transaction with its sender, the end of the block. Every block of a chain runs, with the state after one carried into the next. |
| the guest | `guest/crates/clients/reth/guest/tests/frames_conformance.rs` | The guest's own stateless validation: the pre-state's witness, the block, the keys of its transactions. A state test becomes a block whose header carries the fixture's roots. The first block of a chain runs; a later block needs the state after the one before it, which the fixture does not carry, and is skipped. |

A valid case is accepted (the guest: with the header's own hash) and gives the fixture's roots; the harness never reads an expected value from an engine. An invalid case
is refused: by the rule it names when it names one (`expectRule`, a key of this repository's own: the name of the core crate's error), and otherwise by an
invalid-transaction error of the class the specs give (`TYPE_6_INVALID_FRAME_FORMAT`, `TYPE_6_INVALID_FRAME_EXECUTION`). A case of a network this repository does not run is skipped, with the reason.

## What is replayed

`FRAMES_FIXTURES` names the folders (separated by `:`); with none set, `sample/`. `FRAMES_FILTER` limits a run to the case ids that contain it. In the guest's test,
`FRAMES_DIAG` also prints, for a state test its validation refused, the frame statuses and gas of the guest's EVM beside the fixture's.

`sample/` is 24 files copied unchanged from the fixtures that `tests/frames/eels/` fills (17 blockchain-test files and 7 state-test files: valid sends, the refusals,
atomic batches, value transfers, the transition across the first rule set's time). `SHA256SUMS` holds the SHA-256 of each file, which is the entry for that file in the
fill's `fixtures/MANIFEST.sha256`; `check.sh` checks them. All of the fixtures replay with a run on the unpacked archives:

```
python3 tests/frames/eels/pack.py unpack OUT
FRAMES_FIXTURES=OUT/blockchain_tests:OUT/state_tests  cargo test --locked -p guest-reth --test frames_conformance -- --nocapture   # in guest/bin/guests/stateless-validator-reth
FRAMES_FIXTURES=OUT/blockchain_tests:OUT/state_tests  cargo test --release --locked --test conformance -- --nocapture             # in node/
```

Both builds need `LIBCRUX_DISABLE_SIMD128=1 LIBCRUX_DISABLE_SIMD256=1`, as the other tests of these crates do.
