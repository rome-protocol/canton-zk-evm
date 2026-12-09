# Replaying the frame transaction fixtures in both engines

The node and the proven program (the guest) each replay execution-spec fixtures, and every case must give what the fixture says: the state root, the receipts
root, the gas used, the logs bloom and, for an invalid case, a refusal for the rule it is about.

| Folder | What it holds |
|---|---|
| `sample/` | 24 files copied unchanged from the fixtures of the port (`tests/frames/eels/`): valid sends, refusals, atomic batches, value transfers, the transition across the first rule set's time. `SHA256SUMS` records each file's hash. |
| `ar/` | The adapter vectors AR1 to AR14 of the design, one vector each, as EELS state tests (and the transition vectors as blockchain tests). `ar/src/` holds the EELS sources, `ar/fill.sh` fills them with the port's fork (the commit in `PORT-PIN`), `ar/rules.py` writes `ar/fixtures/` and `ar/MANIFEST.sha256`, and names each invalid vector's rule (`ar/RULES.tsv`, `expectRule`). The expected values are the Python spec's. |
| `blocks/` | The hand-built invalid blocks of the design (5.5 item 8), as blockchain tests, each with its rule. The node builds the valid block of each level, and each invalid one is that block with one thing changed and the transactions root recomputed: `bad-no-payer`, `bad-verify-fails`, `bad-proof-*` at both levels, `bad-sender-before-approval`, `bad-nonce-minus-1` and `-plus-1`, `bad-max-fee`, `bad-static-*`, `bad-before-t`. `node/tests/conformance_blocks/blocks.rs` writes them (`FRAMES_WRITE_BLOCKS=1`) and checks that the folder is what the node builds. |

| | Where | How |
|---|---|---|
| the reader | `fixture.rs` | One file, included by both harnesses: state tests and blockchain tests, the specs' own format; the rule of an engine's refusal; the table of exception classes; the tally. |
| the node | `node/tests/conformance.rs` | reth's block executor over the node's primitives and EVM (`OstiaEvmConfig`): each block of a chain with the state after the one before it. |
| the guest | `guest/crates/clients/reth/guest/tests/frames_conformance.rs` | The guest's own stateless validation: each block with a witness of the state that the guest's own execution of the block before left (its root is the header's). A state test becomes a block whose header carries the fixture's roots. |
| the emulator | `zisk.sh` | The guest's replay writes each case as an input of the guest's ELF; `zisk.sh` builds the ELF for each chain config and runs each case in `ziskemu`. |

A valid case is accepted (the guest: with the header's own hash). An invalid case must be refused for the rule it names (`expectRule`, the name of the core crate's error), and
otherwise for a rule its exception class allows (`class_rules`: a class nobody mapped fails the run). A refusal for anything else (a witness node that is missing, a header or
gas that differs) is not the refusal the case is about. A transaction that does not decode is refused by the decoder's rule, which the class must allow.

A run fails if it replays nothing, skips a case, fails one, or does not replay the pinned count: `replayed.count` for this folder's own run, `FRAMES_EXPECT_COUNT` for any other. Each
engine also has controls: a changed expected value (a root, the gas, a receipt, a class, a rule) must make a case fail, and a block refused for a missing witness node is not a
refusal for a rule.

`FRAMES_FIXTURES` names other folders (separated by `:`); `FRAMES_FILTER` limits a run to the case ids that contain it; `FRAMES_OBSERVE` prints each refusal's class and rule; in the guest's
test `FRAMES_DIAG` prints the frames of a refused valid case beside the fixture's.

## The port's full fixtures

`tests/frames/eels/fixtures/*.tar.xz` are the port's fill. `full.sh OUT` checks that the archives hold the manifest's files, unpacks them, and checks that the manifest is the one
`full.count` was made for; CI then replays them in both engines (the guest's job and the node image's `conformance-full` stage), none skipped. By hand:

```
tests/frames/conformance/full.sh OUT
FRAMES_FIXTURES=OUT/blockchain_tests:OUT/state_tests FRAMES_EXPECT_COUNT=N cargo test --locked -p guest-reth --test frames_conformance   # in guest/bin/guests/stateless-validator-reth
FRAMES_FIXTURES=OUT/blockchain_tests:OUT/state_tests FRAMES_EXPECT_COUNT=N cargo test --release --locked --test conformance             # in node/
```

Both builds need `LIBCRUX_DISABLE_SIMD128=1 LIBCRUX_DISABLE_SIMD256=1`, as the other tests of these crates do.
