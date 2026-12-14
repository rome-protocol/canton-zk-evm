# Replaying the frame transaction fixtures in both engines

The node and the proven program (the guest) each replay execution-spec fixtures, and every case must give what the fixture says: the state root, the receipts
root, the gas used, the logs bloom and, for an invalid case, a refusal for the rule it is about.

| Folder | What it holds |
|---|---|
| `sample/` | 24 files copied unchanged from the fixtures of the port (`tests/frames/eels/`): valid sends, refusals, atomic batches, value transfers, the transition across the first rule set's time. `SHA256SUMS` records each file's hash. |
| `ar/` | The adapter vectors AR1 to AR14 of the design, one vector each, as EELS state tests (202 tests; the transition vectors, which need blocks on both sides of the fork's time, as blockchain tests: `adapter_transition/`, copied by the folder's name in the path). `ar/src/` holds the EELS sources, `ar/fill.sh` fills them with the port's fork (the commit in `PORT-PIN`), `ar/rules.py` writes `ar/fixtures/` and `ar/MANIFEST.sha256`, and names each invalid vector's rule (`ar/RULES.tsv`, `expectRule`). The expected values are the Python spec's. |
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

## Cases of the design that rule set 1 cannot reach

The design (5.6) names some cases that no transaction of rule set 1 can make. Each has the reason here, and the rule it was written for is held by another vector.

| Case | Why it cannot exist | Held by |
|---|---|---|
| AR9 `ar9-sponsor-dead-sender`, `ar9-approve-charge-oog` (an `APPROVE` with payment when `tx.sender` is dead) | The sender approves execution in a frame that runs its own code, and an account with no code runs the default code, whose VERIFY branch reverts, so a sender that is dead (no code, nonce 0, no balance) can never be approved for. A sender with code is not dead. | `test_ar9_a_dead_sender_cannot_approve` (invalid), `test_ar9_sponsor_pays_for_a_contract_sender_at_nonce_0` (no charge) |
| AR13 `APPROVE` of execution by a non-sender, at the instruction | An approval scope has to be in the frame's flags, and a frame whose flags allow execution must target the sender (a static rule of the transaction), so the instruction never runs for another account with that scope. | `test_ar13_approve_by_a_non_sender`: the transaction is refused by that static rule |
| AR4 `ORIGIN` in a PROOF frame; AR12 `GASPRICE` in a PROOF frame | A protocol verifier's proof frame runs no EVM code, and a contract verifier runs in the pure context, where both instructions halt. | `test_ar3_banned_opcodes` (`ORIGIN`, `GASPRICE`) |

Every replay builds each fixture's chain config with `0x12` and `0x13` from time 0 and `0x14` from the first rule set's time, which is the fixture's network (0 for `Ostia`, the fork's time for the transition), so a call to `0x14` before that time is a call to an account with no code.

The network `OstiaRuleSet2AtTime30k` is rule set 1 and the ML-DSA release prices from time 0 and, from time 30,000 (`fixture::rule_set_2_time`), `ostiaSlhDsa` and a rev-2 entry that holds all three verifiers, with the figures of the head of `guest/frames/vectors/claims-slh128s.json`: `0x15` to `0x17` are served and `0x7715` is a claim-only verifier from that time, and an ordinary account before it. Its cases in `blocks/` are the `-87` cases made again for `0x7715` (`-slh128s`), `bad-before-t2-slh128s`, `slhdsa-transition` (a call to `0x15` one second before the time and at it), `call-7715-before-t2` and `call-7715-at-t2`, and `valid-pure-0x15-at-t2` and `bad-pure-0x15-before-t2` (a contract verifier that calls `0x15` in the pure context).
