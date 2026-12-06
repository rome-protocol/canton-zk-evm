# Fold measurements (M2b)

The fold circuit measured on real leaves of the live chain (blocks 138534 to 140933, 2,400 leaves, each fetched by its SHA-256 and checked), with the live program key and the fold root of `fold/keys/3e036233.PINS`. Driver: `fold/tests/m2b/run.sh`. One run, on a temporary GPU machine (RTX PRO 6000 Blackwell Server Edition, 97,887 MiB, 48 CPUs, 176 GiB), created 18:33:12Z on 2026-12-06 and deleted after the results were back (19:37:05Z).

## What the run did not settle

These come first because they are the open points.

- **Rule 4 (a fold proof of at most 405,000 bytes) is NOT met.** A fold is 412,760 bytes: 7,760 bytes (1.9 %) over the bound, and 39 % of the 1 MiB (1,048,576 bytes) wire cap, which it is within. Every fold has this size, whatever the window or the shape. The size is set by the proving key of the recurser, not by the fold circuit. This goes to the operator with the numbers; no pass is recorded.
- **A heavy leaf right after a fold was NOT measured.** The `heavy-k1` phase proved the 19,520-byte probe (`input_is_probe` is true), a light block, not the heaviest real input. Its GPU memory is therefore the light leaf's.
- **`AggregateDomainMismatch` (a proof of another domain's recurser) is not covered.** The swap cases below cover kinds and a program, not a domain.
- **The WebAssembly verify did not run on the GPU machine.** Both verify stages stopped at `explorer/public/verify/zk_explorer_verify_stark.wasm`, which was not built at that path in the run's checkout: a harness gap, not a fold defect (the native verify and the export test passed in the same stages). It is covered by CI: the `verify-wasm` job of `explorer.yml` builds the module and, in a step of its own, runs `fold/tests/m2b/wasm_verify.mjs` on the committed `fold/tests/fixtures/real/fold-8.proof` through it in Node (V8): `ok` for the window, `no` for the window with one hash changed. "Browser" verify in this document means that module run in Node, not a browser. `run.sh` now has a `wasm` stage that builds the module before the verify stages and shows the end of the build log if it fails.
- Only the window of 8 is committed as a fixture (`fold-8.proof`, the chain's fold of the first 8 leaves). The larger windows were checked in the run and are not kept.

## Setup

| Step | Result |
|---|---|
| Fold setup, run twice | the two runs gave byte-identical key files: the same recurser (`91cce8ca64c776d1a353766e056ac1b327b63b7c24d96137c6e0f1d0848a850b`) and the same fold root (`0x6b73ba5b737df84a60c9bb6b289c4a510f9195322db4fabc47011725f8cb941d`), the ones the pins pin |
| Setup time (both runs) | 376.67 s |
| Guest ELF build | 192.23 s (SHA-256 `79239ad0cda15bbc31284b68d1a864eb70a3ff199bca4e7eb0f09f5ce1c0cdf4`) |
| Install | 295.21 s |
| Worker ready | 22 s; the aggregation setup on the worker 0.19 s, the guest's 48.97 s |

## Windows reached

Every window of the plan was reached, in both shapes. A fold is one proof of two operands; a window of n leaves takes n - 1 folds.

| Shape | Window | Folds | Total | Median | p99 | Max | Proof | `cargo-zisk verify` |
|---|---|---|---|---|---|---|---|---|
| chain | 2 | 1 | 0.17 s | 0.171 s | 0.171 s | 0.171 s | 412,760 B | 8 ms |
| chain | 3 | 2 | 0.34 s | 0.168 s | 0.171 s | 0.171 s | 412,760 B | 6 ms |
| chain | 8 | 7 | 1.18 s | 0.168 s | 0.172 s | 0.172 s | 412,760 B | 8 ms |
| chain | 260 | 259 | 43.74 s | 0.167 s | 0.207 s | 0.216 s | 412,760 B | 6 ms |
| chain | 2,400 | 2,399 | 405.98 s | 0.167 s | 0.210 s | 0.216 s | 412,760 B | 8 ms |
| balanced | 8 | 7 | 1.20 s | 0.171 s | 0.177 s | 0.177 s | 412,760 B | 8 ms |
| balanced | 260 | 259 | 43.86 s | 0.168 s | 0.209 s | 0.212 s | 412,760 B | 7 ms |
| balanced | 2,400 | 2,399 | 406.16 s | 0.168 s | 0.209 s | 0.226 s | 412,760 B | 8 ms |

Native checks on the folds of each shape (all passed): the fold crate's `real_fold` suite (4 tests), the sidecar's `fold_real` suite (5 tests), the explorer module's export test (1 test). The sidecar's `verifyFold` took 15.5 to 20.5 ms a window (chain 2, 3, 8, 260, 2,400: 16.8, 15.6, 15.5, 16.1, 20.5 ms; balanced 8, 260, 2,400: 16.5, 16.1, 20.2 ms). The suites also check that a fold is refused for another program key or fold root, for a window with one hash changed or another count, and that a leaf and a fold are not taken for each other.

## Kinds swapped

Each case is a recurser job; the circuit refuses a wrong operand kind while building its witness.

| Case | Result |
|---|---|
| a leaf where the accumulator (a fold) belongs | refused |
| a fold where a leaf belongs | refused |
| the operands the wrong way round (leaf, fold) | refused |
| a leaf of another program | refused |
| control: the fold in the right order | accepted |

## Leaves beside folds

A leaf proof is a plain `remote prove` of the probe block (19,520 bytes) on the same worker that folds. "Alone" has no folds. "Serial k" runs k folds after each leaf; "race k1" runs the folds and the next leaf at once. GPU memory is the peak sampled in the phase; the card holds 97,887 MiB, and 92,961 MiB were loaded idle after the setup.

| Phase | Leaves | Folds | Leaf p50 | Leaf p99 | Leaf wait max | Fold median | Fold max | GPU peak |
|---|---|---|---|---|---|---|---|---|
| alone | 100 | 0 | 4.153 s | 4.188 s | 0 | - | - | 93,043 MiB |
| serial k = 1 | 100 | 200 | 4.247 s | 4.282 s | 0 | 0.169 s | 0.217 s | 93,081 MiB |
| serial k = 2 | 100 | 300 | 4.239 s | 4.285 s | 0 | 0.168 s | 0.214 s | 93,115 MiB |
| heavy k = 1 (the probe, not a heavy input) | 5 | 10 | 4.241 s | 4.263 s | 0 | 0.169 s | 0.209 s | 93,115 MiB |
| race k = 1 | 60 | 982 | 4.239 s | 4.277 s | 0.136 s | 0.168 s | 4.459 s | 93,151 MiB |

No leaf and no fold failed in any phase. In the race a leaf waited at most 0.136 s while a fold took up to 4.459 s: a leaf waits for at most one fold. The folds cost a leaf about 0.09 s (4.153 s alone, 4.247 s with one fold after it) and at most 108 MiB of GPU memory (93,151 against 93,043 MiB), with the light input.

## Soundness level (rule 5)

The soundness terms of 59 starkinfo files were computed (`vadcop_final_compressed` skipped) with the batched-FRI factor l = len(evMap) (BCIKS20 theorem 1.2 proximity gap): the leaves' levels run from 91.9 to 99.8 bits, the query term is at least 128.0 and the commit term at least 91.9. The fold's level is vadcop_final's, 96.6 bits, which is not below the leaves' minimum of 91.9. That holds by construction, and the setup left no starkinfo of its own in the recurser's folder (`recurser_starkinfo_files` is empty). The evidence, as the run recorded it (`FOLD_EVIDENCE`):

> a fold is accepted through zisk_verifier::verify (sidecar/src/fold.rs:55; fold_outputs in fold/tests/real_fold.rs), which picks the verifier by the proof's family and compressed flag (verifier/src/verifier.rs:291-306 at ZisK 64a1f16): a BLAKE3 fold goes to blake3/vadcop_final.rs, with only the root changed, so the soundness level verifyFold gets for a fold is vadcop_final's; the setup writes no starkinfo into the recurser's folder (recurser/src/setup/proving_key.rs:235-236)
