# The fold of a window: accumulator and public values, layout `acc-v1`

A checkpoint proves that every block of a window was proven, in order, by folding the window's block proofs (the leaves) into one STARK with ZisK's recurser. This file fixes what that folded proof states and how a verifier reads it. The crate in this folder, `zk-fold`, is the reference: the fold circuit, the sidecar's `verifyFold`, the explorer and an outside audit compute the same values, and `vectors/acc-v1.json` ties them together.

Each claim is marked **Verified** (with its source: a file and line at the pinned ZisK commit, `64a1f1664184e76053686745d50c6b9aaa51b034` as `PINS` names it as `ZISK_COMMIT`, or of a crate that its lock holds, at that version (`proofman-fields` and `pil2-stark-recurser` 1.4.0-alpha), or a file of this repository, or a test of this crate, or the published analysis of section 5.1 at the commit named there), **Reasoned** (an argument, not a measurement or a proof checked by a machine), or **Unverified**.

## 1. What is fixed here

Fixed by this file: a leaf's public values as the fold reads them (section 3), keys as field elements (4), the hash family and its hash `H` (5), the accumulator (6), the fold's public values (7), the checks the fold circuit makes (8), the checks a verifier makes (9), the order of the folds and the free inputs of each (10), the command that gives these values (11), and the vectors (12).

The code of sections 3 and 6 to 9 is the crate `acc/` (`zk-fold-acc`), which holds that code and nothing else and which `zk-fold` re-exports; `formal/` proves it in Lean (`formal/README.md`, "What is proven: the fold's slots, accumulator and checks"). The family is **BLAKE3** (section 5). Every function here that hashes still takes the family as a parameter (the trait `Family`), so that the tests run each structural check over a stand-in as well and a model of the fold can take the hash as a parameter; the crate's family is `family::FIXED`, BLAKE3. The fold circuit's setup and its key (the fold root) are made from the circuit by `prover/fold-setup.sh` and pinned in this folder's `PINS` (section 15).

The fold circuit is ZisK's recurser at the pinned commit, unmodified, with two templates of ours (`NormalizePublics` and `AggregatePublics`) and its toml, which are the extension points the recurser offers (Verified, in source: `recurser/templates/aggregator.circom.tera`, which takes both in at lines 22 and 42 and calls them at 151-160 and 228-229). They are `circuits/normalize.circom` and `circuits/aggregate.circom`, with `ostia_fold.toml` (section 8).

## 2. Notation

- `p = 2^64 - 2^32 + 1`, the Goldilocks prime. Every value is a field element written as its canonical `u64`, in `[0, p)`. Equality is equality in the field.
- `Words` is four elements. `ACC_0 = (0, 0, 0, 0)`.
- `H(x_1, ..., x_m)` is the family's linear hash (section 5): `m` elements in, four out.
- `a ‖ b` is the concatenation of two runs of elements.

## 3. A leaf's public values

A block proof commits 64 public slots of 32 bits: the bytes `0x20`, then the block's 32-byte hash, then zeros, packed four bytes to a slot, little-endian. So `s(h)`, the slots of the block with hash `h = h_0 ... h_31`, are `s_0 = 0x20 + h_0·2^8 + h_1·2^16 + h_2·2^24`, `s_k = h_(4k-1) + h_(4k)·2^8 + h_(4k+1)·2^16 + h_(4k+2)·2^24` for `k = 1..7`, `s_8 = h_31`, and `s_9 .. s_63 = 0`. The hash starts one byte into the first slot and spans nine slots.

- Verified, in source: the sidecar accepts a block proof only with these public values (`sidecar/src/lib.rs:468-481`, `committed_hash`).
- Verified, by a test: the PLONK input of this chain's first block carries exactly `s(h)` for its block hash (`tests/layout.rs`, `the_leaf_layout_is_the_one_of_a_real_block_proof`), and ZisK's own BLAKE3 leaf proof reports the committed bytes packed this way once verified (`zisk_packs_the_committed_bytes_little_endian`, on `verifier/tests/fixtures/blake3_leaf.bin` of the pinned commit). The packing is the guest's, not the family's: the guest commits the same bytes whatever key proves it.
- Verified, in source: ZisK's verifier refuses a leaf whose outputs do not each fit in 32 bits (`verifier/src/verifier.rs:406-409`), and any proof whose public values are not canonical (`:381-382`).

The fold hashes the 64 slots themselves (section 6). It does not repack the hash into fewer elements, so no byte boundary has to be decomposed inside the circuit.

## 4. Keys as field elements

A 32-byte key (a program key `programVK`, the root of a release's final circuit `rootC`, a fold root `foldRoot`, as the sidecar's lines and the ledger write them in 64 hex characters) is four elements: element `i` is the big-endian `u64` of bytes `8i .. 8i+8`. A key with a word at or above `p` has no field form and is refused (`key_words` returns `None`).

- Verified, in source: the sidecar writes a STARK's program key and root this way (`sidecar/src/stark.rs`, `be_words`).
- Verified, by a test: the root ZisK's verifier has compiled in for its Poseidon1 release, read this way, is the `rootC` this chain's block proofs carry before the switch to BLAKE3 (`tests/layout.rs`, `the_root_s_word_order_is_the_release_s`): a real proof, so a check of the word order. The root of the release's BLAKE3 final circuit, `VADCOP_FINAL_VK_BLAKE3` (`verifier/src/keys.rs:35-36`), read the same way, is `0xedf3a1f810d95764e99c0db7affc52918f3bbc7444f222891d1675897a63cb2d` and has a field form (`the_blake3_release_root_is_the_tests_root`).

