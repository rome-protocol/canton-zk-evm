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
  wrappers of `[u8; SIZE]` they are (`TypesExternal.lean`). The crate's ACVP and differential tests and the fuzz run below cover `verify` itself, libcrux's own proofs do not (see below).
- **`u64::saturating_mul`**, which Aeneas's library does not model, is modelled in `FunsExternal.lean` as Aeneas models `saturating_add`.
- **The models of the Rust standard library in Aeneas's Lean library** (`saturating_add`, `saturating_sub`, `div_ceil`, `split_at`,
  `TryFrom<&[u8]>` for arrays, the integer casts, `Option::ok_or`, `?`), the **translation** by Charon and Aeneas, and the **Lean kernel**.
  Charon reads the crate as its own pinned nightly rustc sees it, not as the node's or the guest's compiler does; the vector files below,
  replayed by the crate's tests, tie the two together. The width of `usize` is left open (32 or 64 bits); every theorem holds for both.
- **Cryptography.** Nothing here proves ML-DSA secure.
- **Not proven:** the adapters in the node (`node/src/evm.rs`) and the guest (`guest/crates/clients/reth/guest/src/mldsa.rs`) that call `run`: they are tied
  to the spec by replaying the vector files below, not by a proof. Also the settings parser (`src/config.rs`, feature `config`) and the tools in `src/bin/`.

`OstiaMldsa/axioms.txt` lists the axioms each theorem depends on: only Lean's three standard axioms (`propext`, `Classical.choice`,
`Quot.sound`); no `sorry` and no added axiom. The files a reviewer reads are `Spec.lean`, `TypesExternal.lean`, `FunsExternal.lean` and `Statements.lean`.
`Statements.lean` restates the five theorems above in full, with fully qualified names, as `example : ∀ …, … := @ostia_mldsa.run_correct` and so on: it builds
only if each theorem in `Proofs.lean` has exactly that type, so a weakened statement (an added hypothesis, a narrower argument, a changed conclusion) fails
the build instead of passing with an unchanged axiom list (the axiom list records names and axioms, not statements). `Statements.lean` also holds the five
`#print axioms` lines, and `check.sh` compares the output of `lake env lean OstiaMldsa/Statements.lean` with `axioms.txt` (`formal/axioms-diff.sh`), so no unpinned
file prints the list. The proofs in `Proofs.lean` are checked by the kernel and need no reading, but a reviewer must read the statements, which are in `Statements.lean`
(and in this file, as above). That holds because `Statements.lean` imports `Proofs.lean`, and a global `instance`, `notation`, `macro` or similar in it would change how
the pinned statements are read (for example an `instance` that makes `≤` on `Nat` always true): `tests/static.sh` fails if any `formal/*/Proofs.lean` declares
`instance`, `notation`, `infix`, `infixl`, `infixr`, `prefix`, `postfix`, `syntax`, `macro`, `macro_rules`, `elab`, `elab_rules`, `axiom` or `export` (nor
`declare_syntax_cat`, `unif_hint` or `initialize`), contains `#eval`, `run_cmd`, `run_tac` or `skipKernelTC`, or imports anything but the target's own `Spec.lean`.
`@[step]`, `attribute [local step]` and `set_option … in` are allowed. The same test tries the check on a sample for each of these, and the axiom comparison on
changed lists. `Types.lean` and `Funs.lean` are the translation and are never edited by hand.
`OstiaMldsa/TRUSTED` holds the SHA-256 of `Spec.lean`, `TypesExternal.lean`, `FunsExternal.lean`, `Statements.lean` and `axioms.txt`; `tests/static.sh` checks it without any tool,
so a change to what a reviewer must read is a change to that file in the same diff. After the reviewer has read the change, update it with
`sha256sum formal/OstiaMldsa/{Spec.lean,TypesExternal.lean,FunsExternal.lean,Statements.lean,axioms.txt} > formal/OstiaMldsa/TRUSTED` (run from the repository root, with the paths in that order).

## What libcrux's own proofs cover for `verify`

