# The differential run on real TestNet blocks, 2026-12-10

`run.sh real` at the head of this branch (`b808b8a1`; its node and guest code are those of `main` at `8a659c24`, and the node image under test is built from that tree), on a copy of TestNet's state folder taken at
2026-12-10 08:40 UTC (a crash-consistent copy; the head of the chain in it is block 172,849 at time 1796892032; `genesis.json` SHA-256
`d85a9de35894d666e0dd097ef8618179e5fa76205b5cb355f97c6edb53d9d6bd`). Only the copy's `genesis.json` and `reth-data` were used, in a scratch folder of the run's own, with a `jwt.hex` generated for the run; the scratch node was started only
through `network/reth/launch.sh` (peer discovery off, no peers, `check.sh` after each start), and read with read-only calls over the loopback. The node image gave the execution witness of each block, which
re-runs the block on the new node code from the parent state.

**Result: 536 real blocks, 22,978 transactions (22,531 of type 2, 425 legacy, 22 of type 1), 742,549,071 gas; the guest agrees with the committed chain on every block, in both configs, natively and in the emulator.**
Block hash, state root, receipts root and gas used are the committed header's, block by block: the native run accepts a block only on those and the emulator commits the block hash only on the same condition. The
per-block record is `real-final-blocks.tsv` (SHA-256 `f06c04d018d01330a4ec560739fdcbda887019c8ec84651744b6d3e52e7c0c1a`): the block, its transactions, gas, the types, the hash, the state root and the receipts root of the
chain, and whether each config agreed.

Each block is checked under two chain configs:

- `real-before-t`: the chain's own config. Rule set 1 is not active: the new code has to give the committed chain's results byte for byte. `ostiaMlDsa` is the chain's (`time` 1796650920, `base44` 39,168, `base65` 65,720,
  `perWord` 42; no `time87`, so `0x14` is a plain account on this chain, and no `ostiaFrames`).
- `real-from-t`: the same with a rule set that starts at a test time T, so that the blocks of types 0, 1 and 2 are shown to run the same in the guest that has frame transactions. T is 1,796,650,920, the time of the
  first block from `ostiaMlDsa`, with `prices.json`'s values (today's), so that `0x14` is also a precompile from T. TestNet's blocks hold no frame transaction (type 6); the frame transactions are in the synthetic run
  (`RESULTS-final-load-2026-12-10.md`).

## The blocks

| set | blocks | count | transactions | gas | types | what it holds |
|---|---|---|---|---|---|---|
| `pre-heavy-a` | 14,588 to 14,590 | 3 | 8,571 | 179,991,000 | 2 | three more blocks of 2,857 transactions each, 59,997,000 gas each |
| `pre-heavy-b` to `-e` | 15,263; 15,435; 23,445; 23,532 | 4 | 11,416 | 239,990,332 | 2 | the four blocks of the chain with the most gas (2,854 transactions, 59,997,565 to 59,997,589 gas) |
| `pre-type1` | 103,628 to 103,629 | 2 | 5 | 279,573 | 1, 2 | the first blocks with type 1 |
| `post-first` | 149,631 to 149,650 | 20 | 151 | 14,894,746 | 0, 2 | the first blocks from `ostiaMlDsa` (149,631 is the first) |
| `post-act-a` / `-b` / `-c` | 149,651 to 149,682; 149,684 to 149,864; 149,866 to 149,900 | 248 | 1,824 | 205,342,273 | 0, 2 | consecutive blocks; 23 of them call `0x12` or `0x13` (answered by the precompiles from block 149,631) |
| `post-act-14a`, `-14b` | 149,683; 149,865 | 2 | 15 | 1,094,194 | 2 | the two blocks of the range that call `0x14` (see below) |
| `post-gas` | 152,780 to 152,830 | 51 | 446 | 41,434,861 | 0, 2 | the blocks of the largest gas after the activation (up to 6.9 M) |
| `post-mix` | 156,150 to 156,200 | 51 | 373 | 40,668,330 | 0, 2 | a stretch of ordinary traffic |
| `post-bigtx` | 168,640 to 168,650 | 11 | 11 | 7,706,609 | 0, 2 | the largest single transactions (5.2 M gas) |
| `post-type1` | 172,497 to 172,540 | 44 | 50 | 2,307,501 | 0, 1, 2 | blocks with type 1 |
| `post-tail` | 172,750 to 172,849 | 100 | 116 | 8,839,652 | 0, 2 | the last 100 blocks of the copy; 9 of them call `0x13` |

The copy holds 164,071 blocks with transactions and 13,508,854 transactions (13,396,320 of type 2, 112,387 legacy, 147 of type 1; none of type 3, 4 or 6), and 23,219 blocks from `ostiaMlDsa`; the sets are the chain's
different kinds of block, not a sample drawn at random. The emulator's cost of a block here is at most 12.8 G (the 2,857-transaction blocks, 213 units for each gas against the allowance of 481), and every block is
within the pre-check's budget.

## What the two configs do and do not show

- **Before T under `real-from-t`.** The 9 blocks before block 149,631 (`pre-heavy-a` to `-e`, the seven 60 M blocks among them, and `pre-type1`) are before the time T of `real-from-t`, so the rule set is not active for them: under that config
  they run as under `real-before-t`, and they show the new code on 60 M blocks with rule set 1 off. They do not show it with the rule set on; the blocks from 149,631 on (the other 527) do, at the gas of today's chain (up to 6.9 M a block), and the 60 M blocks with the rule set on are
  the synthetic run's (`RESULTS-final-load-2026-12-10.md`).
  The two blocks that call `0x14` were checked with T after them, so they too ran with the rule set not live (next section).
- **Who compares.** The comparison with the committed headers is the guest's (block hash, state root, receipts root and gas used, as above). The node's re-run of a block only produces the execution witness the guest is given; the node does not
  compare, and a block's agreement is the guest's.

## The two blocks that call `0x14`

On the committed chain `0x14` is a plain account (the chain's config has no `time87`), and two blocks of the range, 149,683 and 149,865, call it from a contract. Under `real-before-t` they agree, as does the rest of the
range (all 250 blocks of 149,651 to 149,900 were first run in one range under both configs). Under `real-from-t` with T at 1,796,650,920, `0x14` is the ML-DSA-87 precompile from T, and the guest's
state root for block 149,683 is not the chain's (the first run of the range stopped there, on this block, in `real-from-t` only). This follows from the config of that run and is not a difference between the engines: a call to a
precompile, not a plain account, is a different block. The README names it (a copied block that calls `0x14` after the time `0x14` is live in the config does not match the chain's header). The two blocks were
therefore checked with T after them (1,796,900,000, so the rule set and `0x14` are in the config but not live), where they agree under both configs, and the ranges around them (149,651 to 149,682, 149,684 to 149,864 and
149,866 to 149,900) under T at 1,796,650,920, where they agree. No other block of the sets calls `0x14` (a scan of the calls to `0x01` to `0xff` of each set's blocks found `0x12` and `0x13` only, besides these two).

## How it was run

Each set is one `FRAMES_REAL_FROM`, `FRAMES_REAL_TO` and `FRAMES_REAL_FRAMES_TIME`, with `FRAMES_GAS_LIMIT=60000000` and `FRAMES_PRICES` unset (today's prices), `FRAMES_REAL_STATE` the copy:

    tests/frames/differential/run.sh real OUT

Each set's two configs were checked with one guest ELF each (the program refuses any other chain config), built for that config. Every set's output was kept on the build machine; the scratch folders, which hold a copy of the
state, were removed after each set.
