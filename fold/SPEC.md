# The fold of a window: accumulator and public values, layout `acc-v1`

A checkpoint proves that every block of a window was proven, in order, by folding the window's block proofs (the leaves) into one STARK with ZisK's recurser. This file fixes what that folded proof states and how a verifier reads it. The crate in this folder, `zk-fold`, is the reference: the fold circuit, the sidecar's `verifyFold`, the explorer and an outside audit compute the same values, and `vectors/acc-v1.json` ties them together.

Each claim is marked **Verified** (with its source: a file and line at the pinned ZisK commit, `64a1f1664184e76053686745d50c6b9aaa51b034` as `PINS` names it as `ZISK_COMMIT`, or a file of this repository, or a test of this crate), **Reasoned** (an argument, not a measurement or a proof checked by a machine), or **Unverified**.

## 1. What is fixed here, and what is held

Fixed by this file: a leaf's public values as the fold reads them (section 3), keys as field elements (4), the accumulator as a function of the hash (6), the fold's public values (7), the checks the fold circuit makes (8), the checks a verifier makes (9), the order of the folds and the free inputs of each (10), and the command that gives these values (11).

**Held:** the hash family (section 5), and with it the in-circuit hash, the fold circuit's setup and its key (the fold root). Every function here that hashes takes the family as a parameter, and the crate builds in none (`family::FIXED` is `None`). Fixing the family adds its adapter to `src/family.rs` and its values to `vectors/acc-v1.json`, and section 5 names it; nothing else in this file changes.

The fold circuit is ZisK's recurser at the pinned commit, unmodified, with two templates of ours (`NormalizePublics` and `AggregatePublics`) and its toml, which are the extension points the recurser offers (Verified, in source: `recurser/templates/aggregator.circom.tera`, which takes both in at lines 22 and 42 and calls them at 151-160 and 228-229). Those templates are written in a later change, against this file.

## 2. Notation

- `p = 2^64 - 2^32 + 1`, the Goldilocks prime. Every value is a field element written as its canonical `u64`, in `[0, p)`. Equality is equality in the field.
- `Words` is four elements. `ACC_0 = (0, 0, 0, 0)`.
- `H(x_1, ..., x_m)` is the family's linear hash (section 5): `m` elements in, four out.
- `a ‖ b` is the concatenation of two runs of elements.

## 3. A leaf's public values

A block proof commits 64 public slots of 32 bits: the bytes `0x20`, then the block's 32-byte hash, then zeros, packed four bytes to a slot, little-endian. So `s(h)`, the slots of the block with hash `h = h_0 ... h_31`, are `s_0 = 0x20 + h_0·2^8 + h_1·2^16 + h_2·2^24`, `s_k = h_(4k-1) + h_(4k)·2^8 + h_(4k+1)·2^16 + h_(4k+2)·2^24` for `k = 1..7`, `s_8 = h_31`, and `s_9 .. s_63 = 0`. The hash starts one byte into the first slot and spans nine slots.

- Verified, in source: the sidecar accepts a block proof only with these public values (`sidecar/src/lib.rs:468-481`, `committed_hash`).
- Verified, by a test: the PLONK input of this chain's first block carries exactly `s(h)` for its block hash (`tests/layout.rs`, `the_leaf_layout_is_the_one_of_a_real_block_proof`), and ZisK's own leaf proofs of both candidate families report the committed bytes packed this way once verified (`zisk_packs_the_committed_bytes_little_endian_in_both_candidate_families`, on `verifier/tests/fixtures/{blake3,poseidon1}_leaf.bin` of the pinned commit).
- Verified, in source: ZisK's verifier refuses a leaf whose outputs do not each fit in 32 bits (`verifier/src/verifier.rs:406-409`), and any proof whose public values are not canonical (`:381-382`).

The fold hashes the 64 slots themselves (section 6). It does not repack the hash into fewer elements, so no byte boundary has to be decomposed inside the circuit.

## 4. Keys as field elements

A 32-byte key (a program key `programVK`, the root of a release's final circuit `rootC`, a fold root `foldRoot`, as the sidecar's lines and the ledger write them in 64 hex characters) is four elements: element `i` is the big-endian `u64` of bytes `8i .. 8i+8`. A key with a word at or above `p` has no field form and is refused (`key_words` returns `None`).

- Verified, in source: the sidecar writes a STARK's program key and root this way (`sidecar/src/stark.rs`, `be_words`).
- Verified, by a test: the root ZisK's verifier has compiled in for the Poseidon1 release, read this way, is the `rootC` this chain's proofs carry today (`tests/layout.rs`, `the_root_s_word_order_is_the_release_s`), and each candidate's release root has a field form (`each_candidate_s_root_has_a_field_form`).

## 5. The hash family (held)

The fold circuit has to hash in the family of the proving key it runs under: the recurser's circuit carries only that family's gates (Verified, in source: `examples/recurser/hash/README.md:107-108`). The leaves are verified inside the fold, so their family is the fold's too: the family is one choice for leaves and folds.