Read on 2026-12-08, for `libcrux-ml-dsa` 0.0.12 (crate source and upstream commit `24330863b3d1d4179e4bcea8cef6bf6fa313057e`, the one in the crate's
`.cargo_vcs_info.json`, 2026-11 releases):

- The crate's README says: "The portable and AVX2 code for field arithmetic, NTT polynomial arithmetic, and serialization is formally verified using hax and F*."
- The hax annotations (`requires`, `ensures`, `opaque`, `fstar!`) in the crate's source are only in `arithmetic.rs`, `polynomial.rs`, `constants.rs`, `hash_functions.rs` (all
  `opaque`) and in `simd/` (`traits`, `portable/`, `avx2/`: arithmetic, NTT and inverse NTT, sampling, the encodings of commitment, error, gamma1, t0, t1). None are in
  `ml_dsa_generic.rs` (where `verify` and `verify_internal` are), `ml_dsa_44.rs`, `ml_dsa_65.rs`, `encoding/` (`signature`, `verification_key`), `matrix.rs` or `ntt.rs`;
  `sample.rs` has one, a `hax_lib::loop_invariant!` in `inside_out_shuffle` (line 448), a function of the challenge sampling.
- Upstream, `libcrux-ml-dsa/proofs/fstar/extraction/Makefile` lists `VERIFIED_MODULES`: `Simd.Portable.*` and `Simd.Avx2.*` (the modules above), `Simd.Traits*`,
  `Constants`, `Types`, `Arithmetic`, `Polynomial`. Every other extracted module is in `ADMIT_MODULES`: F* is told to admit it, so it is lax-checked (read and
  type-checked, its proof obligations admitted), not proven. Even `Polynomial` admits `barrett_reduce` (`src/polynomial.rs:28`, `hax_lib::fstar!("admit ()")`).
- CI there (`mldsa-hax.yml` at that commit) extracts the code, and its only checking job, `lax`, runs `./hax.sh prove --admit` (`OTHERFLAGS=--admit_smt_queries true`),
  which admits every proof obligation, those of the `VERIFIED_MODULES` too. The job `prove` that would run `./hax.sh prove` in full is commented out.

So **panic freedom of `verify` on arbitrary bytes is not covered by libcrux's proofs.** The functions that read the attacker's bytes and decide the control flow
(the key and signature deserialization with the hint decoding, `verify_internal`, the challenge and matrix sampling) are outside the verified modules, and the
modules listed as verified are, where proven, proven under preconditions that those callers have to meet, and upstream CI only lax-checks them (above). What covers `verify` for us is the crate's ACVP and differential tests
(`guest/mldsa/tests/`) and the fuzz run below. The Lean proof here treats `verify` as an unspecified function that returns, which is exactly what the fuzz run tests.

## Fuzzing `verify`

