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
as before (four from one sender: three at the per-transaction cap of 16,777,216 gas and a fourth of 9,711,178 gas that takes what is left of the block), and costs 155.66 G.

The `call14` figure of 2,634.6 units for each gas is 1.3 per cent under 2,669.6 units for each gas, the ceiling the prices of the ML-DSA precompiles are set from (the highest cost for each gas among the precompiles the design names): it is close to
the ceiling and under it.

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
- The four `0x14` candidates are four calls from one sender with consecutive nonces 160 to 163. Their gas limits are 16,777,216 three times and 9,711,178 for the last (the plan gives the last call what is left of the block).
  The first call alone costs about 44 G (44.19 G, 284.9 M steps, a predicted 175.8 s) at about 16.5 M gas, which is over the budget by itself (28.85 G), so the pre-check convicts it on cost; the other three are held back as that sender's
  later transactions (kept 0, convicted 1, waiting 3), and the cut block is empty: 0 gas, under the target, the base fee falls by 12.5 per cent. The fourth call (about 9.5 M gas) would fit the budget by itself. A call to `0x14` is only
  within the budget when it holds at most about 10.9 M of gas (28.85 G / 2,634.6 units for each gas).
- The chain goes on after every cut: the block after each cut is built by the node and agrees in both engines.

## The proof run

The inputs of the 100 load blocks are packed in a folder `prove.sh` takes as it is (`pack-prove.sh OUT DEST`):

- `RESULTS-final-load-index.tsv`: the 100 blocks in the run's order (the input file, the block number, the block hash, the class); `RESULTS-final-load-inputs.sha256`: one SHA-256 for each of the 100 inputs and one for
  the ELF, in `sha256sum -c` form. The SHA-256 of that file is `fb0cdd5b47fac2a10426fa09019c10e5ae5aa655fc06ab77f3b79db8dd92022e`. The input of an ML-DSA block is about 1.5 MB, the package 115 MB.
- The blocks the producer would have made after the cut (the four cut blocks and the four after them: `RESULTS-final-producer-shape-inputs.sha256`) are packed apart (SHA-256 of the index
  `12630a98c9975f2d058d872e7a1a6cc27c4d355190a0d14f9d68f13deadf9869`).

The one command. It runs **on the machine where the builder runs** (on TestNet, the chain host), not on the prover's GPU host: a `flock` excludes only the processes of one machine, and the builder's `--prover-lock` file is on the
builder's machine (the leaf jobs and the checkpointer's folds take it there), so a lock file on the prover's host would be taken by nothing else and the run would meet the live leaves on the GPU. From a checkout of the repository
there, with the packed folder copied to it:

    OSTIA_PROVER_LOCK=<the builder's --prover-lock file> ZISK_COORDINATOR_URL=<the prover's coordinator> CZE_PROOF_KIND=stark tests/frames/differential/prove.sh <the packed folder>

- `CZE_PROOF_KIND=stark` is the kind TestNet proves (Blake3 STARK, no wrap): the default of `prove-one.sh` is `plonk`, which asks for a PLONK wrap that a prover with no PLONK key cannot give.
- `prove-one.sh` on that machine needs this checkout (`PINS`), ZisK's client `cargo-zisk` for the prover's key family (`prover/install.sh`; a STARK run needs no PLONK key, Node or snarkjs: `cargo-zisk verify` reads the key family's key) and a route to
  the coordinator. The builder's prove command (`CZE_PROVE_CMD`) is `prove-one.sh` with the same coordinator setting by default, so a machine that runs the builder's leaf jobs has most of it already; the key family for `cargo-zisk verify` is the part to check.
- `prove.sh` refuses a lock file that does not exist on the machine it runs on, checks every input and the ELF against the hashes before the first proof, waits before each block until `<lock>.want` is free (a live leaf that waits for the
  lock holds it, and the checkpointer starts no fold while it is held, so a waiting leaf is next and does not lose the race to the next block), takes the lock for the block's proof (`flock`, up to `OSTIA_PROVER_LOCK_WAIT` seconds for each of the two,
  default 3,600, and exit 75 if it cannot), refuses to start with no lock named (`OSTIA_PROVER_LOCK_NONE=1` for a prover that serves nothing else), writes each block's proof time to `prove/results.tsv`, and stops at a block whose proof fails,
  naming it (`prove.sh <folder> <line>` goes on from that line). `static.sh` runs it against a fake prover: the lock is held while each block is proved and free between blocks, a lock file that does not exist is refused, a held lock or a
  held `.want` makes it give up with 75 and prove nothing, a live leaf's `.want` taken between two blocks holds the next block back, and an input that differs from its hash stops it before the first proof.