`H` is that family's linear hash, the leaf hash of its Merkle trees, over Goldilocks elements, giving four elements. In the crate it is the trait `Family` (`src/family.rs`): `linear_hash(&[u64]) -> [u64; 4]`. The fold uses it on inputs of exactly 68 elements (section 6).

**Not fixed yet.** The candidates, in order: BLAKE3, then Poseidon1. Each has, at the pinned commit:

| Candidate | Rust (ZisK's `proofman-fields` 1.4.0-alpha) | circom (ZisK's library `circuits.gl`) | Leaf fixture of ZisK's verifier |
|---|---|---|---|
| BLAKE3 | `Blake3_8::linear_hash` | `hash/blake3/linearhash.circom`, `LinearHash(n, 2, 1)` | `blake3_leaf.bin` |
| Poseidon1 | `Poseidon1_16::linear_hash` | `hash/poseidon1/linearhash.circom`, `LinearHash(n, 1)` | `poseidon1_leaf.bin` |

Verified, in source: both implement `Hash<Goldilocks>::linear_hash(&[F]) -> [F; 4]` (`proofman-fields` 1.4.0-alpha, `src/hash.rs`); the recurser's hash example calls the BLAKE3 one as `LinearHash(12, 2, 1)` (`examples/recurser/hash/guest/aggregations/circuits/aggregate.circom`). The call `LinearHash(68, 2, 1)` for BLAKE3 and `LinearHash(68, 1)` for Poseidon1 agreeing with the Rust function on 68 inputs is checked by `tests/circuit_check.sh` with a ZisK install (section 13) and is Unverified until that check has run for the family.

Every test of this crate that hashes runs over both candidates and over a stand-in that only the tests use (`tests/common/mod.rs`), so nothing here depends on which is chosen.

## 6. The accumulator

For a window of blocks with hashes `h_1, ..., h_n` in chain order:

```
acc_0 = ACC_0 = (0, 0, 0, 0)
acc_i = H(acc_(i-1) ‖ s(h_i))        68 elements: the four of acc_(i-1), then the 64 slots of block i
```

`acc_n` is the window's accumulator. It binds the hashes, their order and their number, under the collision resistance of `H` (Reasoned). Verified, by the tests (`tests/acc.rs`, for each family): it is this chain of steps; a change of one bit in any byte of any leaf changes it (every byte of every leaf of an 8-leaf window, and the first and last byte of the first, middle and last leaves of a 600-leaf window); so do swapping two leaves, dropping one and adding one.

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

**`NormalizePublics`** (a leaf with public slots `P` and free inputs `X`, four elements):

```
accIn = X;  accOut = H(X ‖ P);  count = 1;  programVK, rootC as below;  outputs 17 to 63 zero
```