## 5. The hash family: BLAKE3

The fold circuit has to hash in the family of the proving key it runs under: the recurser's circuit carries only that family's gates (Verified, in source: `examples/recurser/hash/README.md:107-108`), and the recurser takes the family from the key itself and refuses to guess one (Verified, in source: `recurser/src/setup/command.rs:130-144`, `hash_from_global_info`). The leaves are verified inside the fold, so their family is the fold's too: the family is one choice for leaves and folds.

**The family is BLAKE3**, ZisK's default (Verified, in source: `common/src/hash_mode.rs:22-23`, the `#[default]` on `Blake3`), the family of the release's own verifier keys `VADCOP_FINAL_VK_BLAKE3` (`verifier/src/keys.rs:35-36`). Poseidon1, the family of this chain's block proofs before the switch (section 4), was the alternative; it is recorded here only as that, and no value of this file is given for it.

**`H`** is BLAKE3's linear hash, the leaf hash of the family's Merkle trees, over Goldilocks elements, giving four:

```
H(x_1, ..., x_m):
  bytes  = le64(x_1) ‖ ... ‖ le64(x_m)      each element's canonical value, 8 bytes little-endian (8m bytes)
  d      = BLAKE3-256(bytes)                 the standard unkeyed hash, 32 bytes
  w_i    = le64⁻¹(d[8i .. 8i+8])             for i = 0..3
  H      = (w_0, w_1, w_2, w_3), each w_i at or above p replaced by w_i - p
```

