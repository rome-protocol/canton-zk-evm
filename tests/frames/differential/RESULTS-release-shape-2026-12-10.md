# A short run on the release's shape, 2026-12-10

`run.sh synthetic` at commit `06bfe5eaa417e37289a1fadd48fc50c7ce28b9fc` of this branch (the head with the ML-DSA price schedule merged in, and the prices file's release shape), on a node image built from that tree
(the node's own code and the guest both changed with the price schedule, so the earlier records, made at `d94e4402` and before, do not cover them), with
`FRAMES_PRICES` the absolute path of `tests/frames/differential/prices-release.json` in the checkout (the run was started from the checkout's root; `run.sh` now also takes the relative path, from the root, and turns it into that path), `FRAMES_GAS_LIMIT=60000000`, 3 blocks of each load class (`FRAMES_LOAD_BLOCKS=3`), 3 generated blocks, 2 blocks of direct calls to `0x14`, and
no cut (`FRAMES_CUT=0`): the run shows that the engines agree on the release's chain config, it is not the final load run.

The chain config of the run (`chain/config.json`):

    "ostiaMlDsa": { "time": 1000, "base44": 39168, "base65": 65720, "perWord": 42, "time87": 3000, "base87": 112000,
                    "prices": [ { "time": 3000, "base44": 23906, "base65": 37287, "perWord": 6, "base87": 56743 } ] },
    "ostiaFrames": [ { "rev": 1, "time": 3000, "mldsa65Gas": 37700, "mldsa87Gas": 57300 } ]

The list's time, `time87` and rule set 1's time are one number, 3,000. The guest ELF for this config has SHA-256 `a2aa64ca9043ce70a7f403a0971a4968ba431e3da7ad7652e1a7784f658dd0ac`.

**Result: 27 blocks, the engines agree with the node on all 27** (block hash, state root, receipts root and gas used, natively and in the emulator; no block stopped the check).

The blocks around the price change:

| block | what | time | gas used | agree |
|---|---|---|---|---|
| 3 `mldsa-12-13` | `0x12` and `0x13` called (known answers), `0x14` a plain account | before T, today's prices | 470,170 | yes |
| 4 `mldsa-before-t` | `0x12`, `0x13` and `0x14` called | T - 4, today's prices | 714,450 | yes |
| 5 `frames-before-t` | a frame transaction offered before T: the node leaves it out | T - 2 | 0 | yes |
| 6 `ci-01-first-send` | the first frame transaction, and the known answers of `0x12`, `0x13` and `0x14` (valid and invalid) | **T = 3,000, the release's prices** | 1,566,920 | yes |
| 13 `ci-08-direct-0x14` | direct calls to `0x14` from a contract, valid and invalid | after T | 814,823 | yes |

The load classes at the release's prices, at a gas limit of 60 M (the allowance is 481 units for each gas; `REPORT.md` of the run has the rest):

| class | blocks | agree | txs/block | cost per block, G | units per gas | emulator s (max) | pre-check verdicts |
|---|---|---|---|---|---|---|---|
| load65 | 3 | 3 | 264 | 32.10 | 537.1 | 25.3 | cost 3 |
| load87 | 3 | 3 | 196 | 34.91 | 584.4 | 27.5 | cost 3 |
| mixed | 3 | 3 | 206 | 33.67 | 562.4 | 26.4 | cost 3 |
| call14 | 2 | 2 | 4 | 155.59 | 2,633.4 | 199.2 | time 2 |

The ML-DSA sends fill the same number of sends as at today's prices (the calldata floor binds a send's gas, not the verifier), so a full block costs what it did and stays over the allowance. A direct call to `0x14` is
priced at about half of today's gas, so a block of them holds twice the calls and costs 155.6 G (1,001 M emulator steps, over the pre-check's 1,000 M and its 40 s): the pre-check cuts it. The full run (100 load blocks,
the cut) at this shape is the final load run, after the release's values are final.