`programVK` is the allow-listed program key the recurser checked the leaf against (with one program on the allow-list, that entry; with several, the entry at the leaf's `programIndex`), and `rootC` is the root of the release the recurser checks leaves under (`rootCVadcopFinalZisk`, `aggregator.circom.tera:71, 135`). Both are constants of the circuit. `NormalizePublics` has no constraint that can fail, because it is also computed for a fold's outputs, which are any field elements (Reasoned from `:146-191`; tested in the model by `normalize_takes_any_publics_a_fold_s_included`). `X` is the prover's free choice; section 9 shows why that is safe.

**`AggregatePublics`** (`A` then `B`, each a normalized leaf or a fold's outputs; the free inputs are not used):

```
require  A.accOut    = B.accIn                       else "the second proof does not start where the first ends"
require  A.programVK = B.programVK, A.rootC = B.rootC else "another program key or root"
output   accIn = A.accIn;  accOut = B.accOut;  count = A.count + B.count;  programVK, rootC of A
```

It hashes nothing. The recurser itself also requires each leaf's program key to be on the allow-list and two folds to declare the same domain, and gives the result a declared domain, its own root for a fold of two leaves and an input fold's domain otherwise (Verified, in source: `aggregator.circom.tera:113-115`, `:241-264`). A verifier checks that domain against the fold root it verifies under (section 9).

The crate's `normalize` and `aggregate` are these two templates as functions, and the circuit must be unsatisfiable exactly where `aggregate` returns `Err`. Verified, by the tests: every binary tree of folds over 2 to 6 leaves, with each leaf given the accumulator before it, gives the window's outputs; so does every plan of section 10 for 2, 3, 5, 8 and 64 leaves, and each of its folds has the outputs of its own range; a leaf given another free input, a skipped leaf, and an input with another program key or root (any of the four words) do not fold.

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

Why this is enough (Reasoned): a satisfied fold over leaves `1 .. m` states `accOut = H(... H(H(accIn ‖ P_1) ‖ P_2) ... ‖ P_m)`, where each `P_j` is the public slots of a leaf proof that verified under an allow-listed program key and the release's root, because each join requires the left part's end to be the right part's start. If that equals `acc_n` computed from `ACC_0` over `s(h_1) .. s(h_n)`, then, unless `H` has a collision, `m = n`, `accIn = ACC_0` and `P_i = s(h_i)` for every `i`: every block of the window was proven, in this order. Checks 4 and 5 follow from check 6 under the same assumption; they are kept because they cost nothing and make a refusal say what is wrong. The free inputs need no check of their own: a wrong one makes a join unsatisfiable or the end `accOut` differ.

Verified, by the tests: the fold of the window passes; one hash changed (first, middle or last leaf), two swapped, one more or one fewer, any output changed (each field, a word of each key, a zero), or keys other than the window's, are each refused with their reason; a fold of the same blocks in another order passes only for that order, and a fold that starts after the window's first block is refused.

The sidecar's `verifyFold` owns its line, its answers and its reasons (another change); these texts are offered to it.

## 10. The order of the folds and their free inputs

A window of `n >= 2` leaves takes `n - 1` folds. `plan(shape, n)` lists them so that each fold's operands exist before it: `leaf:i` is the window's leaf `i` and `fold:k` the plan's fold `k`, both counted from 1.

- `chain`: `(leaf:1, leaf:2)`, then `(fold:k-1, leaf:k+1)`. Each block can be folded in as it comes.
- `balanced`: neighbours paired level by level from the left, an odd last one carried to the next level; depth `ceil(log2 n)`.

The free inputs of an operand are `acc_(i-1)` for `leaf:i` and `(0, 0, 0, 0)` for a fold, whose free inputs the circuit does not use. In a chain every free input is `ACC_0` (for `leaf:1`) or the left operand's `accOut`, so the two operands alone fix them (Verified, by the tests: `in_a_chain_every_free_input_is_the_start_or_the_left_operand_s_end`). In a balanced tree the left leaf of an inner pair needs the accumulator of every leaf before it, which neither operand carries: whatever runs a fold of that shape needs the window's earlier hashes (Reasoned).

Verified, by the tests: every plan of 2 to 70 leaves in both shapes uses each leaf and each fold exactly once, only after it exists, joins consecutive ranges, and ends with a fold of the whole window.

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

The last three read the window's block hashes, one a line, from standard input, and need the family: while it is held they exit with `the fold's hash family is not fixed yet`. The free inputs are printed comma-separated, as `cargo-zisk aggregate --free-inputs-a` takes them. Verified, by the tests (`tests/cli.rs`): the program as built gives that answer for the three, the others answer, bad input is refused, and given a family through the same code each command gives the reference's values.

## 12. The vectors

`vectors/acc-v1.json` holds what does not depend on the family: the positions of section 7, the free-input and step-input sizes, this chain's program key and root as words, the slots of five block hashes (block 1 of this chain, all zeros, all `0xff`, the bytes `0 .. 31`, and test leaf 1), and the plans of 2, 3, 5 and 8 leaves in both shapes. Test leaf `i` is the SHA-256 of the ASCII text `ostia-fold-acc-v1 leaf <i>`. Its `family` is `null`: the accumulators, a fold's outputs and the free inputs are added when the family is fixed. Verified, by the tests (`tests/vectors.rs`): the file is exactly what the reference makes, and the reference gives every value in it.

## 13. Tests, and where each runs

| Test | What | Where |
|---|---|---|
| `tests/acc.rs` | sections 3, 4, 6 to 10, each test that hashes over both candidates and the stand-in | every pull request (`.github/workflows/fold.yml`) |
| `tests/layout.rs` | section 3 and 4 against real proofs | every pull request |
| `tests/cli.rs`, `tests/vectors.rs`, `tests/pins.rs` | sections 11, 12; the ZisK crates are the pinned release | every pull request |
| `tests/circuit.rs` via `tests/circuit_check.sh <ZisK bin> blake3\|poseidon1` | a candidate's circom `LinearHash` on 68 inputs gives the reference's step, on 13 inputs (every step of two windows, a fold's outputs, elements near `p`) | a CPU host with a ZisK install of the pinned release |
| `tests/real_fold.rs` | real folds made by the circuit: their outputs are the reference's, the check takes them and refuses a changed window, a leaf and a fold do not pass for each other | **pending**: needs the circuit, its family, its setup and a GPU; ignored until then |

The library also builds for `wasm32-unknown-unknown`, which the sidecar's and the explorer's WebAssembly module need, and depends on nothing.

## 14. Open

- Unverified: the fold circuit itself (the two templates, the toml, the setup and the fold root). It is written against sections 7 and 8, after the family is fixed.
- Unverified: that a real fold made by that circuit has the outputs of section 7 (`tests/real_fold.rs`).
- Unverified: whether whatever runs the folds for the builder can give a balanced tree's inner left leaves their free input (section 10); a chain needs nothing beyond its two operands.
