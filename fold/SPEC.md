# The fold of a window: accumulator and public values, layout `acc-v1`

A checkpoint proves that every block of a window was proven, in order, by folding the window's block proofs (the leaves) into one STARK with ZisK's recurser. This file fixes what that folded proof states and how a verifier reads it. The crate in this folder, `zk-fold`, is the reference: the fold circuit, the sidecar's `verifyFold`, the explorer and an outside audit compute the same values, and `vectors/acc-v1.json` ties them together.

Each claim is marked **Verified** (with its source: a file and line at the pinned ZisK commit, `64a1f1664184e76053686745d50c6b9aaa51b034` as `PINS` names it as `ZISK_COMMIT`, or of the crate `proofman-fields` 1.4.0-alpha that its lock holds, or a file of this repository, or a test of this crate), **Reasoned** (an argument, not a measurement or a proof checked by a machine), or **Unverified**.

## 1. What is fixed here

Fixed by this file: a leaf's public values as the fold reads them (section 3), keys as field elements (4), the hash family and its hash `H` (5), the accumulator (6), the fold's public values (7), the checks the fold circuit makes (8), the checks a verifier makes (9), the order of the folds and the free inputs of each (10), the command that gives these values (11), and the vectors (12).

The family is **BLAKE3** (section 5). Every function here that hashes still takes the family as a parameter (the trait `Family`), so that the tests run each structural check over a stand-in as well and a model of the fold can take the hash as a parameter; the crate's family is `family::FIXED`, BLAKE3. Not fixed here: the fold circuit's setup and its key (the fold root), which are made from the circuit (section 14).

The fold circuit is ZisK's recurser at the pinned commit, unmodified, with two templates of ours (`NormalizePublics` and `AggregatePublics`) and its toml, which are the extension points the recurser offers (Verified, in source: `recurser/templates/aggregator.circom.tera`, which takes both in at lines 22 and 42 and calls them at 151-160 and 228-229). Those templates are written in a later change, against this file.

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
- In the circuit, `H` over the step's 68 elements is `LinearHash(68, 2, 1)` of `hash/blake3/linearhash.circom` (68 inputs, Merkle arity 2, which is the only one the template takes, one element each), called as the recurser's example calls it (`tests/circuit/step_blake3.circom`). Verified, by the check (section 13): `tests/circuit_check.sh`, with ZisK's circom 2.2.3, its witness helpers and its circom library from an install of the pinned release (`cargo-zisk 1.4.0-alpha [cpu] (64a1f16)`), gave the reference's step on all 13 of its inputs, on a CPU host, on 2026-12-05.

In the crate the family is the trait `Family` (`src/family.rs`): `linear_hash(&[u64]) -> [u64; 4]`. The fold uses it on inputs of exactly 68 elements (section 6). The structural tests run over BLAKE3 and over a stand-in that only the tests use (`tests/common/mod.rs`), so the structure of sections 6 to 10 does not rest on the hash.

### 5.1 What security is claimed, and what is not

- **Each level of the release's BLAKE3 key: 128 bits of proven classical soundness** in the Johnson-bound regime, the setup's own target. Unverified in this repository: computed from every level's parameters of the release's BLAKE3 key with a port of ZisK's own soundness solver, a measurement that is not part of this repository.
- **Against a quantum attacker, about 64 bits** (Reasoned: a quadratic speed-up of the search halves the query and grinding bits).
- **No NIST security category is claimed.**
- **`H`'s collision resistance** (Reasoned): the digest is four elements below `p`, about 2^256 values, so a generic collision search takes about 2^128 evaluations classically and about 2^85 with a quantum computer; the reduction below `p` maps fewer than 2^32 of the 2^64 values of a word onto others, which changes these figures by a negligible amount. Section 9's argument rests on it.
- **Not claimed: that soundness composes across the fold**, from the leaves through each fold to the folded proof, nor across the recursion's multi-instance challenge accumulation (its lattice size, 368: Unverified here). Neither is shown yet. Both are open (section 14), including any bits lost when the fold takes many leaves; they are cited here when the analysis exists.

## 6. The accumulator

For a window of blocks with hashes `h_1, ..., h_n` in chain order:

```
acc_0 = ACC_0 = (0, 0, 0, 0)
acc_i = H(acc_(i-1) ‖ s(h_i))        68 elements: the four of acc_(i-1), then the 64 slots of block i
```

`acc_n` is the window's accumulator. It binds the hashes, their order and their number, under the collision resistance of `H` (Reasoned). Verified, by the tests (`tests/acc.rs`, under BLAKE3 and the stand-in; `tests/family.rs` and `tests/vectors.rs` against section 5's definition): it is this chain of steps; a change of one bit in any byte of any leaf changes it (every byte of every leaf of an 8-leaf window, and the first and last byte of the first, middle and last leaves of a 600-leaf window); so do swapping two leaves, dropping one and adding one.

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

`free-inputs` and `outputs` read the window's block hashes, one a line, from standard input, and hash with BLAKE3; `family` prints `blake3`. The free inputs are printed comma-separated, as `cargo-zisk aggregate --free-inputs-a` takes them. Verified, by the tests (`tests/cli.rs`): the program as built prints `blake3` and the reference's BLAKE3 values, bad input is refused, and given the stand-in through the same code each command gives the stand-in's values.

## 12. The vectors

`vectors/acc-v1.json`, family `blake3`, holds:

- the positions of section 7, the free-input and step-input sizes, and `H`'s definition in words;
- the keys the vectors use: `rootC`, the root of the release's BLAKE3 final circuit (section 4), and `programVK`, a **test value**, the SHA-256 of the ASCII text `ostia-fold-acc-v1 programVK` (the guest's own program key under the BLAKE3 key is not taken yet, section 14; the accumulator does not depend on it);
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
| `tests/cli.rs`, `tests/vectors.rs`, `tests/pins.rs` | sections 11, 12; the ZisK crates are the pinned release, and the hash's crates are the ones ZisK's lock holds | every pull request |
| `tests/circuit.rs` via `tests/circuit_check.sh <ZisK bin>` | the circom `LinearHash(68, 2, 1)` of BLAKE3 gives the reference's step, on 13 inputs (every step of two windows, a fold's outputs, elements near `p`) | a CPU host with a ZisK install of the pinned release |
| `tests/real_fold.rs` | real folds made by the circuit: their outputs are the reference's, the check takes them and refuses a changed window, a leaf and a fold do not pass for each other | **pending for M2b**: needs the circuit, its setup and a GPU; ignored until then |

The library also builds for `wasm32-unknown-unknown`, which the sidecar's and the explorer's WebAssembly module need.

## 14. Open

- Unverified: the fold circuit itself (the two templates, the toml, the setup and the fold root). It is written against sections 7 and 8.
- Unverified: that a real fold made by that circuit has the outputs of section 7 (`tests/real_fold.rs`, at M2b).
- Unverified: the guest's program key under the BLAKE3 key (a program key carries its hash mode, `common/src/proof.rs:178-183`, so it differs from today's). It is taken by the ROM setup of the guest under that key; the vectors use a test value meanwhile (section 12).
- Open, as section 5.1 says: that soundness composes across the fold and across the recursion's multi-instance challenge accumulation, including any bits lost when the fold takes many leaves; the per-level figure of section 5.1, measured outside this repository.
- Unverified: whether whatever runs the folds for the builder can give a balanced tree's inner left leaves their free input (section 10); a chain needs nothing beyond its two operands.
