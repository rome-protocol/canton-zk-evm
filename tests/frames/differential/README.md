# The differential run and the load run of the frame transaction work

Two engines run every block of the chain: the node (reth with the frame transaction support), which builds it, and the guest (the program the zkVM proves), which validates it. This folder shows, block by
block, that they agree, and records what a block costs in the zkVM.

| What | Where |
|---|---|
| The corpus: the transactions and the accounts | `node/tests/frames_corpus.rs` (checked in the node's own block executor by its tests; `write_corpus` writes the files) |
| The driver: genesis, the blocks on a node, the check, the cut, the report | `diff.py` (`test_diff.py` tests the parts that need no node) |
| The run on the build machine | `run.sh` |
| The proofs of the blocks (a GPU machine) | `prove.sh` |
| The prices of the run | `prices.json` (today's), `prices-release.json` (the release's shape) |
| The flags of the node the run starts | `static.sh` |
| The dry run at today's prices, at a gas limit of 30 M | `RESULTS-dry-run-2026-12-10.md` |
| The dry run at today's prices, at TestNet's gas limit of 60 M | `RESULTS-dry-run-60M-2026-12-10.md` |
| A short run on the release's shape (the engines agree, the block at the price change included) | `RESULTS-release-shape-2026-12-10.md` |
| The final load run: 100 load blocks at the release's prices and 60 M, the pre-check's cut, the package of the inputs for the proof run | `RESULTS-final-load-2026-12-10.md` (`RESULTS-final-load-index.tsv`, `RESULTS-final-load-inputs.sha256`, `RESULTS-final-producer-shape-inputs.sha256`) |
| The differential run on 536 real TestNet blocks, before the first rule set and from a test time | `RESULTS-final-real-blocks-2026-12-10.md` (`real-final-blocks.tsv`) |
| The ML-DSA prices measured in real blocks on the final guest: the cost of one call to `0x12`, `0x13`, `0x14` and of one proof frame to `0x7713`, `0x7714`, against each price | `RESULTS-real-block-prices-2026-12-11.md` |

## What a run does

1. **The corpus** (`node/tests/frames_corpus.rs`). Type `0x06` transactions of the test account (`accounts/frames/`), signed with real ML-DSA keys, and the accounts they need:
   - `ci-*`: the steps of the test account's CI path at both levels: the first send that deploys the account from a DEFAULT frame through a CREATE2 factory, a self-paid send, an atomic batch,
     a sponsored send, a batch that rolls back, a send with an expiry frame, and one block offered the refused cases beside a valid send (a forged proof, a wrong key hash, a claim over another
     message, a short proof, the other level's proof, a claim to `0x81a1`, an EOA's frame transaction, a wrong nonce, the same send twice), which the node must leave out, and one block with a send to a contract verifier that calls SHA-256 and ML-DSA-65.
   - `gen-*`: blocks of generated transactions from a fixed seed (sends, batches, sponsored sends, value transfers, calls that revert, logs, expiry frames, deploys), with type 2 transactions beside them.
   - `load65-*`, `load87-*`, `mixed-*`: blocks filled to the gas limit of the run (`FRAMES_GAS_LIMIT`) with ML-DSA-65 sends, with ML-DSA-87 sends, and with a mix of every kind at both levels. Each block is run in the node's own block
     executor before it is written: every transaction runs, the frames succeed or fail as the kind says, and a load block is within 2 per cent of the gas limit.
   - `cut*` and `after-cut-000`: candidates for the pre-check's cut, from accounts nothing else uses, and a block of one send after them.
2. **The genesis** (`diff.py genesis`): `network/genesis.json` with the corpus's accounts, a funded key (never printed), the probe contract of the chain test, and a caller that calls `0x14` n times on a valid
   input, and `ostiaMlDsa` and `ostiaFrames` from `prices.json`.
3. **The blocks** (`diff.py run`), on the node image, started only through `network/reth/launch.sh` (peer discovery off, no peers; `network/reth/check.sh` after each start; `static.sh` checks it):
   - before `ostiaMlDsa`: type 2 transfers; from it: the probe's calls to `0x12`, `0x13`, `0x14` (a plain account until `time87`, then valid and invalid known answers);
   - a block before the first rule set that is offered a frame transaction (the builder's own list call): the node leaves it out, and the same transaction is in the first block from the rule set's time;
   - from the rule set's time: the corpus, through the pool and the payload builder (`eth_sendRawTransaction`, a forkchoice update with attributes, `engine_getPayloadV5`), and the refused cases through the
     builder's list call (`testing_buildBlockV1`, started with `--testing.skip-invalid-transactions`);
   - the price blocks (`price-12-n0`, `price-12-n10`, and the same for `0x13` and `0x14`: a caller of the valid input at a message of 0 bytes, 0 and 10 calls) and the four sends of the `pf*` class (a send with its proof frame once and 1 + 10 times, the builder's list call), from which the cost of one call and of one proof frame is read as the difference of two blocks;
   - 25 blocks of direct calls to `0x14`, as many transactions of the caller as the cap of 16,777,216 gas on one transaction needs to fill the gas limit (two at 30 M, four at 60 M), sized by the node's own gas estimate;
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
that is a cost of 28.85 G and at most 1,000 M emulator steps, and the emulator's wall time against the pre-check's own timeout of 40 s (the pre-check kills the emulator there, and the block is over the
budget whatever it costs). The run is made to its end whatever a block costs, so that the engines can be compared; the producer's verdict is computed from the measured numbers
(`production_verdict`: the wall time first, then the steps, then the cost).

**The gas limit.** `FRAMES_GAS_LIMIT` (default 60,000,000, TestNet's) is one setting of the run: the corpus's blocks are filled to it, the genesis has it as its gas limit, the run's copy of `PINS` has it as
`GAS_CAP` (the node's `--builder.gaslimit` and `--rpc.gascap`; `diff.py pins`, checked by `static.sh`), and the blocks of `0x14` calls are as many transactions as the per-transaction cap needs. The allowance of the
pre-check's budget is 28.85 G of cost for the block, which is **962 units for each gas at 30 M and 481 at 60 M**: a class that costs more per gas than that does not fit when it is full, and the pre-check cuts it. The
report prints the allowance, each class's units per gas, and the emulator's wall time.

**The fee market.** A cut block lowers the base fee only when it holds less than the target (half the limit). At 60 M the ML-DSA cuts stay over the target and the fee keeps rising; the 0x14 cut is under the target and the fee falls. The report has each class's gas over the target (half the limit) and the change of the next block's base fee.

**The pre-check's cut, live** (`--cut`, on by default in `run.sh`). The run ends with candidate blocks filled to the gas limit, one of each class (`cut65`, `cut87`, `cutmixed` and `0x14` calls). For each, the
producer's pre-check runs on the node's own block, with its own functions (`precheck.evaluate`, `precheck.select`) and its own limits (the emulator timeout of 40 s, 64 tries, 300 s of search): over the budget, the
block is cut back to the longest prefix that fits, each try a block of exactly those transactions made the node's tip and run in the emulator; what is kept is the block the node goes on from, and a block
after each candidate is built and checked like any other. A candidate that is within the real budget is cut under a lowered one (`--cut-control`) and is marked as that control in the record: it shows the cut
where no block is over.

**Prices.** A prices file has two shapes.

- Today's (`prices.json`, the default): the live ML-DSA settings (`ostiaMlDsa`'s `base44`, `base65`, `perWord`, `base87`, an `ostiaFrames` entry's `mldsa65Gas`, `mldsa87Gas`). The chain has them from genesis, `0x12` and `0x13`
  start at 1,000, `0x14` at 2,000 and the rule set at 3,000.
- The release's (`prices-release.json`): the same keys, which are the first entry (today's prices), and a list `prices` of one entry without a time, the prices from the release (23,906 / 37,287 / 56,743, 6 per word),
  with `mldsa65Gas` and `mldsa87Gas` the verifiers' gas from then (37,700 and 57,300). The config the run writes is the one the reader of the node and the guest takes: the list's time, `time87` and the rule set's time are one number
  (3,000), so `0x14` is a plain account until then, the blocks before it are at today's prices, and the blocks from it at the release's. The plan follows: `0x12` and `0x13` are called in a block before 3,000
  (`mldsa-12-13`, `mldsa-before-t`) and in the first block from it (`ci-01-first-send`, the block at the price change, with the known answers of `0x12`, `0x13` and `0x14` beside the first frame
  transaction); the corpus's executor prices its blocks by the same schedule (`node/tests/frames_corpus.rs` reads the config `diff.py config` writes with the reader itself).

The corpus's proof frames' limits and the genesis follow the file. The final load run uses the release's: `FRAMES_PRICES=tests/frames/differential/prices-release.json tests/frames/differential/run.sh synthetic OUT`, from the repository root.
`run.sh` turns `FRAMES_PRICES` into an absolute path before any step uses it (the corpus test runs in `node/`) and stops if it is not a file; `run.sh prices` prints the path it would use, and `static.sh` checks it from the root and from `node/`. Another
release's prices are another file of that shape.

**Proving every block** needs a prover with a GPU, which this folder does not create or touch. `diff.py check` writes `OUT/prove/` (each block's input, `index.tsv`, the SHA-256 of the ELF); `pack-prove.sh` packs the inputs
of the classes of a run with the hash of each. A prover that also serves a live chain is shared through the builder's lock file (`--prover-lock`), and a `flock` excludes only the processes of one machine, so the command
runs **on the machine where the builder runs**, not on the prover's GPU host, with the builder's lock file and the prover's coordinator named:

    OSTIA_PROVER_LOCK=<the builder's --prover-lock file> ZISK_COORDINATOR_URL=<the prover's coordinator> CZE_PROOF_KIND=<stark or plonk> tests/frames/differential/prove.sh <the packed folder> [FIRST_LINE]

That machine needs a checkout of this repository, ZisK's client `cargo-zisk` for the prover's key family (`prover/install.sh`; a STARK run needs no PLONK key, Node or snarkjs) and a route to the coordinator. The prover is started
already (`prover/start.sh`); the script starts nothing. `prove.sh` refuses a lock file that does not exist on the machine it runs on. Before each block it waits for `<lock>.want` to be free (a live proof that waits holds it, and the
checkpointer starts no fold while it is held), then proves the block with `prover/prove-one.sh` while it holds the lock (`CZE_PROOF_KIND` as there; plonk is the default and a prover with no PLONK key needs `stark`), records each block's proof time in
`OUT/prove/results.tsv`, and stops at a block whose proof fails. The time of the whole run, and what it does to a chain that shares the prover, are in the record of the run (`RESULTS-final-load-2026-12-10.md`).

## Real blocks

`run.sh real OUT` reads blocks, with their witnesses, from a copy of a chain's state folder: `FRAMES_REAL_STATE`, `FRAMES_REAL_FROM`, `FRAMES_REAL_TO`, `FRAMES_REAL_FRAMES_TIME`. Only two parts of the copy are
used, its `genesis.json` and its `reth-data`; the scratch node gets a `jwt.hex` of its own, generated for the run (`diff.py scratch`), and never the copy's. A scratch node is started on them, only through `launch.sh`
(discovery off, no peers, `check.sh` after the start), and read with read-only calls over the loopback
(`diff.py fetch` refuses any other address). It must be a copy, never the live folder, and the node must be able to give the witness of the blocks asked for (reth answers
`debug_executionWitness` only for blocks whose state it holds). Each block is checked under two chain configs: the chain's own (before the first rule set), and the same with a rule set that has
started at `FRAMES_REAL_FRAMES_TIME` (`diff.py real-genesis`), so that the blocks of types 0 to 4 are shown to run the same in the guest that has frame transactions. Each config checks a copy of the exported blocks of its own (`diff.py check
--blocks-from`), so that the input files of one config are not the other's.

With a prices file of the release's shape (`FRAMES_PRICES=.../prices-release.json`) the from-T config keeps the copy's own `ostiaMlDsa` prices as the first entry, has the list at `FRAMES_REAL_FRAMES_TIME` with the release's
prices, `time87` at that time (the reader's rule), and the file's verifier gas (37,700 and 57,300). Under this config a copied block at or after that time that calls `0x12`, `0x13` or `0x14` is priced at the release's prices and
does not match the chain's header, and a copied block before it that calls `0x14` on a chain where `0x14` is live is a call to a plain account, which does not match either. Such a range is checked with the time set after it,
and the blocks that call `0x14` under `real-before-t`, the chain's own config.

## Not here

- The Lean specification's run over the same frame transactions (item 6 of the design, last sentence) is out: the Lean work is paused until the build-out is done.
- The proof of the 100 load blocks (`RESULTS-final-load-2026-12-10.md`) is the one run left: it needs a prover machine and the prover's lock, and is made by the operator of that machine.