- Verified, in source: this is ZisK's `Blake3_8::linear_hash` (crate `proofman-fields` 1.4.0-alpha, `src/hash.rs:126-169`, `blake3_hash_le64`; the reduction is `canon` of `src/blake3_transcript.rs:29-38`), and the recurser's own BLAKE3 example uses that function in Rust and `LinearHash(12, 2, 1)` of the circom library's `hash/blake3/linearhash.circom` in its circuit, and states that the two agree (`examples/recurser/hash/README.md:104-107`, `common/src/lib.rs:17-24`, `guest/aggregations/circuits/aggregate.circom`).
- The crate's family, `family::Blake3`, calls `Blake3_8::linear_hash` itself, unmodified: the library's one dependency is `proofman-fields`, at the version and with the checksum that ZisK's own `Cargo.lock` at the pinned commit holds, and so is the `blake3` crate under it (Verified, by the tests: `tests/pins.rs`). The sidecar and the explorer's WebAssembly module already link that crate through ZisK's verifier.
- Verified, by the tests (`tests/family.rs`): `Blake3_8::linear_hash` is the definition above, computed apart from ZisK's code with BLAKE3's own crate, on runs of 1 to 300 elements (one 64-byte block, one 1,024-byte chunk, more than one chunk, and the step's 68 elements) with values at the edges of the field; an element and its value plus `p` hash alike.
- In the circuit, `H` over the step's 68 elements is `LinearHash(68, 2, 1)` of `hash/blake3/linearhash.circom` (68 inputs, Merkle arity 2, which is the only one the template takes, one element each), called as the recurser's example calls it (`tests/circuit/step_blake3.circom`). Verified, by the check (section 13): `tests/circuit_check.sh`, with ZisK's circom 2.2.3, its witness helpers and its circom library from an install of the pinned release (`cargo-zisk 1.4.0-alpha [cpu] (64a1f16)`), gave the reference's step on all 13 of its inputs, on a CPU host, on 2026-12-05. The library file it used, `circuits.gl/hash/blake3/linearhash.circom`, had the SHA-256 `d068e98dc10af901120931a7d0b2bcd044336e79003be818b176f617570f2171`, so a later run can be compared with this one.

In the crate the family is the trait `Family` (`src/family.rs`): `linear_hash(&[u64]) -> [u64; 4]`. The fold uses it on inputs of exactly 68 elements (section 6). The structural tests run over BLAKE3 and over a stand-in that only the tests use (`tests/common/mod.rs`), so the structure of sections 6 to 10 does not rest on the hash.

### 5.1 What security is claimed, and what is not

- **Every STARK level of the release's BLAKE3 key: 128 bits of proven round-by-round soundness** (classical), in the Johnson-bound regime, the setup's own target. The proximity-gap result it rests on up to the Johnson bound is BCHKS25 (IACR ePrint 2025/2055), a preprint (Verified, in the analysis below: its Part I rests on that result; the ePrint entry lists it as a preprint). Unverified in this repository: computed from every level's parameters of the release's BLAKE3 key with a port of ZisK's own soundness solver, a measurement that is not part of this repository. The figure is for every STARK level, not end to end.
- **Against a quantum attacker, about 64 bits** (Reasoned: a quadratic speed-up of the search halves the query and grinding bits).
- **No NIST security category is claimed.**
- **`H`'s collision resistance, and its preimage resistance at `ACC_0`** (Reasoned): the digest is four elements below `p`, about 2^256 values, so a generic collision search takes about 2^128 evaluations classically and about 2^85 with a quantum computer; the reduction below `p` maps fewer than 2^32 of the 2^64 values of a word onto others, which changes these figures by a negligible amount. A digest equal to `ACC_0 = (0, 0, 0, 0)` needs each of its four words to be `0` or `p` before the reduction, a chance of 2^-63 per word, so finding an input that hashes to `ACC_0` takes about 2^252 evaluations classically and about 2^126 with a quantum computer. Sections 6 and 9 rest on both.
- **Across the recursion: ZisK's published analysis, under two idealizations.** "Security of ZisK" (the ZisK Core Team, dated 2026-10-30; `src/security/` of `github.com/0xPolygonHermez/zisk-papers` at commit `37a9da6`) argues that ZisK's recursion composes. It holds under two idealizations it states: **straight-line extraction composes through the recursion**, and **preimage awareness of LtHash**, the lattice multiset hash that sums the instances' commitments into the recursion's global challenge (Verified, in the analysis: remark "Idealized Proof Model"; the lattice size, 368, is Unverified here). It is written for ZisK v0.16.1 with Poseidon2, and it states that BLAKE3 is an equally valid instantiation (Verified, in the analysis: its ledger, "Versions", and its system part); that it holds for the pinned release is Unverified (section 14).
- **Its concrete bound falls with the number of proofs, so with the number of leaves** (Reasoned, from the analysis's main theorem and its remark "Concrete Reading", which reads the bound as a statement about the structure of the reduction rather than a concrete level). Read as written, the bound charges the per-query round-by-round error once for each proof it counts: `3κ + 1` for a proof of `κ` instances (one final proof, `κ - 1` aggregation nodes, `κ` leaf verifiers and `κ` compressors; the `κ` instance proofs once together). One block proof then has about `128 - log2(3κ + 1)` bits: about 106 at the circuit's cap of `κ = 2^20 - 1` instances, and about 121 at `κ = 47`, the count of the heaviest of four test blocks of about 28 M gas proven under the BLAKE3 key (Unverified in this repository: measured outside it). The analysis is about one proof; the fold's layer above it is not part of it. Read the same way over a fold of `n` leaves, leaf `i` a block proof of `κ_i` instances, the count is `N(n) = Σ_i (3κ_i + 1) + (n - 1)`: the leaves' own trees, then the fold's `n - 1` folds, each counted as one proof (Unverified: the fold circuit's levels are not set yet). The bound is then about `128 - log2 N(n)` bits: with every leaf at 47 instances, about 119.8 for 2 leaves, 111.6 for 600 and 109.6 for 2,400; with every leaf at the cap, about `106.4 - log2 n`. The prover, not this chain, chooses each `κ_i` up to the cap.
- **The tree's shape.** The analysis requires at least two non-null children at every aggregation node (Verified, in the analysis: its ledger, "Requirements on the recursive verifiers"). Every fold of this file meets it, by the circuit and by construction (section 10).
- **Not claimed: 128 bits end to end.** That stays open until two steps are written (section 14): **O1**, one union bound over the oracle queries in place of the count of proofs above, which would make the bound independent of `κ` and of `n` (Reasoned; the analysis itself says such a bound could replace those factors, Verified, in the analysis: remark "Query Budget and the Factors"); and **O2**, a linear lemma for the LogUp bus, in place of the analysis's fingerprint lemma, which is quadratic in the number of distinct bus messages and, by the analysis's own concrete reading, gives at most about 109 bits at the cap (Verified, in the analysis: lemma "LogUp Fingerprint" and remark "Concrete Reading").

## 6. The accumulator

For a window of blocks with hashes `h_1, ..., h_n` in chain order:

```
acc_0 = ACC_0 = (0, 0, 0, 0)
acc_i = H(acc_(i-1) ‖ s(h_i))        68 elements: the four of acc_(i-1), then the 64 slots of block i
```

`acc_n` is the window's accumulator. It binds the hashes and their order under the collision resistance of `H`, and their number under that and the preimage resistance of `H` at `ACC_0`: two windows of different lengths with one accumulator give, read back from their common end, either a collision or an input that hashes to `ACC_0` (section 9) (Reasoned). Verified, by the tests (`tests/acc.rs`, under BLAKE3 and the stand-in; `tests/family.rs` and `tests/vectors.rs` against section 5's definition): it is this chain of steps; a change of one bit in any byte of any leaf changes it (every byte of every leaf of an 8-leaf window, and the first and last byte of the first, middle and last leaves of a 600-leaf window); so do swapping two leaves, dropping one and adding one.

## 7. The public values of a fold (`acc-v1`)

ZisK's recurser gives every proof it makes the public values `[flag, VK (4), outputs (64)]`: the flag is `1` for a leaf and `0` for a fold, and a fold's VK is its recursion domain, the fold root (Verified, in source: `aggregator.circom.tera:1-2`, `:45-51`, `:241-267`; the verifier reports them as `is_aggregate`, `program_vk` and `outputs`, `verifier/src/verifier.rs:199-209`, and refuses a fold whose VK is not the key it is checked under, `:401-405`). The 64 outputs of a fold, layout `acc-v1`:

