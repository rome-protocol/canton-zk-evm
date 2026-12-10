# The final load run at the release prices, 2026-12-10

`run.sh synthetic` at the head of this branch (`b808b8a1`; the node's and the guest's code are those of `main` at `8a659c24`: the node image under test is built from that tree), with
`FRAMES_PRICES=tests/frames/differential/prices-release.json`, `FRAMES_GAS_LIMIT=60000000` (TestNet's), and the run's other settings at their defaults (25 blocks of each load class, 20 generated blocks, 25 blocks of
direct calls to `0x14`, the pre-check's cut with its control). The cut ran with the producer's own limits: its emulator timeout of 40 s, 64 tries and 300 s of search.

The chain config of the run (`chain/config.json`): the first entry is today's prices; the list holds the release's, from the time T, which is also the time of rule set 1 and of `0x14`.

    "ostiaMlDsa": { "time": 1000, "base44": 39168, "base65": 65720, "perWord": 42, "time87": 3000, "base87": 112000,
                    "prices": [ { "time": 3000, "base44": 23906, "base65": 37287, "perWord": 6, "base87": 56743 } ] },
    "ostiaFrames": [ { "rev": 1, "time": 3000, "mldsa65Gas": 37700, "mldsa87Gas": 57300 } ]

The guest ELF for this config has SHA-256 `83ba1c150cd55b67452e3b446120f859382b487f9c305a83cebe99dc32d7a4aa`. The earlier record at this shape (`RESULTS-release-shape-2026-12-10.md`) was a short run at an earlier head;
the guest and node code changed with the follow-ups (`#399`), so this run replaces it.

**Result: 141 blocks, the node and the guest agree on all 141** (block hash, state root, receipts root and gas used, natively and in the emulator; no block stopped the check). The 100 load blocks are blocks 34 to 133,
consecutive, and agree; the block at the price change (`ci-01-first-send`, with the first frame transaction and the known answers of `0x12`, `0x13` and `0x14` at the release's prices) agrees.

## The four groups of 25 blocks, at a gas limit of 60 M

The allowance of the pre-check's budget is 28.85 G of cost for a block (a predicted proof time of 120 s, at cost / 274,725,275 + 15 s, and at most 1,000 M emulator steps), which is **481 units of cost for each gas** at 60 M
(28.85 G / 60 M).

| group | blocks | agree | transactions | gas used | cost per block | units per gas (max) | the allowance | emulator s (max) | pre-check verdict |
|---|---|---|---|---|---|---|---|---|---|
| ML-DSA-65 sends (`load65`) | 25 | 25 | 264 | 59,776,200 (99.6%) | 32.19 G | 538.6 | 481 | 25.7 | over the budget on cost, 25 of 25 |
| ML-DSA-87 sends (`load87`) | 25 | 25 | 196 | 99.6% | 35.00 G | 586.0 | 481 | 28.9 | over the budget on cost, 25 of 25 |
| mixed sends (`mixed`) | 25 | 25 | 206 | 99.8% | 33.76 G | 563.9 | 481 | 27.1 | over the budget on cost, 25 of 25 |
| direct calls to `0x14` (`call14`) | 25 | 25 | 4 | 98.5% | 155.66 G (1,002 M steps) | 2,634.6 | 481 | 119.7 | over the budget on time and steps, 25 of 25 |

Every full block of the four groups is over the allowance, so the pre-check cuts every one of them. The ML-DSA sends cost what they did at today's prices: a send's gas is bound by the calldata floor, not by the verifier, so the
release's lower prices do not put more sends in a block, and a full block of them is 12 to 22 per cent over the allowance. A direct call to `0x14` is priced at about half of today's gas, so a block holds twice the calls
as before (four, at the per-transaction cap of 16,777,216 gas), and costs 155.66 G.

## What the pre-check cuts, and what a cut block holds against the base fee's target

One candidate of each group, filled to the gas limit, goes through the producer's `precheck.evaluate` and `precheck.select` and is cut to what fits; what is kept is the block the node goes on from, and a block after it
is built and checked like any other. The target of the base fee is half the limit, 30 M: a block with more gas than that raises the next block's base fee, one with less lowers it.

| candidate | transactions offered | kept | gas of the cut block | against the 30 M target | cost | emulator s | base fee after the block | the block after it |
|---|---|---|---|---|---|---|---|---|
| `cut65` | 264 | 235 | 53,209,875 | 1.77 times | 28.76 G | 22.9 | +9.67% | 1 send, agrees |
| `cut87` | 196 | 160 | 48,759,200 | 1.63 times | 28.71 G | 21.6 | +7.82% | 1 send, agrees |
| `cutmixed` | 206 | 174 | 50,775,200 | 1.69 times | 28.76 G | 22.2 | +8.66% | 1 send, agrees |
| `cut14` | 4 | 0 | 0 | 0 | 0.77 G | 1.3 | -12.50% | 1 send, agrees |

- At 60 M a cut ML-DSA block still holds well over the target (1.63 to 1.77 times), so the base fee keeps rising after a cut, by 7.8 to 9.7 per cent a block; the cut does not give the fee a downward step.
- Each of the four `0x14` candidates is a call of 16.7 M gas that is over the budget by itself (about 39 G of cost each, against 28.85 G), so the pre-check convicts each one and the cut block is empty: 0 gas,
  under the target, the base fee falls by 12.5 per cent. A call to `0x14` is only within the budget when it holds at most about 10.9 M of gas (28.85 G / 2,634.6 units for each gas).
- The chain goes on after every cut: the block after each cut is built by the node and agrees in both engines.

## The proof run

The inputs of the 100 load blocks are packed in a folder `prove.sh` takes as it is (`pack-prove.sh OUT DEST`):

- `RESULTS-final-load-index.tsv`: the 100 blocks in the run's order (the input file, the block number, the block hash, the class); `RESULTS-final-load-inputs.sha256`: one SHA-256 for each of the 100 inputs and one for
  the ELF, in `sha256sum -c` form. The SHA-256 of that file is `fb0cdd5b47fac2a10426fa09019c10e5ae5aa655fc06ab77f3b79db8dd92022e`. The input of an ML-DSA block is about 1.5 MB, the package 115 MB.
- The blocks the producer would have made after the cut (the four cut blocks and the four after them: `RESULTS-final-producer-shape-inputs.sha256`) are packed apart (SHA-256 of the index
  `12630a98c9975f2d058d872e7a1a6cc27c4d355190a0d14f9d68f13deadf9869`).

The one command, from a checkout of the repository on the machine with the prover installed and started (`prover/install.sh`, `prover/start.sh`), with the packed folder copied to it:

    OSTIA_PROVER_LOCK=<the prover's lock file> tests/frames/differential/prove.sh <the packed folder>

`prove.sh` checks every input and the ELF against the hashes before the first proof, takes the lock file for each block's proof (`flock`, up to `OSTIA_PROVER_LOCK_WAIT` seconds, default 3,600, and exit 75 if it cannot), refuses to start
with no lock named (`OSTIA_PROVER_LOCK_NONE=1` for a prover that serves nothing else), writes each block's proof time to `prove/results.tsv`, and stops at a block whose proof fails, naming it (`prove.sh <folder> <line>` goes on from that line).
`static.sh` runs it against a fake prover: the lock is held while each block is proved and free between blocks, a held lock makes it give up with 75 and prove nothing, an input that differs from its hash stops it
before the first proof.

The order is `load65`, `load87`, `mixed`, `call14`. The pre-check's model predicts about 132 s for a `load65` block, 142 s for `load87`, 138 s for `mixed` and **582 s for a `call14` block**, which is over the
coordinator's own phase limit of 300 s that stopped the 75,000-transfer block of `docs/METRICS.md` (the largest block proven there took 283.8 s); the 25 `call14` blocks, at the end, may fail for that reason. The cut blocks are within
the budget.

**GPU memory.** Not measured for this guest (no GPU was used for this record). From `docs/METRICS.md` (ZisK 1.3.1-alpha): the GPU's memory in use peaks at 93.2 GiB by `nvidia-smi` on a 96 GB card, about the same at every block size from 1 transfer
to 62,500, because the prover takes one large buffer sized to the card, so the figure is the card's, not the block's; the least the PLONK wrap needs on its own is 30,054,767,337 bytes (about 28.0 GiB), from the prover's log line
`Final snark prover GPU requirement`. Host memory is what grows with the block (49 GB at 1,000 transfers to 122 GB at 62,500). The ELF of this run is a program of its own (another chain config than the live one's): registering it
(`cargo-zisk remote setup`, one time, about 79 s in the measurement of `docs/METRICS.md`) is the part of the run that has not been measured on a prover that serves a chain.
