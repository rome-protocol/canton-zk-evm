# The dry run at today's prices, 2026-12-10, at TestNet's gas limit of 60 M

`run.sh synthetic` at commit `d94e4402` of this branch (the node image and the guest are those of the 30 M record: `main` at `6838e918` with this branch; the commits since change the run's scripts and the corpus's
test file, not the node or the guest), with `FRAMES_GAS_LIMIT=60000000` (the corpus, the genesis, and `GAS_CAP` of the run's copy of `PINS`, so the node's `--builder.gaslimit` and `--rpc.gascap`, are 60,000,000), with
`prices.json` as it is (`base44` 39,168, `base65` 65,720, `perWord` 42, `base87` 112,000, `mldsa65Gas` 66,200, `mldsa87Gas` 112,600) and the same guest (ELF SHA-256
`43eea83354b982ce64c2d5d37578db1cc568bc60c90cf60e281f31487776578a`: the guest depends on the chain config, which the gas limit does not change). The pre-check's cut ran with the producer's own limits: its
emulator timeout of 40 s, 64 tries and 300 s of search. The record at 30 M is `RESULTS-dry-run-2026-12-10.md`. The final load run follows the ML-DSA price slice, with its release prices in `FRAMES_PRICES`.

Blocks checked: 142; the engines agree with the node on 142 (block hash, state root, receipts root and gas used, natively and in the emulator). The load run's 100 blocks are blocks 35 to 134, consecutive.

The pre-check's model: predicted proof time = cost / 274,725,275 + 15 s; the budget is 120 s, which is a cost of 28.85 G and at most 1000 M emulator steps. At a gas limit of 60 M that is **481 units of cost for each
gas** (962 at 30 M): a block that costs more per gas than that cannot be proven in the budget when it is full.

| class | blocks | agree | txs/block | gas fill (min) | cost per block, G | units per gas | predicted s | emulator s (max) | pre-check verdicts | steps M (max) | gas vs target | base fee after the block |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| load65 | 25 | 25 | 264 | 99.6% | 31.96 | 534.8 | 131.4 | 24.0 | cost 25 | 211 | 1.99 | +12.41% |
| load87 | 25 | 25 | 196 | 99.6% | 34.80 | 582.7 | 141.7 | 44.8 | cost 22, time 3 | 226 | 1.99 | +12.39% |
| mixed | 25 | 25 | 206 | 99.8% | 33.56 | 560.6 | 137.2 | 25.0 | cost 25 | 220 | 2.00 | +12.45% |
| call14 | 25 | 25 | 4 | 98.6% | 79.69 | 1,347.5 | 305.1 | 58.1 | time 25 | 512 | 1.97 | +12.14% |
| cut65 | 1 | 1 | 237 | 89.4% | 28.77 | 536.1 | 119.7 | 21.6 | ok | 190 | 1.79 | +9.86% |
| cut87 | 1 | 1 | 161 | 81.8% | 28.69 | 584.8 | 119.4 | 21.3 | ok | 187 | 1.64 | +7.94% |
| cutmixed | 1 | 1 | 175 | 85.0% | 28.68 | 562.4 | 119.4 | 21.2 | ok | 188 | 1.70 | +8.75% |
| cut14 | 1 | 1 | 1 | 27.7% | 22.81 | 1,372.5 | 98.0 | 17.1 | ok | 146 | 0.55 | -5.58% |
| after the cuts | 4 | 4 | 1 | 0.0% | 0.57 / 0.60 / 0.69 | | 17.5 | 1.1 | ok 4 | 4 | 0.00 | -12.46% |

The older stock types, the ML-DSA precompile blocks, the CI cases and the generated blocks (34 blocks) are as at 30 M: `REPORT.md` of the run has them all, and they agree.

## What the numbers say