| Outputs | Name | Value for a fold of leaves `a` to `b` |
|---|---|---|
| 0 to 3 | `accIn` | `acc_(a-1)`: the accumulator before its first leaf |
| 4 to 7 | `accOut` | `acc_b`: the accumulator after its last leaf |
| 8 | `count` | `b - a + 1` |
| 9 to 12 | `programVK` | the leaves' program key, as four elements |
| 13 to 16 | `rootC` | the root of the leaves' release, as four elements |
| 17 to 63 | | zero (`n-publics-agg = 17`; the recurser writes the zeros, `aggregator.circom.tera:234-239`) |

The fold of a whole window has `accIn = ACC_0`, `accOut = acc_n` and `count = n`.

`accIn` is what lets a fold be made in any shape (section 10): a fold of leaves `a` to `b` states where it starts, so two folds join when one ends where the other starts.

## 8. The fold's checks: the circuit's two templates

The recurser runs `NormalizePublics` on both inputs of every fold and uses its result only for a leaf; a fold's outputs pass through unchanged (Verified, in source: `aggregator.circom.tera:146-191`). Each input brings `FREE_INPUTS = 4` free inputs, which reach `NormalizePublics` for a leaf and `AggregatePublics` for a fold (`:62-67`, `:150-160`, `:192-209`, `:228-229`; the CLI takes them as `--free-inputs-a` and `--free-inputs-b`, and refuses any other count, `recurser/src/prove/validate.rs:86-98`).

The templates are `circuits/normalize.circom` and `circuits/aggregate.circom`, one file each: the recurser takes each body from the file the toml names and puts both into its circuit (Verified, in source: `recurser/src/templates.rs:269-313`), so a file holding both would put each template in twice. `ostia_fold.toml` names the two files, the allow-list (`programs = ["zec-reth"]`, the guest's program), `n-publics-agg = 17` and `free-inputs = 4`; these are the keys ZisK reads, and it refuses any other (Verified, in source: `ziskbuild/src/aggregation.rs:8-32`). The file's name has to be an identifier (`:175-178`), so it is `ostia_fold`. Verified, by the test `tests/circuit_files.rs` (every pull request): the toml, the shapes ZisK requires of the two templates (`recurser/src/templates.rs:146-174`), and their constants against `PINS`.

**`NormalizePublics`** (a leaf with public slots `P` and free inputs `X`, four elements):

```
accIn = X;  accOut = H(X ‖ P);  count = 1;  programVK, rootC as below;  outputs 17 to 63 zero
```

`programVK` is the allow-listed program key the recurser checked the leaf against (with one program on the allow-list, that entry; with several, the entry at the leaf's `programIndex`), and `rootC` is the root of the release the recurser checks leaves under (`rootCVadcopFinalZisk`, `aggregator.circom.tera:71, 135`). Both are constants of the circuit: in `circuits/normalize.circom` they are `FOLD_PROGRAM_VK` and `FOLD_LEAF_ROOT_C` of `PINS` (section 15), four words each. The recurser itself takes the allow-list's key from the guest's ELF; the setup checks that it is `FOLD_PROGRAM_VK` (section 15). Its free outputs, which the recurser passes to `AggregatePublics` in place of a leaf's free inputs (`aggregator.circom.tera:150-157, 200-206`), are zeros, and `AggregatePublics` uses no free value. `NormalizePublics` has no constraint that can fail, because it is also computed for a fold's outputs, which are any field elements (Reasoned from `:146-191`; tested in the model by `normalize_takes_any_publics_a_fold_s_included`). `X` is the prover's free choice; section 9 shows why that is safe.

**`AggregatePublics`** (`A` then `B`, each a normalized leaf or a fold's outputs; the free inputs are not used):

```
require  A.accOut    = B.accIn                       else "the second proof does not start where the first ends"
require  A.programVK = B.programVK, A.rootC = B.rootC else "another program key or root"
output   accIn = A.accIn;  accOut = B.accOut;  count = A.count + B.count;  programVK, rootC of A
```

It hashes nothing. The recurser itself also requires each leaf's program key to be on the allow-list and two folds to declare the same domain, and gives the result a declared domain, its own root for a fold of two leaves and an input fold's domain otherwise (Verified, in source: `aggregator.circom.tera:113-115`, `:241-264`). A verifier checks that domain against the fold root it verifies under (section 9).

The crate's `normalize` and `aggregate` are these two templates as functions, and the circuit must be unsatisfiable exactly where `aggregate` returns `Err`. Verified, by the tests: every binary tree of folds over 2 to 6 leaves, with each leaf given the accumulator before it, gives the window's outputs; so does every plan of section 10 for 2, 3, 5, 8 and 64 leaves, and each of its folds has the outputs of its own range; a leaf given another free input, a skipped leaf, and an input with another program key or root (any of the four words) do not fold.

**The circuit, on the CPU.** `tests/recurser.rs` runs the recurser's own circuit: its template at the pinned commit, rendered with these two files and the allow-list as ZisK's setup renders it (`tests/circuit/render`, which follows `gen_recurser`, `recurser/src/templates.rs:251-313`), with a stand-in for its two STARK verifiers as ZisK's own compile test has them (each takes only the proof's 69 public values and the root it would check the proof under), compiled with ZisK's circom and run by ZisK's witness code. It checks what the recurser and the two templates add around the verifiers; the verifiers are checked with real proofs (section 13). A refusal is a failed constraint whose values the inputs fix, so no witness satisfies it, and each test names the constraint. Verified, by `tests/recurser.rs` through `tests/recurser_check.sh` on a CPU host with the pinned release's circom and witness code, 2026-12-05:
- every fold of the chain and the balanced plan of 2, 3 and 8 leaves gives the reference's public values (flag 0, the domain, the outputs of `aggregate`), each fold counts its own range, at least two leaves, and the last passes `check_window` and has the outputs the vectors give for that window (with the circuit's program key in place of their test value);
- refused, each by the constraint named: a leaf whose program key differs from the allow-list's in any word (the recurser's allow-list check); a fold flagged as a leaf, whose key is a domain, not the program key (the same check); a leaf flagged as a fold, beside a leaf (it does not join it, and joined, its slots have zeros where a fold has its program key) or beside a fold (two folds declare one domain); a flag other than 0 or 1; two folds of different domains; a leaf given another accumulator, a skipped leaf, leaves in the wrong order, and parts that do not join (`AggregatePublics`' first check); and parts that join but name another program key or root, in any word (its second);
- taken: a fold's outputs reach `AggregatePublics` as they are, whatever `NormalizePublics` would make of them (values near p), and its free inputs change nothing; a first leaf given another start, whose fold then states that start as `accIn`, which `check_window` refuses (section 9);
- taken by the circuit alone, and refused by the verifier: two leaves flagged as folds whose slots happen to join. Their fold declares the program key as its domain, which is not the fold root (section 9, check 1); each of them is checked under the program key as a root, which a leaf does not verify under (Unverified until real proofs, section 13).

## 9. What a verifier checks of a folded proof

A folded proof is accepted for the window `h_1 .. h_n` under the keys `programVK`, `rootC`, `foldRoot` when:

1. it verifies with ZisK's verifier under `foldRoot`, as a fold (`is_aggregate` true, and its VK is `foldRoot`; the verifier checks both, Verified as in section 7), and
2. its outputs pass `check_window`, in this order:
   1. `n >= 2` (the recurser always folds two proofs, so no fold covers one leaf), else `a window holds at least two blocks`;
   2. outputs 17 to 63 are zero, else `the folded proof has a value outside its layout`;
   3. `programVK` and `rootC` are the window's, else `the folded proof was made for another program key or root`;
   4. `count = n`, else `the folded proof's count is not the number of blocks`;
   5. `accIn = ACC_0`, else `the folded proof does not start at the first accumulator`;
   6. `accOut = acc_n` computed from the hashes, else `the folded proof is not the fold of these block hashes`.

Why this is enough (Reasoned). A satisfied fold over leaves `1 .. m` states `accOut = H(... H(H(accIn ‖ P_1) ‖ P_2) ... ‖ P_m)`, where each `P_j` is the public slots of a leaf proof that verified under an allow-listed program key and the release's root: a leaf's `accIn` is its free input, and each join requires the left part's `accOut` to be the right part's `accIn`.

**Check 6 alone is not enough; check 5 (or check 4) is required beside it.** A fold of only the window's last `m < n` leaves, whose first leaf was given `acc_(n-m)` as its free input, is a satisfied fold with `accOut = acc_n`, and no collision of `H` is involved. Only checks 4 and 5 refuse it (Verified, by the test `a_fold_in_another_order_or_from_another_start_is_refused`: the fold of leaves 2 and 3 from `acc_1` has the window's `acc_3`, and it is refused as `OtherCount` for the window and as `NotFromStart` for its own two blocks).