`guest/mldsa/fuzz/` is a cargo-fuzz (libFuzzer) target, `verify`: the first byte picks ML-DSA-44 (0x12) or ML-DSA-65 (0x13), then key, signature and message of any
bytes (a short key or signature is zero-padded, so every input reaches libcrux's `verify`). It runs `ostia_mldsa::run` and requires no panic, the gas the crate
computes, an answer of word 0 or 1, and out of gas one gas short. It is built with debug assertions and overflow checks on, which the deployed builds do not have: a
finding there that only overflows would be a note, not a panic of the precompile.

```
cargo install cargo-fuzz --locked --version 0.13.2
cd guest/mldsa
fuzz/seed.sh /tmp/corpus            # the 46 vectors of vectors/mldsa.json as seeds (needs jq and xxd)
LIBCRUX_DISABLE_SIMD128=1 LIBCRUX_DISABLE_SIMD256=1 cargo +nightly-2026-11-25 fuzz run verify --debug-assertions /tmp/corpus -- -max_total_time=1200 -max_len=16384
```

Record of the runs (2026-12-08, on a 16-core Linux build machine, Rust `nightly-2026-11-25`, cargo-fuzz 0.13.2, libfuzzer-sys 0.4.13, libcrux 0.0.12 with the same
`libcrux-*` versions and checksums as `guest/mldsa/Cargo.lock`, the target at commit `9c93e6c`, 46 seeds, `-max_len=16384`):

- Run 1: one worker, 1,201 s, 2,108,655 executions (1,755 per second), 340 units added to the corpus, peak 445 MB. No crash, no timeout, no out-of-memory.
- Run 2: eight workers (`-jobs=8 -workers=8`) from the corpus of run 1, 1,201 s each, 22,562,791 executions in all, the corpus at 721 files. No crash, no timeout, no out-of-memory, no panic or error in any of the eight logs.

This is evidence, not a proof: it shows that these inputs, and the mutations libFuzzer found from the valid vectors, do not panic `verify`.

## Vectors

`OstiaMldsa/Vectors.lean` takes every expected value from `Spec.lean`:

- `check` reads `guest/mldsa/vectors/mldsa.json` (the 46 vectors the node and the guest replay) and checks each entry's gas against the
  spec, that its answer is word 0 or word 1, and that it is word 0 when the input is shorter than the fixed part.
- `edges` writes `guest/mldsa/vectors/mldsa-edges.json`: the gas at edge lengths (0, around the fixed part and a word, up to `u64::MAX`)
  under the live settings, all-zero settings and settings next to `u64::MAX`, at `0x00`, `0x11`, `0x12`, `0x13`, `0x14` and `0xff`; and
  `run` at those addresses and settings with gas limits one short, exact and `u64::MAX`. `guest/mldsa/tests/edges.rs` replays it with `cargo test`.

Three builds replay these files, each with a test that fails if the build disagrees with the spec:

- the crate (`guest/mldsa/tests/edges.rs`), through `gas` and `run`;
- the node (`node/src/evm.rs`, tests `every_edge_run_row_is_served_as_the_spec_says` and `every_edge_gas_row_is_charged_as_the_spec_says`), through the
  provider the node's EVM holds, with the row's settings: gas spent, word, out of gas (all the gas spent), and that the addresses the rows call unknown
  (`0x00`, `0x11`, `0x14`, `0xff`) are the stock set's;
- the guest (`guest/crates/clients/reth/guest/src/mldsa.rs`, the same two test names), through the call the precompile makes, and through the factory's EVM
  for the unknown addresses.

The `gas` rows are replayed through the adapters for the 78 rows whose input (at most 1 MiB of zeros) fits in memory: exactly the spec's gas passes and one
less is out of gas. The other 156 rows are not replayed through the adapters: 132 are at unknown addresses (the adapters never charge those; the unknown-address
test above covers them) and 24 have inputs over 1 MiB (lengths up to `u64::MAX`); the crate checks all of them on `gas` itself.
`vectors/mldsa.json` and `vectors/mldsa-edges.json` are each pinned by SHA-256 in `PINS` (`MLDSA_VECTORS_SHA256`, `MLDSA_EDGES_SHA256`); `tests/static.sh`,
the node and guest workflows and the guest's test check them, so no test replays a file that is not the pinned one.

## How to check it

`formal/check.sh` (Linux x86_64, with curl, zstd, git and rustup) does it all; CI runs it (`.github/workflows/formal.yml`). The workflow's job `proof`
runs on every pull request and every push to main, and decides inside it whether the change touches `formal/`, `guest/mldsa/`, `PINS` or the workflow:
if not, the job passes without running the proof, so it can be a required check. The script:

1. installs the tools pinned in `PINS` (`FORMAL_*`), each checked by its SHA-256 or commit: Lean 4.36.0, the Aeneas release
   `nightly-2026.12.07-7d2dc39` (Aeneas `7d2dc39`, bundling Charon 0.1.336 `e24d723`), and the Rust `nightly-2026-11-25` Charon runs on;
2. checks that `guest/mldsa/src/lib.rs` is the file in `OstiaMldsa/SOURCE`;
3. translates the crate again (`formal/extract.sh`) and requires `Types.lean` and `Funs.lean` byte for byte, and requires that the
   externals Aeneas asks for are exactly the ones the two external files model;
4. fetches Mathlib's build cache (the Mathlib commit is the one Aeneas's Lean library pins, in `lake-manifest.json`) and runs `lake build`;
5. requires the output of `OstiaMldsa/Statements.lean` (the `#print axioms` of every top theorem) to be `OstiaMldsa/axioms.txt`;
6. runs `Vectors.lean check` and writes the edges file again, which must be the committed one.

