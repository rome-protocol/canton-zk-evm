# The ML-DSA prices measured in real blocks, 2026-12-11

Measured at commit `24c08685f26f0106a3771c7ce4388dd0257388ac` (`main` at `9f9a2e66` plus this folder's measurement blocks; `git rev-parse HEAD:guest HEAD:prover HEAD:PINS` = `7a0aaaf41bb329da0a4b99deef0c41f4271b9e68`
`50e6350bd0c06331b7a55fed8c524e48386a02d9` `d1bb8e46770e41074258044b40ffee5ce6f9ba50`, the trees of `main`). Guest ELF built by `run.sh synthetic` for this run's chain config (the release's prices and times,
`prices-release.json`): SHA-256 `0a29c8b8a360f0f7452925ce6d6c2104526a2a047ba6ec762b8b1644bd60869e`. A per-call figure is the difference of two blocks of one ELF, so the chain config cancels. Emulator: ZisK 1.4.0-alpha
(`64a1f16`), `ziskemu` SHA-256 `ca25ca0c1cc835793e5d70a9cf4a4cf4d6052dd9444c3815711ad263fde68b08`, run with `-X`; cost = the `TOTAL` of its report (`results.jsonl`). Node image built from the same commit. Command:

    FRAMES_PRICES=tests/frames/differential/prices-release.json FRAMES_LOAD_BLOCKS=0 FRAMES_GEN_BLOCKS=0 FRAMES_CALL14_BLOCKS=0 FRAMES_CUT=0 OSTIA_NODE_IMAGE=<image> tests/frames/differential/run.sh synthetic OUT

23 blocks, the node and the guest agree on all 23. The price rule: 1 gas = 2,669.6 units of cost.

**Precompiles** (the valid vector at a message of 0 bytes, 3,732 / 5,261 / 7,219 bytes; one transaction calling a loop that copies the input and calls the address, n = 0 and 10). U = (cost at 10 - cost at 0) / 10.

| address | cost n = 0 | cost n = 10 | U (units) | price x 2,669.6 | margin units | margin gas | verdict | base that clears it, + margin |
|---|---|---|---|---|---|---|---|---|
| `0x12` (23,906) | 565,745,690 | 1,206,060,123 | 64,031,443 | 63,819,458 | -211,986 | -79.4 | above the price | 23,986 + 71 = **24,057** |
| `0x13` (37,287) | 567,607,761 | 1,563,065,550 | 99,545,779 | 99,541,375 | -4,404 | -1.65 | above the price | 37,289 + 91 = **37,380** |
| `0x14` (56,743) | 568,379,808 | 2,081,908,460 | 151,352,865 | 151,481,113 | +128,248 | +48.0 | within the price | none needed |

**Verifiers** (the corpus's send with its proof frame there 1 + N times, N = 0 and 10; the builder's list call took N = 10). F = (cost at 10 - cost at 0) / 10, against the frame's whole gas
(verifier gas + 100 + 475 + 16 x proof length, which its data gas pays): 122,451 gas = 326,895,190 units (`0x7713`), 173,379 gas = 462,852,578 units (`0x7714`).

| address | cost N = 0 | cost N = 10 | F (units) | whole gas x 2,669.6 | margin units | margin gas | verdict | F against verifier gas x 2,669.6 (information) |
|---|---|---|---|---|---|---|---|---|
| `0x7713` (37,700) | 678,492,845 | 1,784,187,207 | 110,569,436 | 326,895,190 | +216,325,753 | +81,033 | within | 100,643,920 (note's path 100,000,548) |
| `0x7714` (57,300) | 733,493,412 | 2,396,013,323 | 166,251,991 | 462,852,578 | +296,600,587 | +111,103 | within | 152,968,080 (note's path 152,059,886) |

**Result.** `0x12` and `0x13` cost more than their price in a real block; `0x14` and both verifiers do not. No price is changed here: the raise is a change of its own (the release values are in the node, both
engines' fixtures and the EELS fork). Values it needs: `0x12` base 24,057 and `0x13` base 37,380, and with it the `0x7713` verifier's gas at the next hundred from 37,380 + 6 + 396 = 37,782, which is 37,800
(`0x7714` stays 57,300, as `0x14` stays 56,743). The figures include the caller's own copy of the input and the call's dispatch, which the price does not credit; one input per level was measured, not the worst one.