**The argument.** `accIn = ACC_0` (check 5) and `accOut = acc_n` (check 6) give `m = n` and `P_i = s(h_i)` for every `i`, unless `H` has a collision or someone knows an input that hashes to `ACC_0`. Compare the fold's chain of steps and the window's from their common end backwards. While both have a step left, equal outputs from different inputs are a collision, and equal inputs give the same `P` and the same accumulator one step back. If `m ≠ n`, the shorter chain reaches `ACC_0` while the longer still has a step, whose output is then `ACC_0`: an input that hashes to `(0, 0, 0, 0)`, which takes preimage resistance, not collision resistance (section 5.1). Check 4 gives `m = n` directly instead (each leaf states `count = 1` and each join adds, so `count` is the number of leaves unless there are `p` or more), and then check 6 gives `P_i = s(h_i)` and `accIn = ACC_0` under collision resistance alone. Either way every block of the window was proven, in this order. The verifier makes all six checks, and each of checks 4, 5 and 6 is the only one to refuse some changed output (Verified, by `the_check_takes_the_fold_of_the_window_and_nothing_else`).

**The free inputs need no check of their own.** The first leaf's free input is the fold's `accIn`, which check 5 binds to `ACC_0`. Every later leaf's free input is the `accIn` of the part it starts, which that part's join binds to the `accOut` of the part before it.

Verified, by the tests: the fold of the window passes; one hash changed (first, middle or last leaf), two swapped, one more or one fewer, any output changed (each field, a word of each key, a zero), or keys other than the window's, are each refused with their reason; a fold of the same blocks in another order passes only for that order, and a fold that starts after the window's first block is refused.

The sidecar's `verifyFold` owns its line, its answers and its reasons (another change); these texts are offered to it.

## 10. The order of the folds and their free inputs

A window of `n >= 2` leaves takes `n - 1` folds. `plan(shape, n)` lists them so that each fold's operands exist before it: `leaf:i` is the window's leaf `i` and `fold:k` the plan's fold `k`, both counted from 1.

