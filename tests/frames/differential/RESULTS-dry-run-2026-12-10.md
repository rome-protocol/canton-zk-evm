# The dry run at today's prices, 2026-12-10, at a gas limit of 30 M

This record is at a block gas limit of 30,000,000, the repository's own chain. TestNet's block gas limit is 60,000,000: the run at that limit is `RESULTS-dry-run-60M-2026-12-10.md`, and the statements below
that a block is within the budget hold at 30 M only.

`run.sh synthetic` at commit `3f62045d` (this branch merged with `main` at `6838e918`: the node image and the guest are built from that tree), on the node image of that tree (reth 2.11.0 with the
frame transaction pool and payload builder), with `prices.json` as it is (`base44` 39,168, `base65` 65,720, `perWord` 42, `base87` 112,000, `mldsa65Gas` 66,200, `mldsa87Gas` 112,600), the chain's gas limit of 30,000,000 and the guest
built for that chain config (ELF SHA-256 `43eea83354b982ce64c2d5d37578db1cc568bc60c90cf60e281f31487776578a`, with `libcrux-sha3`'s Keccak-f routed to the accelerator). The final load run follows the ML-DSA
price slice, with its release prices in `FRAMES_PRICES`.

Blocks checked: 140; the engines agree with the node on 140.

The pre-check's model: predicted proof time = cost / 274,725,275 + 15 s; the budget is 120 s, which is a cost of 28.85 G and at most 1000 M emulator steps. At a gas limit of 30 M that is 962 units of cost for each gas: a block that costs more per gas than that cannot be proven in the budget when it is full.

| class | blocks | agree | txs/block (min-max) | gas fill (min) | cost per block, G (min / mean / max) | units per gas (max) | predicted s (max) | pre-check verdicts | steps M (max) |
|---|---|---|---|---|---|---|---|---|---|
| stock | 2 | 2 | 1-2 | 0.1% | 0.57 / 0.57 / 0.57 | 27084.3 | 17.1 | ok 2 | 3 |
| mldsa | 3 | 3 | 1-3 | 1.0% | 0.59 / 0.78 / 1.03 | 1894.2 | 18.7 | ok 3 | 6 |
| ci | 9 | 9 | 0-4 | 0.0% | 0.56 / 0.91 / 1.38 | 3033.1 | 20.0 | ok 9 | 8 |
| gen | 20 | 20 | 11-27 | 9.0% | 2.06 / 3.33 / 4.65 | 765.5 | 31.9 | ok 20 | 30 |
| load65 | 25 | 25 | 132-132 | 99.6% | 16.26 / 16.26 / 16.26 | 544.1 | 74.2 | ok 25 | 107 |
| load87 | 25 | 25 | 98-98 | 99.6% | 17.68 / 17.68 / 17.68 | 592.1 | 79.4 | ok 25 | 115 |
| mixed | 25 | 25 | 102-102 | 99.4% | 17.00 / 17.00 / 17.01 | 570.1 | 76.9 | ok 25 | 111 |
| call14 | 25 | 25 | 2-2 | 98.4% | 40.05 / 40.05 / 40.05 | 1357.2 | 160.8 | cost 25 | 257 |
| cut65 | 1 | 1 | 77-77 | 58.1% | 9.73 / 9.73 / 9.73 | 558.3 | 50.4 | ok 1 | 64 |
| cut87 | 1 | 1 | 57-57 | 57.9% | 10.53 / 10.53 / 10.53 | 606.1 | 53.3 | ok 1 | 68 |
| cutmixed | 1 | 1 | 60-60 | 57.7% | 10.13 / 10.13 / 10.13 | 585.2 | 51.9 | ok 1 | 66 |
| after | 2 | 2 | 1-1 | 0.1% | 0.57 / 0.63 / 0.69 | 27290.3 | 17.5 | ok 2 | 4 |
| cut14 | 1 | 1 | 1-1 | 55.4% | 22.81 / 22.81 / 22.81 | 1372.5 | 98.0 | ok 1 | 146 |

## What the numbers say

- **The engines agree on every block:** 140 blocks (the load run's 100 are blocks 35 to 134, consecutive), each natively and in the emulator: the block hash, the state root, the receipts root and the gas used
  are the node's. Before the first rule set (types 0 to 4, the probe's calls to `0x12`, `0x13`, `0x14`), at its time, and after it.
- **Near-gas-limit blocks.** 132 ML-DSA-65 sends fill a block to 99.6% (16.3 G of cost, 107 M emulator steps, 0.77 MB of input); 98 ML-DSA-87 sends to 99.6% (17.7 G, 115 M steps); 102 mixed sends to 99.4%
  (17.0 G, 111 M). The empty block costs 0.57 G, so a send costs about 119 M (ML-DSA-65), 175 M (ML-DSA-87) and 161 M (mixed average) units. At a gas limit of 30 M all three are within the pre-check's budget of 28.85 G (74 to 79 s
  predicted of 120 s) and under the 962 units of cost for each gas that a full block of 30 M gas can carry (544, 592 and 570); at 60 M the allowance is 481 units for each gas, and each of the three is over it.
