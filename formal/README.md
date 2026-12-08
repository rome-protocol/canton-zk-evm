# formal

Machine-checked proofs, in [Lean 4](https://lean-lang.org), about Rust code of this repository, for every input. Rust stays the language
the code is written in; the proofs are about that code as it is, translated by [Charon](https://github.com/AeneasVerif/charon) and
[Aeneas](https://github.com/AeneasVerif/aeneas). The ML-DSA proof changed no line of the Rust. The sidecar proof needed the choice of a key
moved into a file of its own first (`sidecar/src/select.rs`), with the same behaviour (`sidecar/tests/select_equiv.rs` checks that).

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

## What is proven: the sidecar's choice of a key

`sidecar/src/select.rs` (SHA-256 in `OstiaSelect/SOURCE`) holds, as pure functions with no input or output, every decision by which the
sidecar pins a proof to a listed key and a key to a range of blocks: whether a key list is acceptable (`check_keys`, which
`Config::with_keys` runs), which listed key a proof's program key and root take (`pinned` for a STARK and `select_fold` for a window of
blocks under a fold), whether that key belongs to the block (`range_check`, which `verify` and `verify3` run once the block's number is
known), and what a proof's first public value makes of it (`leaf_gate` and `fold_gate`, which `check_leaf` and `check_fold` run). The
file uses `core` only, so Charon reads it as a crate of its own (`formal/select-crate`, whose one line of code is `#[path]` to that file).
`OstiaSelect/Spec.lean` states what each must do, over unbounded natural numbers; `OstiaSelect/Proofs.lean` proves it for every input.

The code is proven to equal the spec, and returns for every input (no panic, no overflow, no index out of bounds):

```lean
theorem check_keys_spec (keys : Slice select.Key) :
    select.check_keys keys ⦃ r => r = core.result.Result.Ok () ↔ Spec.Valid keys.val ⦄
theorem pinned_spec (keys : Slice select.Key) (c : select.Class) (vk root : Array Std.U8 32#usize) :
    select.pinned keys c vk root ⦃ r => r.map (·.val) = Spec.pinned keys.val c vk.val root.val ⦄
theorem covered_by_spec (keys : Slice select.Key) (c : select.Class) (n : Std.U64) :
    select.covered_by keys c n ⦃ b => b = Spec.coveredBy keys.val c n.val ⦄
theorem range_check_spec (keys : Slice select.Key) (key : select.Key) (other : select.Class) (n : Std.U64) :
    select.range_check keys key other n ⦃ r => r = Spec.rangeCheck keys.val key other n.val ⦄
theorem select_fold_spec (keys : Slice select.Key) (fr vk root : Array Std.U8 32#usize) (first last : Std.U64) :
    select.select_fold keys fr vk root first last ⦃ r =>
      mapNat r = Spec.selectFold keys.val fr.val vk.val root.val first.val last.val ⦄
theorem leaf_gate_spec (compressed familyOk : Bool) (first : Option Std.U64) (flag : Std.U64) :
    select.leaf_gate compressed familyOk first flag ⦃ r => r = Spec.leafGate compressed familyOk first flag.val ⦄
theorem fold_gate_spec (compressed familyOk : Bool) (first : Option Std.U64) (flag : Std.U64) :
    select.fold_gate compressed familyOk first flag ⦃ r => r = Spec.foldGate compressed familyOk first flag.val ⦄
```

What the spec makes of a list the sidecar accepted (`Spec.Valid`), in theorems about the spec:

```lean
theorem pinned_accepts {ks : List select.Key} (hv : Spec.Valid ks) (c : select.Class) (hc : c = .Plonk ∨ c = .Stark)
    (vk root : List Std.U8) (n : Nat) :
    (∀ i, Spec.pinned ks c vk root = some i → ∀ k, ks[i]? = some k →
      (Spec.covers k n = true ↔ Spec.AcceptedAt ks c vk root n i)) ∧
    (∀ i, Spec.AcceptedAt ks c vk root n i → Spec.pinned ks c vk root = some i)
theorem plonk_stark_disjoint {ks : List select.Key} (hv : Spec.Valid ks) (n : Nat)
    {p s : select.Key} (hp : p ∈ ks) (hs : s ∈ ks) (hpp : Spec.isPlonk p = true) (hss : Spec.isStark s = true) :
    ¬ (Spec.covers p n = true ∧ Spec.covers s n = true)
theorem leaf_disjoint {ks : List select.Key} (hv : Spec.Valid ks) (hr : Spec.Ranged true ks) (n : Nat)
    {a b : select.Key} (ha : a ∈ ks) (hb : b ∈ ks) (hab : ¬ a = b)
    (hla : Spec.isLeaf a = true) (hlb : Spec.isLeaf b = true) :
    ¬ (Spec.covers a n = true ∧ Spec.covers b n = true)
theorem select_fold_accepts {ks : List select.Key} (hv : Spec.Valid ks) (fr vk root : List Std.U8) (first last : Nat) :
    (∀ i, Spec.selectFold ks fr vk root first last = .Ok i → Spec.FoldAcceptedAt ks fr vk root first last i) ∧
    (∀ i, Spec.FoldAcceptedAt ks fr vk root first last i → Spec.selectFold ks fr vk root first last = .Ok i) ∧
    (Spec.selectFold ks fr vk root first last = .Err .NoKey ↔
      ∀ k ∈ ks, ¬ (Spec.takesFold k fr vk root = true ∧ Spec.covers k first = true))
theorem fold_window_inside {ks : List select.Key} (hv : Spec.Valid ks) {fr vk root : List Std.U8} {first last i : Nat}
    (h : Spec.FoldAcceptedAt ks fr vk root first last i) (m : Nat) (hm1 : first ≤ m) (hm2 : m ≤ last) :
    ∃ k s, ks[i]? = some k ∧ Spec.covers k m = true ∧ s ∈ ks ∧ Spec.isStark s = true ∧ Spec.carries s vk root = true ∧
      Spec.covers s m = true
theorem gates_exclusive (compressed familyOk : Bool) (first : Option Std.U64) (flag : Nat) (hflag : flag ≠ 0) :
    (Spec.leafGate compressed familyOk first flag = .Go → Spec.foldGate compressed familyOk first flag = .WrongKind) ∧
    (Spec.foldGate compressed familyOk first flag = .Go → Spec.leafGate compressed familyOk first flag = .WrongKind)
```

In words:

1. **Which lists are accepted.** `Config::with_keys` accepts a list exactly when it has 1 to 8 entries; a STARK or fold entry names
   ZisK 1.4.0; no two entries have the same program key and kind (a fold's kind includes its fold root); a list that mixes the PLONK
   and STARK kinds, or has a fold entry, gives every entry a range; among the leaf entries, and among the fold entries, no two ranges
   overlap when any entry of the group has a range (a group where none has one is one leaf kind, each entry valid for every block); and
   every fold entry's range lies inside the range of a STARK entry with the same program key and root (`Spec.Valid`, one named
   condition for each).
2. **Only the key of its kind and pins.** A proof is accepted under a listed key of its own kind that carries its program key and
   root, and only under that key: that key is the first listed one that carries them, and in an accepted list it is the only one
   (`pinned_accepts`, `select_fold_accepts`). The choice does not depend on the order of the list.
3. **Only for blocks in its range.** The key must also cover the block (`range_check`); a block outside every range of the proof's
   kind is refused under every key.
4. **No wrong kind in a range.** A PLONK proof is never accepted for a block in a STARK range, and a STARK proof never for a block in
   a PLONK range, because the two kinds' ranges never share a block (`plonk_stark_disjoint`); two leaf entries never cover the same
   block when any has a range (`leaf_disjoint`). A fold is not accepted as a block's proof and a block's proof is not accepted as a
   fold: what passes one gate is the wrong kind at the other (`gates_exclusive`, with the leaf flag different from the fold flag 0,
   which `sidecar/src/stark.rs` asserts at compile time).
5. **A window is wholly inside one range.** A window of blocks a fold key takes lies wholly in that key's range and in the range of a
   STARK entry with the same program key and root (`fold_window_inside`).
6. **Total and deterministic.** Every function returns for every input, and its answer is fixed by the spec: the first place that fits,
   or none.

What is **not** required by the code, found by the proof and left as it is (nothing here lets a proof be accepted that should not be):

- **A gap between ranges is accepted.** A list such as `plonk ..5, stark 10..` is accepted, and the blocks 5 to 9 are then refused under
  every key (fail closed: a chain with such a list would stall on those blocks, not accept a wrong proof). The sidecar does not check
  that the ranges join up. A program switch at block N lists `..N` and `N..`, as the recipe does.
- **An empty range is accepted.** `with_keys` accepts an entry whose range is empty (`7..7`, or `12..3`); it covers no block and is never
  chosen. `Key::parse`, which reads the sidecar's command line, refuses an empty range; only code that builds keys directly meets it.
- **Several keys valid for every block are accepted.** When no leaf entry has a range, any number of leaf entries up to 8 may be listed,
  each valid for every block, and a proof is then accepted under the one whose pins it carries. That is the start-up list of a chain
  that has not yet switched.

## What is not proven in the sidecar

- The STARK and fold checks themselves (`zisk-verifier`), and the PLONK check: the sidecar calls them and takes their answer.
- The PLONK pin loop of `proven_block` (it interleaves the check of each release with the pins) and the layout of the public values
  (`committed_hash`); they stay in `sidecar/src/lib.rs`. `range_check` is proven for PLONK keys too.
- Detection of a wrapped proof (`stark::is_wrapped`), which reads bytes and text.
- That the Rust compiler the sidecar is built with behaves as the pinned one Charon reads, as for the ML-DSA core.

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

The sidecar proof trusts `OstiaSelect/FunsExternal.lean`, which models two functions of the Rust standard library that the derived
`PartialEq` and `Debug` of `Key` call for its `Option<u64>` field and that Aeneas's library does not model (no decision of `select.rs`
calls either). `Types.lean` and `Funs.lean` of each target are the translation and are never edited by hand.

## How the statements are checked

A reviewer reads the statements and what they use, never the proofs. What a reviewer reads is pinned:

- `OstiaMldsa/Challenge.lean` and `OstiaSelect/Challenge.lean` state the theorems above (5 and 13), each under the name it has in its
  `Proofs.lean`, with `sorry` as the proof, and `OstiaSelect/Challenge.lean` defines `mapNat`, which `select_fold_spec` uses. Each imports
  only its `Spec.lean` (which imports the translation and the models), so nothing of a `Proofs.lean` is loaded while a statement is read.
  `Challenge.lean` imports the two.
- `formal/TRUSTED` holds the SHA-256 of those files and of the rest of what decides the verdict or tests the checker:
  - the toolchain and the Lake configuration: `lean-toolchain`, `lakefile.toml`, `lake-manifest.json`, `comparator.json`, `Challenge.lean`;
  - the list of the files of `formal/` (`FILES`, below) and the scripts and the workflow that decide the verdict and test the checker:
    `guard.sh`, `check.sh`, `translate.sh`, `extract.sh`, `tests/guard.sh`, `tests/attacks.sh`, `tests/sandbox.sh` and `.github/workflows/formal.yml`;
  - what the translation is made from and by: `TRANSLATOR` (the translator's pins: the Aeneas release, the SHA-256 of its bundle, the Charon commit and the
    Rust nightly Charon runs on), the select crate's `Cargo.toml`, `Cargo.lock` and `src/lib.rs` (the file that points at `sidecar/src/select.rs`),
    and `guest/mldsa/Cargo.lock` (the packages `guest/mldsa` is translated with, by version and checksum);
  - everything under `tests/attacks/` (the samples and the fixtures of the three tests);
  - each `Spec.lean` and the models (`OstiaMldsa/TypesExternal.lean`, `OstiaMldsa/FunsExternal.lean`, `OstiaSelect/FunsExternal.lean`).

  `tests/static.sh` and `check.sh` check it without any Lean tool, so a change to any of them is a change to `TRUSTED` in the same diff.
  What is **not** pinned is what the proofs and the vectors are made of: `Proofs.lean`, `Solution.lean`, `Vectors.lean`, the `SOURCE` files
  (checked against the Rust instead), `Types.lean` and `Funs.lean` (the translation: checked byte for byte against a fresh translation, made in a
  sandbox, before anything is built, and checked to name the proved file in every `Source:` comment, below), `guest/mldsa/Cargo.toml` (kept
  to the pinned `Cargo.lock` by `--locked`, and to the proved file by the `Source:` comments), this file and `tests/static.sh`. A pull request runs the scripts it carries, so the pin does not stop a change to them: it
  makes the change visible in `TRUSTED`, where the reviewer reads it. After reading the change, update the list and then `TRUSTED` with
  `git ls-files formal | LC_ALL=C sort > formal/FILES` and
  `sha256sum $(sed 's/^[0-9a-f]*  //' formal/TRUSTED) > formal/TRUSTED.new && mv formal/TRUSTED.new formal/TRUSTED` (from the repository root;
  `tests/static.sh` requires the list and its order). `tests/static.sh` also requires `comparator.json` to name exactly the theorems the
  two challenge files state and to permit only the three axioms below, and the challenge files to import only their `Spec.lean`.
- `formal/FILES` is the allowlist of the files in `formal/`: exactly what git tracks there. `formal/guard.sh` checks it before the first Lake
  call, because Lake builds what it finds in `formal/`, and two kinds of file change the verdict without changing a pinned file:
  a **`lakefile.lean`** (when both are present Lake reads it in place of the pinned `lakefile.toml`, so it can point `lean_lib Challenge` at
  statements of its own, and Lake runs it, also under `lake exe cache get`, outside the sandbox), and **build output under `.lake`**
  (committed with `git add -f`: Lake takes an `.olean` as built when its `.trace` and `.hash` files match, so a `Challenge.olean` with
  weaker statements is used and `Challenge.lean` is never built). `guard.sh` refuses a tracked file that is not in `FILES`, a listed file that is
  not tracked, a `lakefile.lean`, anything under a `.lake` directory, a symbolic link and a submodule; in the state `check.sh` requires (`clean`)
  it also refuses any file, directory or link present in `formal/` that git does not track, and any `formal/.lake` (a fresh checkout has none; run
  `FORMAL_CLEAN=1 formal/check.sh` again after an earlier run, which removes `formal/.lake` and `formal/select-crate/target` first).
  `guard.sh` also refuses, in both modes:
  - a **`.cargo/config.toml`** (or `.cargo/config`) in `guest/mldsa`, `guest`, `formal/select-crate`, `formal` or the repository root, the folders cargo reads
    it from when Charon runs it for either crate (it can name a rustc wrapper, a linker or a runner, or replace the registry);
  - a translation that names another file than the proved one: every `Source:` comment in `Types.lean` and `Funs.lean` of a target that is about the crate
    itself must name `src/lib.rs` (`OstiaMldsa`) or `src/../../../sidecar/src/select.rs` (`OstiaSelect`), and the others only the Rust standard library
    (`/rustc/library/...`) and `libcrux-ml-dsa` 0.0.12; each `SOURCE` file must name `guest/mldsa/src/lib.rs` or `sidecar/src/select.rs`. So a crate wrapper
    that points at a frozen copy of the file (or a `Cargo.toml` that names another library path or turns on a feature) shows in the comments, even where a
    translation was made again from it and `TRUSTED` with it.

  `tests/guard.sh` requires each way round it to be refused, by `guard.sh` and by both parts of `check.sh`, before anything is fetched
  (fixtures in `tests/attacks/repo/`), and requires a change of any file of the translation that `TRUSTED` pins to be refused as a changed trusted file.

The checker is `lake comparator`, part of the pinned Lean release (4.36.0, commit `611c117b`, `FORMAL_LEAN_VERSION`, `FORMAL_LEAN_COMMIT` and
the release's SHA-256 in `PINS`), which the Lean developers made to judge an untrusted proof against a trusted statement. With
`comparator.json` it:

1. builds `Challenge` in a sandbox (`bwrap`: the project read-only except `.lake`, no network, the home directory hidden), then
   `Solution` (`Solution.lean` imports both `Proofs.lean`) in a second one, and exports each with the release's `leanexport`, as plain
   kernel terms. Its own process never loads an `.olean` built from the project. In CI no `Proofs.lean` has been built when
   `Challenge` is, so none of its instances, notations, elaborators, attributes or code is in scope there;
2. for each of the 18 theorems, requires the constant in the solution to be a theorem with the challenge's name, universe parameters and
   type, compared as kernel terms (no elaboration), and every constant that type uses (the spec, the translation, Aeneas's library,
   Mathlib, down to the kernel's built-in constants) to be the same declaration in both exports, definitions included (so `mapNat` in
   `Proofs.lean` must be the one in `OstiaSelect/Challenge.lean`);
3. collects the axioms each theorem's proof uses, through every constant it depends on, and rejects any but `propext`,
   `Classical.choice` and `Quot.sound` (`sorry` is the axiom `sorryAx`);
4. replays the solution's export through Lean's kernel (`leanchecker`) and, with `--paranoid`, through the five other checkers the
   release bundles (`leanchecker-paranoid`, `lean4lean`, `nanoda`, `con-leche`, `con-ron`); each theorem and every declaration it depends
   on is checked again (lean4lean reports 5,925 declarations; con-leche and con-ron report 5,924, plus one inductive block they model in-process; Lean's
   two kernels print no count), and every checker must accept. So a declaration that entered the environment without the
   kernel's check is refused, and a bug in one kernel is not enough to pass.

So a `Proofs.lean` may declare instances, notations, elaborators or attributes, or run code while it builds: none of it changes the
statement a theorem is judged against, and what it builds reaches the checker only as an export. `formal/tests/attacks/` holds one
small stand-in for a `Proofs.lean` per way found in review to pass a statement that is not proven, and `formal/tests/attacks.sh` requires
`lake comparator` to reject each for its reason: an `instance` that makes `≤` on `Nat` always true; the same instance as a `def` added
by `run_meta`; an elaborator for `#print axioms` that prints nothing, with a `sorry`; an elaborator for `binrel%` that reads `a ≤ b` as
`a = a ∧ b = b`; a `notation3` that turns `≤` into `True`; a plain `sorry`; an added hypothesis; the theorem as an `axiom`; a sidecar
theorem stated as `True`; a declaration with the exact statement and the proof `True.intro`, added by code run while the file builds with the
kernel's check of declarations switched off (`debug.skipKernelTC`); a file that imports the translation instead of the spec and defines its own
`Spec.gas`; and an `@[implemented_by]` function with `native_decide`, used to prove `False`. Each is rejected (the statement does not match, the
axiom `sorryAx` or the one `native_decide` adds, a constant that is not the spec's, the kind of constant, or the kernels' refusal of the declaration).

What the verdict rests on: the pinned files above (which a reviewer reads), the translation (made again by the pinned tools and compared
byte for byte), `leanexport` and the kernels (all six must accept), the sandbox, and the order of `formal/check.sh proof`:

1. `guard.sh` requires `formal/` to hold the files of `FILES` and nothing else, no cargo configuration file, and translations that name the proved
   files, before any tool is installed or Lake is called;
2. `TRUSTED` and the `SOURCE` files are checked, then the pinned tools are installed;
3. both crates are translated again (`translate.sh`, below) and the committed `Types.lean` and `Funs.lean` of each target are required byte for byte, so the
   files the build of `Challenge` compiles are what the pinned tools make of the pinned Rust. Nothing has been built by Lake yet;
4. `lake exe cache get` fetches Mathlib's build cache (the one Lake call outside the sandbox, with no `.lake` and no `lakefile.lean` present);
5. `lake comparator` builds `Challenge`, then `Solution`, each in the sandbox: the verdict. Of the files built before it, none is outside `TRUSTED`
   except the translation of step 3 and Mathlib's cache; no `Proofs.lean` is built or loaded;
6. `tests/guard.sh`, `tests/attacks.sh` and `tests/sandbox.sh` test the guard, the checker and the translation's sandbox.

**What runs before the verdict, and where.** Charon runs `cargo` on `guest/mldsa` and `formal/select-crate`, and cargo runs the build scripts and procedural macros of
the crate and of its dependencies (`libcrux-macros` and the build scripts of the others), and reads `.cargo/config.toml`: code the repository controls, and the
dependencies' own. So `translate.sh` runs it only in a sandbox:

- outside the sandbox: `cargo fetch --locked` for each crate, which reads `Cargo.toml` and the pinned `Cargo.lock` and downloads the locked packages (by
  version and checksum) into a `CARGO_HOME` of its own, and runs no code of any package; the install of the pinned tools (Lean, the Aeneas bundle and the Rust
  nightly, each checked by SHA-256 or commit); the scripts of the repository that `TRUSTED` pins; `lake exe cache get` (Mathlib's pinned cache). A
  `.cargo/config.toml` in or above either crate is refused first, and `Cargo.lock` of both crates is pinned in `TRUSTED`.
- inside `bwrap` (`--unshare-all`, so no network; a new session; the sandbox dies with its parent): `formal/extract.sh`, which runs Charon, so cargo (offline, with the
  fetched packages), the build scripts and the macros, and then Aeneas. The whole filesystem is read-only in it (the repository, the pinned tools, `HOME`,
  `~/.cargo` and `~/.rustup`); only a fresh temporary folder (the target folder, the `CARGO_HOME` copy, `TMPDIR`) and the output folder are writable, and the
  environment is cleared except `PATH`, `HOME` and the variables the build needs.
- `extract.sh` writes only into the output folder, and `check.sh` compares what is there with the committed `Types.lean` and `Funs.lean` (regular files only) and copies nothing
  into `formal/`. So code that runs in the translation cannot change the repository, the tools (the `lake` of the pinned release), a `lakefile.lean` or the
  translation that is compared, and what it makes of the output is compared byte for byte.

`tests/sandbox.sh` puts a build script of that kind into `guest/mldsa` in a throwaway copy of the repository (the fixture `tests/attacks/repo/MldsaBuildScript.txt`): it
tries to write `formal/lakefile.lean`, `formal/Challenge.lean` and `guest/mldsa/src/lib.rs`, to replace a `lake` on `PATH`, to write `HOME`, `~/.cargo` and `~/.rustup`,
and to reach the network. The test requires the build script to have run, every attempt but the write to its own `OUT_DIR` to be refused, the repository, the tools and
`HOME` to be unchanged, and the translation to be the committed one.

The vectors run in a job of their own on another machine and give no verdict on the proofs: `check.sh vectors` runs `guard.sh`, checks `TRUSTED` and the `SOURCE` files,
and builds the two specs and the translation (outside `TRUSTED`) and runs `Vectors.lean`, none of it in a sandbox. That job catches only an honest mistake (a vector file
that no longer matches the spec); it is not a check against a change made on purpose, and it is not a verdict. Building a `Proofs.lean` runs its code, so a local
`lake build` should run only on proofs one trusts; CI builds them only in the sandbox. A tools folder that already exists (`FORMAL_TOOLS`) is used as it is: it was
checked when it was fetched, so a machine that keeps one between runs should keep it out of reach of the code of a pull request.

The two jobs are required checks by their names (`proof` and `vectors`). That is a setting of the repository, not something the files here can enforce: require them as checks
of GitHub Actions, and protect `.github/workflows/` and `formal/` with a review by their owners.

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

`OstiaSelect/Vectors.lean` writes `sidecar/vectors/select.json` from `Spec.lean`: 125 key lists (25 written by hand to break and to keep
each rule, at the top and bottom of the number line, with a gap, with an empty range, and at 8 and 9 entries, and every ordered pair
of ten keys) each with whether the spec accepts it; for the hand-written accepted lists, the place `pinned` takes for each class,
pins and block, with the verdict of `range_check` and whether a key of each class covers the block; the place `select_fold` takes for
windows of blocks, with no key and a switch crossed; and the answers of both gates. `sidecar/tests/select_vectors.rs` replays it with
`cargo test`, through `check_keys`, `Config::with_keys`, `pinned`, `covered_by`, `range_check`, `select_fold`, `leaf_gate` and
`fold_gate`. `sidecar/tests/select_equiv.rs` keeps the key-list rules, the choice of a key and the fold choice as they were written
before they moved into `select.rs`, and requires 600,000 generated lists and pins to give the same answers and the same refusal texts.

The ML-DSA files are replayed by three builds, each with a test that fails if the build disagrees with the spec:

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

`formal/check.sh` (Linux x86_64, with curl, zstd, git and rustup) does it all, in two parts; CI runs each in a job of its own, on a fresh
machine (`.github/workflows/formal.yml`). The jobs `proof` and `vectors` run on every pull request and every push to main; a first job
decides whether the change touches `formal/`, `guest/mldsa/`, `sidecar/src/select.rs`, `sidecar/vectors/`, `PINS` or the workflow, and if
not both are skipped, which counts as passed, so both can be required checks.

`formal/check.sh proof` (needs `bwrap`, from the package `bubblewrap`, with user namespaces allowed):

1. requires `formal/` to be the files of `FILES` and nothing else, and the rest `guard.sh clean` requires (above);
2. checks `TRUSTED`, and that `guest/mldsa/src/lib.rs` and `sidecar/src/select.rs` are the files in `OstiaMldsa/SOURCE` and `OstiaSelect/SOURCE`;
3. installs Lean 4.36.0, checked by the SHA-256 and the commit in `PINS`;
4. installs the Aeneas release `nightly-2026.12.07-7d2dc39` (Aeneas `7d2dc39`, the commit `lakefile.toml` requires, bundling Charon 0.1.336 `e24d723`) and the Rust
   `nightly-2026-11-25` Charon runs on, each checked against `formal/TRANSLATOR` (the bundle by its SHA-256), translates both crates again (`formal/translate.sh`, which runs
   `formal/extract.sh` in a sandbox) and requires each `Types.lean` and `Funs.lean` byte for byte, and that the externals Aeneas asks for are exactly the ones each
   target's external files model;
5. fetches Mathlib's build cache (the Mathlib commit is the one Aeneas's Lean library pins, in `lake-manifest.json`);
6. runs `lake comparator --paranoid --config comparator.json` (above): the verdict;
7. runs `formal/tests/guard.sh`, `formal/tests/attacks.sh` and `formal/tests/sandbox.sh`: every attack on the files Lake reads is refused, every sample in
   `tests/attacks/` is rejected for its reason, and a build script that runs during the translation changes nothing.

`formal/check.sh vectors` requires the same files, checks `TRUSTED` and the `SOURCE` files, installs Lean, builds the two specs (no proof) and runs
`OstiaMldsa/Vectors.lean check`, then writes the edges file and `sidecar/vectors/select.json` again, each of which must be the committed one.

`tests/static.sh` checks the pins and both `SOURCE` files without any tool, so a change to `src/lib.rs` or to `select.rs` fails the
light CI too. After a change to either: make the translations again with `OUT=$(mktemp -d); formal/translate.sh <aeneas bundle> "$OUT" && cp -r "$OUT"/Ostia* formal/`
(`extract.sh` runs Charon and so cargo, which runs build scripts: run it by hand only through `translate.sh`), fix the proofs, update `SOURCE`. A change to
`select.rs` that changes what it decides breaks a proof (checked on a changed `covers`: `lake build` fails).

## Mirror of the tools

`formal/check.sh` downloads two archives from GitHub releases, each checked by a SHA-256: Lean (`FORMAL_LEAN_LINUX_AMD64_SHA256` in `PINS`) and the Aeneas bundle
(`FORMAL_AENEAS_LINUX_AMD64_SHA256` in `formal/TRANSLATOR`: `aeneas`, `charon`, `charon-driver` and `rust-toolchain`). The Aeneas release is a pre-release ("nightly"), and a release that is
deleted or replaced would stop the proof. **No mirror is set up yet:** `formal.yml` sets no `FORMAL_MIRROR`, and the proof downloads from the two upstream URLs below.

`FORMAL_MIRROR` is an optional base URL. When it is set, `formal/check.sh` fetches `${FORMAL_MIRROR%/}/<upstream file name>` first, drops a file that is not the
pinned one (or is missing) and falls back to GitHub, so a mirror needs no trust and cannot stop the proof. To set one up, put the two files below, byte for byte
and under their upstream file names, below one base URL (for example as the assets of a release of this repository: an asset name cannot hold a `/`, so only the
file name is kept), check each against its SHA-256 (`PINS` and `formal/TRANSLATOR`), and set `FORMAL_MIRROR` on the proof step of `formal.yml` to that base URL:

| File | Upstream URL | Bytes | SHA-256 |
|---|---|---|---|
| `aeneas-linux-x86_64.tar.gz` | `https://github.com/AeneasVerif/aeneas/releases/download/nightly-2026.12.07-7d2dc39/aeneas-linux-x86_64.tar.gz` | 160,180,986 | `29b36e7105413024152b041050c3d9e5e0e6059ff0ca617513bca770c394e36f` |
| `lean-4.36.0-linux.tar.zst` | `https://github.com/leanprover/lean4/releases/download/v4.36.0/lean-4.36.0-linux.tar.zst` | 607,649,028 | `2b7ab1ed8b92d2e6abfaf41344823b510064dbc9c0260cac73eb496ab2dea6eb` |

A change of `FORMAL_AENEAS_RELEASE` (in `formal/TRANSLATOR`; its tag ends in the first 7 characters of `FORMAL_AENEAS_COMMIT`) or `FORMAL_LEAN_VERSION` needs the new files at the mirror (an old file there falls back to GitHub safely). The Rust nightly
Charon runs on (`FORMAL_CHARON_RUST_TOOLCHAIN` in `formal/TRANSLATOR`, from rust-lang's servers) and Mathlib's build cache (`lake exe cache get`) are not mirrored.

## Size

ML-DSA core: against 95 lines of Rust code in `src/lib.rs` (comments, blank lines and unit tests left out): spec 69 lines (`Spec.lean`),
trusted models 67 (`TypesExternal.lean`, `FunsExternal.lean`), pinned statements 25 (`Challenge.lean`), proofs 404 (`Proofs.lean`), vector tool 113 (`Vectors.lean`). The
translation (`Types.lean`, `Funs.lean`) is 398 lines, made by the tools.

Sidecar choice of a key: against 321 lines of Rust code in `sidecar/src/select.rs` (comments and blank lines left out; `lib.rs`, `fold.rs` and
`stark.rs` are 115 lines shorter for it), written in loops without early exit because Aeneas does not translate one: spec 110 lines (`Spec.lean`), trusted model 17 (`FunsExternal.lean`), proofs 792 (`Proofs.lean`), vector tool 138
(`Vectors.lean`, whose 169 lines with comments hold the lists), pinned statements 73 (`Challenge.lean`). The translation (`Types.lean`, `Funs.lean`) is
1,805 lines, made by the tools (most of it the derived `Clone`, `PartialEq` and `Debug` of the types). The translation takes 2 s and
`lake build` of the proofs a few seconds once Mathlib's cache is in place.