- `chain`: `(leaf:1, leaf:2)`, then `(fold:k-1, leaf:k+1)`. Each block can be folded in as it comes.
- `balanced`: neighbours paired level by level from the left, an odd last one carried to the next level; depth `ceil(log2 n)`.

The free inputs of an operand are `acc_(i-1)` for `leaf:i` and `(0, 0, 0, 0)` for a fold, whose free inputs the circuit does not use. In a chain every free input is `ACC_0` (for `leaf:1`) or the left operand's `accOut`, so the two operands alone fix them (Verified, by the tests: `in_a_chain_every_free_input_is_the_start_or_the_left_operand_s_end`). In a balanced tree the left leaf of an inner pair needs the accumulator of every leaf before it, which neither operand carries: whatever runs a fold of that shape needs the window's earlier hashes (Reasoned).

Verified, by the tests: every plan of 2 to 70 leaves in both shapes uses each leaf and each fold exactly once, only after it exists, joins consecutive ranges, and ends with a fold of the whole window.

**Two non-null children at every fold.** ZisK's recursion analysis requires at least two non-null children at every aggregation node (section 5.1). Every fold meets it, whatever made it, and every plan by construction:

- The fold circuit verifies both of its proofs, with no input that switches either verifier off. The recurser generates its two verifiers without an `enable` input (Verified, in source: `recurser/src/setup/proving_key.rs:77-80`, `enable_input: false`, and `:111-114`, `EnableInput::None`), and a verifier generated so fixes `enabled <== 1` (Verified, in source: `pil2-stark-recurser` 1.4.0-alpha, the version and checksum ZisK's lock holds, `stark2circom/circom_verifier/tera/stark_verifier_gl.circom.tera:758-763` and `stark_verifier_bn128.circom.tera:612-617`).
- A leaf states `count = 1` and a fold the sum of its two children's counts (section 8), so each child of a satisfied fold covers at least one leaf, and the fold at least two (Reasoned).
- A plan folds `n >= 2` leaves in `n - 1` folds, each joining two different operands that exist before it and cover at least one leaf each; an odd last operand of a balanced level is carried up a level, never folded alone (Verified, by the test `every_fold_has_two_non_null_children`: every plan of 2 to 70, 600 and 2,400 leaves in both shapes).
- The verifier takes a folded proof only for `n >= 2` blocks and with `count = n` (section 9, checks 1 and 4).
- The setup checks the circuit it generated: the verifier it generated fixes `enabled <== 1` and nothing in it takes an enable input (`prover/fold-setup.sh`, section 15). On the CPU every fold of the plans of 2, 3 and 8 leaves counted at least two leaves (section 8).

The trees inside each block proof are the release's own aggregation, which this file does not change; whether the release requires two non-null children there is Unverified (section 14).

## 11. The command

`zk-fold` (`src/main.rs`, `src/cli.rs`) prints the reference's values:

```
zk-fold slots <block hash>              the 64 public slots of a proof of that block
zk-fold key <64 hex>                    a key as four field elements
zk-fold plan chain|balanced <count>     the folds of a window: <k> <a> <b> <first> <last>
zk-fold free-inputs chain|balanced      the free inputs of each fold: <k> <a> <b> <a's> <b's>
zk-fold outputs <programVK> <rootC>     the 64 outputs of the window's fold
zk-fold family                          the hash family
```

`free-inputs` and `outputs` read the window's block hashes, one a line, from standard input, and hash with BLAKE3; `family` prints `blake3`. The free inputs are printed comma-separated, as `cargo-zisk aggregate --free-inputs-a` takes them. Verified, by the tests (`tests/cli.rs`): the program as built prints `blake3` and the reference's BLAKE3 values, bad input is refused, and given the stand-in through the same code each command gives the stand-in's values.

## 12. The vectors

`vectors/acc-v1.json`, family `blake3`, holds:

- the positions of section 7, the free-input and step-input sizes, and `H`'s definition in words;
- the keys the vectors use: `rootC`, the root of the release's BLAKE3 final circuit (section 4), and `programVK`, a **test value**, the SHA-256 of the ASCII text `ostia-fold-acc-v1 programVK` (the guest's own program key under the BLAKE3 key is `FOLD_PROGRAM_VK`, section 15, which the circuit holds; the vectors keep the test value, and the accumulator does not depend on it);
- five leaves (block 1 of this chain, all zeros, all `0xff`, the bytes `0 .. 31`, and test leaf 1), each with its slots and its first step `H(ACC_0 ‖ s(h))`, and the accumulators `acc_0 .. acc_5` of the five in that order;
- the accumulators `acc_0 .. acc_8` of test leaves 1 to 8, and the 64 outputs of the fold of test leaves 1 to `n` for `n` = 2, 3, 8 and 600;
- the plans of 2, 3, 5 and 8 test leaves in both shapes, each fold with its operands, their free inputs, its range and the accumulators before and after the range.

Test leaf `i` is the SHA-256 of the ASCII text `ostia-fold-acc-v1 leaf <i>`. Verified, by the tests (`tests/vectors.rs`): the file is exactly what the reference makes, the reference gives every value in it, and every hashed value in it is section 5's definition of `H` computed from the file's own inputs with BLAKE3's own crate, none of ZisK's code and none of this crate's hashing.

## 13. Tests, and where each runs