- **(a) Units per gas against the allowance.** At 60 M the allowance is 481 units for each gas; at 30 M it is 962. Today's prices give 534.8 (ML-DSA-65 sends), 582.7 (ML-DSA-87 sends), 560.6 (mixed sends) and
  1,347.5 (direct calls to `0x14`) units for each gas at 60 M (544, 592, 570 and 1,357 at 30 M: a send's cost per gas hardly moves with the limit). **Every class is over 481 at 60 M**, by 11, 21, 17 per cent and 2.8
  times, so a block of any of them that fills the gas limit is over the pre-check's budget: 32.0 G, 34.8 G, 33.6 G and 79.7 G against 28.85 G. The statements that the ML-DSA blocks are within the budget hold at a
  gas limit of 30 M only.
- **(b) The pre-check's real cut, of a full candidate of each class.** The producer's own `precheck.select`, with the real budgets (no lowered control; the verdict of each full candidate was over the budget):
  - ML-DSA-65: 264 sends (`cost`, 131.4 s predicted) cut to 237 (28.77 G, 119.7 s predicted, 21.6 s in the emulator) in 10 tries, 27 left waiting;
  - ML-DSA-87: 196 sends (`cost`, 141.7 s) cut to 161 (28.69 G, 119.4 s, 21.3 s) in 10 tries, 35 waiting;
  - mixed: 206 sends (`cost`, 137.2 s) cut to 175 (28.68 G, 119.4 s, 21.2 s) in 10 tries, 31 waiting;
  - `0x14` calls: 4 transactions of the caller; the emulator did not finish in 40 s (verdict `time`), so the first two tries have no cost; 2 transactions (`cost`, 179.0 s predicted); 1 transaction (22.81 G,
    98.0 s) kept in 3 tries, 3 waiting.
  No cut was exhausted (no try limit, no search time limit reached), no transaction was convicted. After each cut a block was built on the kept one (a transfer after the first, second and fourth; the corpus's
  one frame send after the third), and the engines agree on all four of them; the chain went on from each.
- **(c) The emulator's wall time against the pre-check's timeout of 40 s** (`DEFAULT_TIMEOUT`; `production_verdict` now checks it). On this machine, which is shared, the ML-DSA-65 and mixed blocks took 23 to 25 s and the ML-DSA-87 blocks 24 to 45 s, so at 60 M the cost limit (28.85 G, about 21 s in the emulator) binds before the timeout for them: **a cost of 28.85 G takes about 21 s, so the timeout would bind at about 55
  G**. Three ML-DSA-87 blocks (`load87-021` to `load87-023`) took 40.7 s, 44.8 s and 44.4 s with the same cost of 34.8 G as the others: that is the machine, not the block, and it shows that a block over the
  cost budget can also hit the timeout. The `0x14` blocks bind on both: 55 to 58 s in the emulator at 79.7 G, all over 40 s (the pre-check's first try of the candidate was killed at 40 s). The kept blocks took 17 to 22 s.
- **(d) The fee market.** A block full to the limit raises the base fee by 12.4 per cent (a full block is twice the target of 30 M). A cut block is under-full, but at 60 M the ML-DSA cuts hold 82 to 89 per cent of
  the limit (49 to 54 M of gas, 1.64 to 1.79 times the target), so the fee still rises after them (+9.9, +7.9 and +8.8 per cent): the pre-check does not make the chain look idle. The cut `0x14` block does:
  one transaction holds 16.6 M gas (0.55 of the target), so the base fee falls by 5.6 per cent after it, and a block cut to the budget holds at most 28.85 G / 1,372 units = 21 M gas of `0x14` calls, always under
  the target, so a chain of such blocks lowers the fee by at least 3.75 per cent per block. The next block here, a transfer, is nearly empty and the fee falls 12.5 per cent after it.
- **Input sizes.** A full ML-DSA block's input is up to 1.54 MB (the prover's inline limit is 134 MB); the `0x14` blocks' are 0.02 MB.
- **The real-block path, rehearsed again with the changes.** A smoke run at 60 M kept its state folder; `run.sh real` took a copy of it, made the scratch node's state folder from the copy's `genesis.json` and
  `reth-data` and a new `jwt.hex` (65 bytes of hex, not the copy's; the copy's file is as it was, by its hash), started the node through `launch.sh` (`check.sh` passed), read blocks 1 to 3 with read-only calls and
  checked them under the two chain configs, each on its own copy of the blocks: the engines agree on all three under both, the two configs' inputs for each block differ (`prove/` of each holds its own), and the two
  guests' ELFs differ. No block of a live chain was run.
- **Not measured here:** real blocks of the TestNet (the scratch node on a copy of its state folder; `run.sh real`), the proof time of any block (the GPU run: the 142 inputs and the ELF are in the run's
  folder, `prove/`), direct calls to `0x12` and `0x13` in full blocks, the final prices.
