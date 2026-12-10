# The dry run at today's prices, 2026-12-10

`run.sh synthetic` at commit `6f7c7c11` (the run's own scripts and driver are the ones of that commit), on the node image built from `main` at `540c01a6` (reth 2.11.0 with the frame transaction pool and
payload builder), with `prices.json` as it is (`base44` 39,168, `base65` 65,720, `perWord` 42, `base87` 112,000, `mldsa65Gas` 66,200, `mldsa87Gas` 112,600), the chain's gas limit of 30,000,000 and the guest
built for that chain config (ELF SHA-256 `0569d4eb501d98be402b67a5653657dba0fd83fa01bc9a2c22e68b8cc1e2d564`, with `libcrux-sha3`'s Keccak-f routed to the accelerator). The final load run follows the ML-DSA
price slice, with its release prices in `FRAMES_PRICES`.

Blocks checked: 140; the engines agree with the node on 140.

The pre-check's model: predicted proof time = cost / 274,725,275 + 15 s; the budget is 120 s, which is a cost of 28.85 G and at most 1000 M emulator steps. At a gas limit of 30 M that is 962 units of cost for each gas: a block that costs more per gas than that cannot be proven in the budget when it is full.

| class | blocks | agree | txs/block (min-max) | gas fill (min) | cost per block, G (min / mean / max) | units per gas (max) | predicted s (max) | pre-check verdicts | steps M (max) |
|---|---|---|---|---|---|---|---|---|---|
| stock | 2 | 2 | 1-2 | 0.1% | 0.53 / 0.53 / 0.53 | 25042.2 | 16.9 | ok 2 | 3 |
| mldsa | 3 | 3 | 1-3 | 1.0% | 0.54 / 0.74 / 0.99 | 1755.7 | 18.6 | ok 3 | 6 |
| ci | 9 | 9 | 0-4 | 0.0% | 0.52 / 0.87 / 1.33 | 2838.2 | 19.9 | ok 9 | 8 |
| gen | 20 | 20 | 11-27 | 9.0% | 2.02 / 3.29 / 4.60 | 749.2 | 31.8 | ok 20 | 30 |
| load65 | 25 | 25 | 132-132 | 99.6% | 16.22 / 16.22 / 16.22 | 542.6 | 74.0 | ok 25 | 106 |
| load87 | 25 | 25 | 98-98 | 99.6% | 17.64 / 17.64 / 17.64 | 590.6 | 79.2 | ok 25 | 114 |
| mixed | 25 | 25 | 102-102 | 99.4% | 16.96 / 16.96 / 16.96 | 568.7 | 76.7 | ok 25 | 111 |
| call14 | 25 | 25 | 2-2 | 98.4% | 40.01 / 40.01 / 40.01 | 1355.7 | 160.6 | cost 25 | 257 |
| cut65 | 1 | 1 | 77-77 | 58.1% | 9.69 / 9.69 / 9.69 | 555.7 | 50.3 | ok 1 | 63 |
| cut87 | 1 | 1 | 57-57 | 57.9% | 10.48 / 10.48 / 10.48 | 603.5 | 53.2 | ok 1 | 68 |
| cutmixed | 1 | 1 | 60-60 | 57.7% | 10.08 / 10.08 / 10.08 | 582.7 | 51.7 | ok 1 | 66 |
| after | 2 | 2 | 1-1 | 0.1% | 0.53 / 0.59 / 0.64 | 25249.1 | 17.3 | ok 2 | 3 |
| cut14 | 1 | 1 | 1-1 | 55.4% | 22.77 / 22.77 / 22.77 | 1369.8 | 97.9 | ok 1 | 146 |


## What the numbers say

- **The engines agree on every block:** 140 blocks (the load run's 100 are blocks 35 to 134, consecutive), each natively and in the emulator: the block hash, the state root, the receipts root and the gas used
  are the node's. Before the first rule set (types 0 to 4, the probe's calls to `0x12`, `0x13`, `0x14`), at its time, and after it.
- **Near-gas-limit blocks.** 132 ML-DSA-65 sends fill a block to 99.6% (16.2 G of cost, 106 M emulator steps, 0.77 MB of input); 98 ML-DSA-87 sends to 99.6% (17.6 G, 114 M steps); 102 mixed sends to 99.4%
  (17.0 G, 111 M). The empty block costs 0.53 G, so a send costs about 119 M (ML-DSA-65), 175 M (ML-DSA-87) and 161 M (mixed average) units. All three are within the pre-check's budget of 28.85 G (74 to 79 s predicted
  of 120 s) and under the 962 units of cost for each gas that a full block of 30 M gas can carry (543, 591 and 569).
- **Direct calls to `0x14` are over the budget when a block is full:** 2 transactions of the caller (147 and 114 calls) fill 98.4% of the gas (29.5 M) and cost 40.0 G (257 M steps), 1,356 units for each gas and a predicted 160.6 s.
  The pre-check's verdict for each of the 25 blocks is `cost`. A call costs about 151 M units against a gas of 112,000 (a vector's gas; the call's own cost with the copy of its input is about 112,800), so a full block of them is 1.39 times
  the budget; at the chain's gas limit a call would have to be priced at about 157,000 gas for a full block to fit.
- **The pre-check's cut, live.** The producer's own `precheck.select` on the node's own blocks: the candidate of `0x14` calls (40.0 G, verdict `cost`, 2 transactions) was cut to the first transaction (22.8 G,
  97.9 s predicted, 2 emulator runs) and the next block was built on it and agreed in both engines. The ML-DSA candidates were within the budget, so each was cut under a lowered one (the control, marked in the
  record): the ML-DSA-65 candidate (132 sends, 74.0 s predicted) to 77 under 50.4 s (9 runs), the ML-DSA-87 candidate (98 sends) to 57 under 53.5 s, the mixed candidate (102) to 60 under 52.1 s; each kept block
  was predicted within its lowered budget (50.3, 53.2, 51.7 s) and the chain went on from it.
- **Emulator time** is 13.5 s for a block of 132 ML-DSA-65 sends and 29.6 s for the `0x14` blocks on the build machine; the largest step count is 257 M, a quarter of the pre-check's ceiling of 1,000 M.
- **Another price file, end to end.** A smoke run (27 blocks, one block of each load class) with other prices (`base65` 70,000, `mldsa65Gas` 70,500, `base87` 120,000, `mldsa87Gas` 120,700, `base44` 45,000,
  `perWord` 10) built its own guest, and the engines agreed on all 27 blocks; the sends are still bound by the calldata floor (the same 132, 98 and 102 per block), and a full block of `0x14` calls cost
  37.4 G (fewer calls at the higher gas).
- **The real-block path, rehearsed:** `run.sh real` started a scratch node on a copy of that smoke run's state folder through `launch.sh` (`check.sh` passed), read two blocks with read-only calls, and checked them
  under the two chain configs (before the rule set, and with it started); the engines agreed under both. No block of a live chain was run: there is no copy of one on the build machine.
- **Not measured here:** real blocks of the TestNet (the scratch node on a copy of its state folder, which is the lead's to make; `run.sh real`), the proof time of any block (the GPU run), so the prediction of the model is not compared with a proof; direct calls to `0x12` and `0x13` in full blocks.