| Test | What | Where |
|---|---|---|
| `tests/acc.rs` | sections 3, 4, 6 to 10, each test that hashes under BLAKE3 and the stand-in | every pull request (`.github/workflows/fold.yml`) |
| `tests/family.rs` | section 5: the family is BLAKE3 and `Blake3_8::linear_hash` is the section's definition | every pull request |
| `tests/layout.rs` | sections 3 and 4 against real proofs | every pull request |
| `tests/acc_equiv.rs` | the code of `acc/` (the leaf's slots, the accumulator, the public values, the two templates as functions and the verifier's check) against the same functions as they were written before they moved there, on 3,000 generated cases each over BLAKE3 and the stand-in | every pull request |
| `tests/lean_vectors.rs` | `vectors/acc-lean.json`, which `formal/OstiaFold/Vectors.lean` writes from the Lean spec and the Lean transcription of the two templates (with a BLAKE3 of its own), replayed over BLAKE3; its 13 `circuit_steps` are the inputs `tests/circuit.rs` runs through the circuit's hash | every pull request |
| `tests/cli.rs`, `tests/vectors.rs`, `tests/pins.rs` | sections 11, 12; the ZisK crates are the pinned release, and the hash's crates are the ones ZisK's lock holds | every pull request |
| `tests/circuit.rs` via `tests/circuit_check.sh <ZisK bin>` | the circom `LinearHash(68, 2, 1)` of BLAKE3 gives the reference's step, on 13 inputs (every step of two windows, a fold's outputs, elements near `p`) | a CPU host with a ZisK install of the pinned release |
| `tests/circuit_files.rs` | sections 7, 8 and 15: the toml, the two templates' shapes and constants, `PINS`, and the lock of the setup's Node tool | every pull request |
| `tests/circuit/render` (its own tests) | the renderer of ZisK's recurser template that the CPU check uses | every pull request |
| `tests/fold_setup_static.sh` | section 15: `prover/fold-setup.sh` against stand-ins for ZisK, Node and npm: each check refuses what it should, and the pinned result is taken | every pull request |
| `tests/recurser.rs` via `tests/recurser_check.sh <ZisK bin> [<generated circuit>]` | section 8: the recurser's circuit with the two templates and a stand-in for its verifiers, on 9 tests; with the circuit a real setup generated, that it is the same rendering outside the verifiers' blocks | a CPU host with a ZisK install of the pinned release |
| `prover/fold-setup.sh` | section 15: the setup, twice, byte-identical, and its result against `PINS` | a host with ZisK, the BLAKE3 proving key and about 44 GiB of memory; no GPU |
| `tests/real_fold.rs`, with the folds `tests/real_fold_make.sh` makes | real folds made by the circuit on live leaves: their outputs are the reference's, the check takes them and refuses a changed window, another program key or root, and another count, and a leaf and a fold do not pass for each other (`tests/real_fold_make.sh` also makes folds of 2, 3 and 8 leaves in both shapes and runs the circuit's own refusals, on a GPU host) | every pull request, on `tests/fixtures/real` (one chain fold of the first 8 live leaves, blocks 138534 to 138541, with the first leaf); the larger windows and the measurement are `tests/m2b/` and `MEASUREMENTS.md` |

The library also builds for `wasm32-unknown-unknown`, which the sidecar's and the explorer's WebAssembly module need.

## 14. Open