The order is `load65`, `load87`, `mixed`, `call14`. The pre-check's model predicts about 132 s for a `load65` block, 142 s for `load87`, 138 s for `mixed` and **582 s for a `call14` block**, which is over the
coordinator's own phase limit of 300 s that stopped the 75,000-transfer block of `docs/METRICS.md` (the largest block proven there took 283.8 s); the 25 `call14` blocks, at the end, may fail for that reason, and the run stops at the
first one. Proving them one by one again on a prover that serves a chain would repeat the failing jobs, which a prover's own supervision may count and answer with a restart of its worker: the `call14` blocks are a decision for whoever runs it,
taken before the run reaches them. The cut blocks are within the budget.

**How long it takes, and what it does to the chain.** The 100 blocks take 25 x (132 + 142 + 138 + 582) s = 24,850 s, about 6.9 hours, by those predictions, plus the program's registration with the prover (`cargo-zisk remote setup`, one time,
about 79 s in the measurement of `docs/METRICS.md`; it is not measured on a prover that serves a chain), and the proof checks. The run holds the lock for each block's whole proof, so every live leaf that falls due during a block waits for that block: about
130 to 140 s during an ML-DSA block and about 580 s during a `call14` block. The builder's leaf job gives up waiting for the lock after 300 s and asks again, so a `call14` block is a wait of more than one try; the checkpointer's folds wait the same
way. A waiting leaf is served first, so the chain moves about one leaf for each block of this run while it goes, not at its own pace. The time of the run is chosen with that: the run and the chain's live proving share the one GPU, one at a time, for those 6.9 hours. The 75 ML-DSA blocks come first and take
25 x (132 + 142 + 138) s = 10,300 s, about 2.9 hours; the 25 `call14` blocks are the other 4.0 hours.

**GPU memory.** Not measured for this guest, and not measured for a prover with no wrap (no GPU was used for this record). The run makes no second GPU process: `prove-one.sh` is a client of the coordinator, and the jobs go to the worker that is
already running, whose GPU buffer was reserved when it started. So the run needs no GPU memory of its own, and the figure that counts is the running worker's. For ZisK 1.4.0 with no wrap, the figure is derived, from two things: an earlier measurement of the leaf worker of the TestNet prover's shape
(ZisK 1.4.0, a 97,887 MiB card; not recorded in this repository, and whether it had the wrap loaded is not recorded here) found it reserving 94,963 to 95,019 MiB (about 92.7 GiB) in every run, and `docs/METRICS.md` (ZisK 1.3.1-alpha) shows the same for every block size, 93.2 GiB in use by `nvidia-smi` on a 96 GB card from 1 transfer to 62,500, because the
prover takes one large buffer sized to the card and not to the block. That 93.2 GiB was measured with the wrap loaded; the 28.0 GiB (30,054,767,337 bytes, the prover's log line `Final snark prover GPU requirement`) is what the PLONK wrap needs on its
own, and does not apply to a STARK job on a worker started with no wrap (`CZE_PROVER_SNARK=0`), which loads no SNARK key. Whether the buffer of a worker with no wrap is smaller than those 94,963 to 95,019 MiB, which were reserved at the card's size, is not known here; a bigger block
(more steps, a `call14` block of 1,002 M steps) changes the host's memory, not the GPU's (49 GB at 1,000 transfers to 122 GB at 62,500 in `docs/METRICS.md`).