`tests/static.sh` checks the pins and `OstiaMldsa/SOURCE` without any tool, so a change to `src/lib.rs` fails the light CI too. After a
change to `src/lib.rs`: run `formal/extract.sh <aeneas bundle>`, fix the proofs, update `SOURCE`.

Measured on a 16-core Linux machine: the translation takes about 7 s and `lake build` of the proofs about 30 s once
Mathlib's cache is in place. A whole `check.sh` run in a fresh checkout took about 2.5 minutes with Mathlib's cache already downloaded
(a first download of the cache took about 100 s more). The tools take about 3.7 GB and `formal/.lake` about 8 GB, nearly all Mathlib.

## Mirror of the tools

`formal/check.sh` downloads two archives from GitHub releases, each checked by the SHA-256 in `PINS`: Lean (`FORMAL_LEAN_LINUX_AMD64_SHA256`) and the Aeneas bundle
(`FORMAL_AENEAS_LINUX_AMD64_SHA256`: `aeneas`, `charon`, `charon-driver` and `rust-toolchain`). The Aeneas release is a pre-release ("nightly"), and a release that is
deleted or replaced would stop the proof. **No mirror is set up yet:** `formal.yml` sets no `FORMAL_MIRROR`, and the proof downloads from the two upstream URLs below.

`FORMAL_MIRROR` is an optional base URL. When it is set, `formal/check.sh` fetches `${FORMAL_MIRROR%/}/<upstream file name>` first, drops a file that is not the
pinned one (or is missing) and falls back to GitHub, so a mirror needs no trust and cannot stop the proof. To set one up, put the two files below, byte for byte
and under their upstream file names, below one base URL (for example as the assets of a release of this repository: an asset name cannot hold a `/`, so only the
file name is kept), check each against the SHA-256 in `PINS`, and set `FORMAL_MIRROR` on the proof step of `formal.yml` to that base URL:

| File | Upstream URL | Bytes | SHA-256 |
|---|---|---|---|
| `aeneas-linux-x86_64.tar.gz` | `https://github.com/AeneasVerif/aeneas/releases/download/nightly-2026.12.07-7d2dc39/aeneas-linux-x86_64.tar.gz` | 160,180,986 | `29b36e7105413024152b041050c3d9e5e0e6059ff0ca617513bca770c394e36f` |
| `lean-4.36.0-linux.tar.zst` | `https://github.com/leanprover/lean4/releases/download/v4.36.0/lean-4.36.0-linux.tar.zst` | 607,649,028 | `2b7ab1ed8b92d2e6abfaf41344823b510064dbc9c0260cac73eb496ab2dea6eb` |

A change of `FORMAL_AENEAS_RELEASE` or `FORMAL_LEAN_VERSION` needs the new files at the mirror (an old file there falls back to GitHub safely). The Rust nightly
Charon runs on (`FORMAL_CHARON_RUST_TOOLCHAIN`, from rust-lang's servers) and Mathlib's build cache (`lake exe cache get`) are not mirrored.

## Size

Against 95 lines of Rust code in `src/lib.rs` (comments, blank lines and unit tests left out): spec 69 lines (`Spec.lean`), trusted models 67 (`TypesExternal.lean`,
`FunsExternal.lean`), trusted statements 33 (`Statements.lean`, the statements and the `#print axioms` lines), proofs 404 (`Proofs.lean`), vector tool 113 (`Vectors.lean`), scripts 80. The translation (`Types.lean`,
`Funs.lean`) is 398 lines, made by the tools.