- Unverified: the circuit with real proofs: that a real fold made by it has the outputs of section 7, that it refuses a leaf of another program, and that a leaf and a fold do not verify for each other (`tests/real_fold_make.sh` and `tests/real_fold.rs`, with the first real folds on a GPU). On the CPU, with a stand-in for its verifiers, it is Verified (section 8).
- Open, **O1**: one union bound over the oracle queries, in place of the count of proofs in ZisK's bound, so that the bound no longer falls with the number of instances or of leaves (section 5.1).
- Open, **O2**: a linear lemma for the LogUp bus, in place of the analysis's fingerprint lemma, which is quadratic in the number of distinct bus messages (section 5.1).
- Until O1 and O2 are written, 128 bits is claimed for every STARK level, not end to end; across the recursion the bound is the function of the number of leaves of section 5.1, under the analysis's two idealizations.
- Unverified: that ZisK's analysis, written for v0.16.1 with Poseidon2, holds for the pinned release with BLAKE3 and extends to the fold's layer; and that the release requires two non-null children at the aggregation nodes inside each block proof (section 10).
- Unverified here: the per-level figure of section 5.1, the instance count of 47 and the lattice size of 368, measured or read outside this repository.
- Unmeasured: the time of a fold of this circuit, and its proof's size (the first real folds). The circuit fits the release's final circuit's size, which the recurser requires (`recurser/src/setup/proving_key.rs:197-212`): the setup laid it out in 2^18 rows, bound by the BLAKE3 hashes of its two verifiers and the step's, 4,625 of the 4,680 blocks that size holds (Verified: the setup's log, section 15). So there is room for about 55 more BLAKE3 blocks; the circuit's two `LinearHash(68, 2, 1)` (one in each input's `NormalizePublics`) take nine each (Reasoned: 544 bytes in 64-byte blocks).
- Unverified: whether whatever runs the folds for the builder can give a balanced tree's inner left leaves their free input (section 10); a chain needs nothing beyond its two operands.

## 15. The setup and its pins

`prover/fold-setup.sh <guest ELF> <BLAKE3 proving key> <out>` sets the circuit up with ZisK's own command, `cargo-zisk setup --aggregation`, unmodified, under the BLAKE3 proving key. That command takes an aggregation as `<programs>/aggregations/<name>.toml` and finds the allow-list's program, by name, as the ELF of the guest workspace at `<programs>` (Verified, in source: `cli/src/commands/user/recurser_common.rs:17-69`, `ziskbuild/src/build.rs:220-278`), so the script lays out a folder that way with the guest's ELF. It runs the guest's own setup there first, `cargo-zisk setup -e`, because the recurser reads the program key from the ROM setup that one caches (`rom-setup/src/rom_merkle.rs:117-124`). It sets the setup's one Node tool, pil2-compiler, from `package-lock.json` (npm ci, install scripts off), checks the installed tree, and points the setup at it with `PIL2C_EXEC`, which the setup looks at before anything else (`pil2-stark-setup` 1.4.0-alpha, `src/proving_key/recursive.rs:997-1012`), so the setup's own `npm install` of it at a branch (`package.json` and `src/proving_key/node_deps.rs` of that crate) never runs. Before the setup it also checks the release, the ELF against the root `PINS`' `GUEST_ELF_SHA256`, the four files of the key the setup reads, and the circuit's two constants; after it, that the recurser took `FOLD_PROGRAM_VK` as its allow-list (it derives the key from the ELF itself) and `FOLD_LEAF_ROOT_C` as the leaves' root, that the verifier it generated fixes `enabled <== 1` and nothing takes an enable input (section 10), that the two runs, in two folders, gave byte-identical files, and that they are the ones `PINS` pins. The files are seven: the recurser's const, key (JSON and binary), exec and dat files, its manifest, and `recurser_aggregator.so`, the witness library its registration loads (a registration without it fails with "Rust lib dynamic library not found").

| Pin | What | Where it comes from |
|---|---|---|
| `FOLD_PROGRAM_VK` | the one key on the allow-list | the ROM setup of the guest's ELF under the BLAKE3 key. Verified on a CPU host, 2026-12-05: `prover/build-guest.sh` at `main` built an ELF with `GUEST_ELF_SHA256` and printed this key under that key, and the setup derived the same key from the ELF |
| `FOLD_LEAF_ROOT_C` | the root the recurser checks leaves under | `VADCOP_FINAL_VK_BLAKE3` of ZisK's verifier (Verified, `tests/layout.rs`), and the key's `vadcop_final.verkey.json` (Verified, by the setup's check) |
| `FOLD_BLAKE3_SETUP_SHA256`, `FOLD_SETUP_*_SHA256` | the BLAKE3 proving key archive and the four files the setup reads | Verified on a CPU host, 2026-12-05: a download from ZisK's setup bucket had this SHA-256, and its 1,012 files matched the list taken when the key was first measured, which gives these four |
| `FOLD_NODE_TREE_SHA256` | pil2-compiler at `e2a7f265` and its packages | Verified: two installs from the lock gave it. The commit is the head of `develop-0.15.0`, the branch the setup's own manifest names, on 2026-12-05, and the one `prover/plonk-key` pins; every package entry in the lock is the same as in `prover/plonk-key/package-lock.json` |
| `FOLD_RECURSER_ID`, `FOLD_ROOT`, `FOLD_*_SHA256` | the recurser's id, the fold root, and its files | Verified on a CPU host (16 vCPU), 2026-12-05: two runs in two folders gave byte-identical files, every file of the recurser's folder, and the script's checking mode then found the setup to be these pins (two more runs); each setup took 5.6 to 5.7 minutes, and the largest process of the run held 43.2 GiB of memory |

A chain whose guest is built from its own genesis has another program key, so another fold key. `fold/keys/<first four bytes of the key>.PINS` holds that key's `FOLD_PROGRAM_VK`, the `FOLD_ELF_SHA256` of its guest and the setup's results (`FOLD_RECURSER_ID`, `FOLD_ROOT`, `FOLD_*_SHA256`); `FOLD_KEY_PINS=<that file> prover/fold-setup.sh ...` reads it after `fold/PINS`, which keeps the release, the proving key and the Node tool. The circuit stays one text: the script writes `FOLD_PROGRAM_VK` into the `PROGRAM_VK` line of its own copy of `normalize.circom` (`<out>/circuits`), in the source's spelling, so the default key gives the source's text and the fold root of `fold/PINS`. `fold/tests/pins.rs` checks each key file, and `tests/fold_setup_static.sh` the script's use of it. The live TestNet chain's key file (`fold/keys/3e036233.PINS`) was verified on a CPU host (16 vCPU), 2026-12-06: its guest ELF (SHA-256 `79239ad0...`) under the BLAKE3 key gave program key `0x3e036233...ab8d`, and two separate runs of the script (each of two setups in two folders) gave byte-identical files and fold root `0x6b73ba5b...941d`.

The fold root is a function of the circuit's text (both templates, comments included), the allow-list, the key and the release: any change to them is a new fold root, which the ledger takes as a new fold key. Verified, by `tests/recurser_check.sh` with the circuit the setup generated: outside the verifiers' blocks, which ZisK's own code writes, it is the rendering the CPU tests run (section 8).