- **Direct calls to `0x14` are over the budget when a block is full:** 2 transactions of the caller (147 and 114 calls) fill 98.4% of the gas (29.5 M) and cost 40.1 G (257 M steps), 1,357 units for each gas and a
  predicted 160.8 s. The pre-check's verdict for each of the 25 blocks is `cost`. A call costs about 151 M units against a gas of 112,000 (a vector's gas; the call's own cost with the copy of its input is about
  112,800), so a full block of them is 1.39 times the budget; at the chain's gas limit a call would have to be priced at about 157,000 gas for a full block to fit.
- **The pre-check's cut, live.** The producer's own `precheck.select` on the node's own blocks: the candidate of `0x14` calls (40.1 G, verdict `cost`, 2 transactions) was cut to the first transaction (22.8 G,
  98.0 s predicted, 2 emulator runs) and the next block was built on it and agreed in both engines. The ML-DSA candidates were within the budget, so each was cut under a lowered one (the control, marked in the
  record): the ML-DSA-65 candidate (132 sends, 74.2 s predicted) to 77 under 50.5 s (9 runs), the ML-DSA-87 candidate (98 sends, 79.3 s) to 57 under 53.6 s (9 runs), the mixed candidate (102, 76.9 s) to 60 under
  52.2 s (8 runs); each kept block was predicted within its lowered budget (50.4, 53.3, 51.9 s) and the chain went on from it.
- **Emulator time** on the build machine, which was shared during the run, is up to 24 s for a block of ML-DSA sends and 30 s for the `0x14` blocks; the largest step count is 257 M, a quarter of the pre-check's
  ceiling of 1,000 M.
- **Another price file, end to end.** A smoke run (27 blocks, one block of each load class) with other prices (`base65` 70,000, `mldsa65Gas` 70,500, `base87` 120,000, `mldsa87Gas` 120,700, `base44` 45,000,
  `perWord` 10) built its own guest, and the engines agreed on all 27 blocks; the sends are still bound by the calldata floor (the same 132, 98 and 102 per block), and a full block of `0x14` calls cost
  37.4 G (fewer calls at the higher gas).
- **The real-block path, rehearsed:** `run.sh real` started a scratch node on a copy of that smoke run's state folder through `launch.sh` (`check.sh` passed), read two blocks with read-only calls, and checked them
  under the two chain configs (before the rule set, and with it started); the engines agreed under both. No block of a live chain was run: there is no copy of one on the build machine.
- **Not measured here:** real blocks of the TestNet (the scratch node on a copy of its state folder; `run.sh real`), the proof time of any block (the GPU run), so the prediction of the model is not compared with a proof; direct calls to `0x12` and `0x13` in full blocks.
