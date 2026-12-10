# The differential run and the load run of the frame transaction work

Two engines run every block of the chain: the node (reth with the frame transaction support), which builds it, and the guest (the program the zkVM proves), which validates it. This folder shows, block by
block, that they agree, and records what a block costs in the zkVM.

| What | Where |
|---|---|
| The corpus: the transactions and the accounts | `node/tests/frames_corpus.rs` (checked in the node's own block executor by its tests; `write_corpus` writes the files) |
| The driver: genesis, the blocks on a node, the check, the cut, the report | `diff.py` (`test_diff.py` tests the parts that need no node) |
| The run on the build machine | `run.sh` |
| The proofs of the blocks (a GPU machine) | `prove.sh` |
| The prices of the run | `prices.json` |
| The flags of the node the run starts | `static.sh` |
| The dry run at today's prices | `RESULTS-dry-run-2026-12-10.md` |

## What a run does

1. **The corpus** (`node/tests/frames_corpus.rs`). Type `0x06` transactions of the test account (`accounts/frames/`), signed with real ML-DSA keys, and the accounts they need:
   - `ci-*`: the steps of the test account's CI path at both levels: the first send that deploys the account from a DEFAULT frame through a CREATE2 factory, a self-paid send, an atomic batch,
     a sponsored send, a batch that rolls back, a send with an expiry frame, and one block offered the refused cases beside a valid send (a forged proof, a wrong key hash, a claim over another
     message, a short proof, the other level's proof, a claim to `0x81a1`, an EOA's frame transaction, a wrong nonce, the same send twice), which the node must leave out.
   - `gen-*`: blocks of generated transactions from a fixed seed (sends, batches, sponsored sends, value transfers, calls that revert, logs, expiry frames, deploys), with type 2 transactions beside them.
   - `load65-*`, `load87-*`, `mixed-*`: blocks filled to the gas limit with ML-DSA-65 sends, with ML-DSA-87 sends, and with a mix of every kind at both levels. Each block is run in the node's own block
     executor before it is written: every transaction runs, the frames succeed or fail as the kind says, and a load block is within 2 per cent of the gas limit.
   - `cut*` and `after-cut-000`: candidates for the pre-check's cut, from accounts nothing else uses, and a block of one send after them.
2. **The genesis** (`diff.py genesis`): `network/genesis.json` with the corpus's accounts, a funded key (never printed), the probe contract of the chain test, and a caller that calls `0x14` n times on a valid
   input, and `ostiaMlDsa` and `ostiaFrames` from `prices.json`.
3. **The blocks** (`diff.py run`), on the node image, started only through `network/reth/launch.sh` (peer discovery off, no peers; `network/reth/check.sh` after each start; `static.sh` checks it):
   - before `ostiaMlDsa`: type 2 transfers; from it: the probe's calls to `0x12`, `0x13`, `0x14` (a plain account until `time87`, then valid and invalid known answers);
   - a block before the first rule set that is offered a frame transaction (the builder's own list call): the node leaves it out, and the same transaction is in the first block from the rule set's time;
   - from the rule set's time: the corpus, through the pool and the payload builder (`eth_sendRawTransaction`, a forkchoice update with attributes, `engine_getPayloadV5`), and the refused cases through the
     builder's list call (`testing_buildBlockV1`, started with `--testing.skip-invalid-transactions`);
   - 25 blocks of direct calls to `0x14`, two transactions of the caller each, sized by the node's own gas estimate;
   - each block is exported: `debug_getRawBlock`, `debug_executionWitness`, the header.
4. **The check** (`diff.py check`): for each block the input of the guest (`prover/make-input.sh`, which also writes the two slices), the guest natively (`guest-reth`'s example `native_run`: what `run`
   does, on the chain config of the input, in place of the zkVM's input and output), and the guest in `ziskemu`. The block hash, the state root, the receipts root and the gas used must be the node's, block by
   block. A block where they differ stops the check (`--stop-on-disagree`) and is not reported here. The native run accepts a block only when the state root, the receipts root, the gas used and the logs
   bloom that the guest works out are the header's; the emulator commits the block hash only on the same condition.
5. **The report** (`REPORT.md`, `results.jsonl`): for each class, the blocks, the agreement, the transactions and gas of a block, the emulator's cost and steps, the units per gas, and the pre-check's
   verdict for the block, read from the numbers the emulator measured (`builder/precheck.py`: the producer's own budgets and model).

## The load run

100 consecutive blocks from the rule set's time: 25 of ML-DSA-65 sends (`load65-*`), 25 of ML-DSA-87 sends (`load87-*`), 25 of direct calls to `0x14` (`call14-*`) and 25 of mixed sends (`mixed-*`). The
node and the guest agree on every block, and the emulator's cost per block is recorded and set beside the pre-check's model: predicted proof time = cost / 274,725,275 + 15 s against the budget of 120 s,
that is a cost of 28.85 G and at most 1,000 M emulator steps. The run is made to its end whatever a block costs, so that the engines can be compared; the producer's verdict is computed from the
measured numbers (`production_verdict`).

**The pre-check's cut, live** (`--cut`, on by default in `run.sh`). The run ends with candidate blocks filled to the gas limit. For each, the producer's pre-check runs on the node's own block, with its
own functions (`precheck.evaluate`, `precheck.select`): over the budget, the block is cut back to the longest prefix that fits, each try a block of exactly those transactions made the node's tip and
run in the emulator; what is kept is the block the node goes on from, and a block after it is built and checked like any other. A candidate that is within the real budget is cut under a lowered one
(`--cut-control`) and is marked as that control in the record: it shows the cut where no block is over.

**Prices.** `prices.json` has today's ML-DSA settings (`ostiaMlDsa`'s `base44`, `base65`, `perWord`, `base87`, an `ostiaFrames` entry's `mldsa65Gas`, `mldsa87Gas`). The corpus's proof frames' limits and the
genesis follow them. The final load run uses the release prices from the ML-DSA price slice: `FRAMES_PRICES=<file of the same shape> tests/frames/differential/run.sh synthetic OUT`. Nothing else changes.

**Proving every block** needs a GPU machine, which this folder does not create or touch. `diff.py check` writes `OUT/prove/` (each block's input, `index.tsv`, the SHA-256 of the ELF); on a machine with the
prover installed and started (`prover/install.sh`, `prover/start.sh`) the one command is

    tests/frames/differential/prove.sh OUT

with `OUT/` copied there (`OUT/prove/`, `OUT/guest.elf`). It proves the blocks one after the other with `prover/prove-one.sh` (`CZE_PROOF_KIND` as there), records each block's proof time in
`OUT/prove/results.tsv`, and stops at a block whose proof fails.

## Real blocks

`run.sh real OUT` reads blocks, with their witnesses, from a copy of a chain's state folder (`genesis.json`, `jwt.hex`, `reth-data`): `FRAMES_REAL_STATE`, `FRAMES_REAL_FROM`, `FRAMES_REAL_TO`,
`FRAMES_REAL_FRAMES_TIME`. A scratch node is started on the copy, only through `launch.sh` (discovery off, no peers, `check.sh` after the start), and read with read-only calls over the loopback
(`diff.py fetch` refuses any other address). It must be a copy, never the live folder, and the node must be able to give the witness of the blocks asked for (reth answers
`debug_executionWitness` only for blocks whose state it holds). Each block is checked under two chain configs: the chain's own (before the first rule set), and the same with a rule set that has
started at `FRAMES_REAL_FRAMES_TIME` (`diff.py real-genesis`), so that the blocks of types 0 to 4 are shown to run the same in the guest that has frame transactions.

## Not here

- The Lean specification's run over the same frame transactions (item 6 of the design, last sentence) is out: the Lean work is paused until the build-out is done.
- The final load run, which uses the release prices, follows the ML-DSA price slice.
- Every block proven needs the GPU run above.
