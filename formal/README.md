# formal

Machine-checked proofs, in [Lean 4](https://lean-lang.org), about Rust code of this repository, for every input. Rust stays the language
the code is written in; the proofs are about that code as it is, translated by [Charon](https://github.com/AeneasVerif/charon) and
[Aeneas](https://github.com/AeneasVerif/aeneas). No line of the Rust is changed for them.

## What is proven: the ML-DSA precompile core

The crate `guest/mldsa` (`ostia-mldsa` 0.1.0, tag `ostia-mldsa-v0.1.0`), whose `src/lib.rs` (SHA-256 in `OstiaMldsa/SOURCE`,
the same file at the tag and at commit `f0e9185`) the node and the guest both call for the precompiles at `0x12` and `0x13`.
`OstiaMldsa/Spec.lean` states the property in plain definitions over unbounded natural numbers; `OstiaMldsa/Proofs.lean` proves it.
`f ⦃ r => P r ⦄` means `f` returns `ok r` (no panic, no overflow, no index out of bounds, no failed unwrap) and `P r` holds.

```lean
theorem run_correct (addr : Std.U8) (s : Settings) (input : Slice Std.U8) (gasLimit : Std.U64) :
    run addr s input gasLimit ⦃ r => Spec.Run addr s input gasLimit r ⦄
theorem run_returns (addr : Std.U8) (s : Settings) (input : Slice Std.U8) (gasLimit : Std.U64) :
    ∃ r, run addr s input gasLimit = ok r ∧ Spec.Run addr s input gasLimit r
theorem gas_correct (addr : Std.U8) (s : Settings) (n : Std.Usize) :
    gas addr s n ⦃ g => g.val = Spec.gas addr.val s n.val ⦄
theorem gas_monotone (addr : Nat) (s : Settings) {n n' : Nat} (h : n ≤ n') :
    Spec.gas addr s n ≤ Spec.gas addr s n'
theorem active_correct (s : Option Settings) (t : Std.U64) :
    active s t ⦃ b => (b = true ↔ Spec.Active s t) ⦄
```

In words, for every address byte, every four settings values, every input of any length and every gas limit:

1. **Never fails.** `run`, `gas` and `active` always return (and so do `sizes`, `parse` and `verify`, which `run` calls).
2. **Only two addresses.** Any address other than `0x12` and `0x13` gives `Err(UnknownAddress)`, and its gas is `u64::MAX`.
3. **Gas.** At `0x12` and `0x13` the gas is `min(u64::MAX, base + per_word * ceil(max(0, len - fixed) / 32))`, computed over unbounded
   numbers, with `base` = `base44` or `base65` and `fixed` = 3,732 or 5,261. So the saturating arithmetic never wraps, the gas never
   falls as the input grows (`gas_monotone`), and it does not depend on the input bytes.
4. **Charge first.** A gas limit below the gas gives `Err(OutOfGas)`, whatever ML-DSA.Verify would say.
5. **Exact answer.** Otherwise `Ok((g, out))` with `g` exactly the gas, `out` word 0 or word 1, and `out` word 1 exactly when the input
   holds at least the fixed part and libcrux's ML-DSA-44 (at `0x12`) or ML-DSA-65 (at `0x13`) `verify`, with the empty context, accepts
   `key = input[0, pk)`, `signature = input[pk, pk + sig)`, `message = the rest` (`Spec.Accepts`).
6. **Activation.** `active(s, t)` is true exactly when there are settings and `t ≥ s.time`.

## What is trusted, and what is not proven

- **libcrux-ml-dsa 0.0.12.** `verify` is not proven: `FunsExternal.lean` models `ml_dsa_44::verify` and `ml_dsa_65::verify` as two
  unspecified functions of their four inputs (`Libcrux.verify44`, `Libcrux.verify65`). That says they return for every input and depend
  only on their inputs; nothing about what they compute is assumed. The key and signature types and their `new` are modelled as the
  wrappers of `[u8; SIZE]` they are (`TypesExternal.lean`). The crate's ACVP and differential tests cover `verify` itself.
- **`u64::saturating_mul`**, which Aeneas's library does not model, is modelled in `FunsExternal.lean` as Aeneas models `saturating_add`.
- **The models of the Rust standard library in Aeneas's Lean library** (`saturating_add`, `saturating_sub`, `div_ceil`, `split_at`,
  `TryFrom<&[u8]>` for arrays, the integer casts, `Option::ok_or`, `?`), the **translation** by Charon and Aeneas, and the **Lean kernel**.
  Charon reads the crate as its own pinned nightly rustc sees it, not as the node's or the guest's compiler does; the vector files below,
  replayed by the crate's tests, tie the two together. The width of `usize` is left open (32 or 64 bits); every theorem holds for both.
- **Cryptography.** Nothing here proves ML-DSA secure.
- **Not covered yet:** the adapters in the node (`node/`) and the guest that call `run` (they replay the vectors), the settings parser
  (`src/config.rs`, feature `config`), and the tools in `src/bin/`.

`OstiaMldsa/axioms.txt` lists the axioms each theorem depends on: only Lean's three standard axioms (`propext`, `Classical.choice`,
`Quot.sound`); no `sorry` and no added axiom. The files a reviewer reads are `Spec.lean`, `TypesExternal.lean` and `FunsExternal.lean`;
`Proofs.lean` is checked by the kernel. `Types.lean` and `Funs.lean` are the translation and are never edited by hand.

## Vectors

`OstiaMldsa/Vectors.lean` takes every expected value from `Spec.lean`:

- `check` reads `guest/mldsa/vectors/mldsa.json` (the 46 vectors the node and the guest replay) and checks each entry's gas against the
  spec, that its answer is word 0 or word 1, and that it is word 0 when the input is shorter than the fixed part.
- `edges` writes `guest/mldsa/vectors/mldsa-edges.json`: the gas at edge lengths (0, around the fixed part and a word, up to `u64::MAX`)
  under the live settings, all-zero settings and settings next to `u64::MAX`, at `0x00`, `0x11`, `0x12`, `0x13`, `0x14` and `0xff`; and
  `run` at those addresses and settings with gas limits one short, exact and `u64::MAX`. `guest/mldsa/tests/edges.rs` replays it with `cargo test`.

## How to check it

`formal/check.sh` (Linux x86_64, with curl, zstd, git and rustup) does it all; CI runs it (`.github/workflows/formal.yml`):

1. installs the tools pinned in `PINS` (`FORMAL_*`), each checked by its SHA-256 or commit: Lean 4.36.0, the Aeneas release
   `nightly-2026.12.07-7d2dc39` (Aeneas `7d2dc39`, bundling Charon 0.1.336 `e24d723`), and the Rust `nightly-2026-11-25` Charon runs on;
2. checks that `guest/mldsa/src/lib.rs` is the file in `OstiaMldsa/SOURCE`;
3. translates the crate again (`formal/extract.sh`) and requires `Types.lean` and `Funs.lean` byte for byte, and requires that the
   externals Aeneas asks for are exactly the ones the two external files model;
4. fetches Mathlib's build cache (the Mathlib commit is the one Aeneas's Lean library pins, in `lake-manifest.json`) and runs `lake build`;
5. requires `#print axioms` of every theorem to be `OstiaMldsa/axioms.txt`;
6. runs `Vectors.lean check` and writes the edges file again, which must be the committed one.

`tests/static.sh` checks the pins and `OstiaMldsa/SOURCE` without any tool, so a change to `src/lib.rs` fails the light CI too. After a
change to `src/lib.rs`: run `formal/extract.sh <aeneas bundle>`, fix the proofs, update `SOURCE`.

Measured on a 16-core Linux machine: the translation takes about 7 s and `lake build` of the proofs about 30 s once
Mathlib's cache is in place. A whole `check.sh` run in a fresh checkout took about 2.5 minutes with Mathlib's cache already downloaded
(a first download of the cache took about 100 s more). The tools take about 3.7 GB and `formal/.lake` about 8 GB, nearly all Mathlib.

## Size

Against 95 lines of Rust code in `src/lib.rs` (comments, blank lines and unit tests left out): spec 69 lines (`Spec.lean`), trusted models 67 (`TypesExternal.lean`,
`FunsExternal.lean`), proofs 404 (`Proofs.lean`), vector tool 113 (`Vectors.lean`), scripts 73. The translation (`Types.lean`,
`Funs.lean`) is 398 lines, made by the tools.
