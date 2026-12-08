# formal

Machine-checked proofs, in [Lean 4](https://lean-lang.org), about Rust code of this repository, for every input. Rust stays the language
the code is written in; the proofs are about that code as it is, translated by [Charon](https://github.com/AeneasVerif/charon) and
[Aeneas](https://github.com/AeneasVerif/aeneas). The ML-DSA proof changed no line of the Rust. The sidecar proof needed the choice of a key
moved into a file of its own first (`sidecar/src/select.rs`), with the same behaviour (`sidecar/tests/select_equiv.rs` checks that). The account
validator is Solidity, which the tools cannot translate: its proof is about a model written by hand and held to the contract by test vectors
(see "What is proven: the account validator's key control").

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

## What is proven: the account validator's key control

`accounts/src/PqValidator.sol` (SHA-256 in `OstiaValidator/SOURCE`) is one singleton for every account; its only state is `_keys`, a map from
the calling account (`msg.sender`) to that account's key. `OstiaValidator/Spec.lean` is a model of that state (for each account, whether a
key is installed and which) with one `Call` for each entry point that can change it: `onInstall`, `onUninstall`, `replaceKey` and
`replaceKeyFromPointer`. `step` does for each what the contract does, with the same checks in the same order, and `OstiaValidator/Proofs.lean`
proves, for every state, every caller and every call (names as in the file; `Installed σ a` is `∃ k, σ a = some k`):

```lean
theorem step_frame (σ : State) (caller : Addr) (c : Call) (a : Addr) (h : a ≠ caller) :
    (step σ caller c).2 a = σ a
theorem change_is_ok_and_callers (σ : State) (caller : Addr) (c : Call) (a : Addr)
    (h : (step σ caller c).2 a ≠ σ a) : (step σ caller c).1 = .ok ∧ a = caller
theorem failure_keeps_state (σ : State) (caller : Addr) (c : Call) (h : (step σ caller c).1 ≠ .ok) :
    (step σ caller c).2 = σ
theorem uninstall_reverts (σ : State) (caller : Addr) :
    step σ caller .onUninstall = (.reverted .cannotUninstall, σ)
theorem installed_stays (σ : State) (caller : Addr) (c : Call) (a : Addr) (h : Installed σ a) :
    Installed (step σ caller c).2 a
theorem install_ok_iff (σ : State) (caller : Addr) (n : Nat) (k : KeyId) :
    (step σ caller (.onInstall n k)).1 = .ok ↔ σ caller = none ∧ n = keyLength
theorem replace_ok_iff (σ : State) (caller : Addr) (n : Nat) (k : KeyId) :
    (step σ caller (.replaceKey n k)).1 = .ok ↔ Installed σ caller ∧ n = keyLength
theorem replace_pointer_ok_iff (σ : State) (caller : Addr) (p : Option KeyId) (h : KeyId) :
    (step σ caller (.replaceKeyFromPointer p h)).1 = .ok ↔ Installed σ caller ∧ p = some h
theorem ok_sets_callers_entry (σ : State) (caller : Addr) (c : Call) (h : (step σ caller c).1 = .ok) :
    ∃ k, (step σ caller c).2 caller = some k ∧
      (c = .onInstall keyLength k ∨ c = .replaceKey keyLength k ∨ ∃ p, c = .replaceKeyFromPointer p k)
theorem run_untouched (a : Addr) (cs : List (Addr × Call)) (σ : State) (h : ∀ x ∈ cs, x.1 ≠ a) :
    run σ cs a = σ a
theorem run_installed_stays (a : Addr) (cs : List (Addr × Call)) (σ : State) (h : Installed σ a) :
    Installed (run σ cs) a
theorem run_own_calls_only (a : Addr) (cs : List (Addr × Call)) (σ : State) :
    run σ cs a = run σ (cs.filter (fun x => decide (x.1 = a))) a
```

In words:

1. **Only the caller's own entry changes.** Whatever is called, by whoever, in whatever state, every other account's entry is as it was
   (`step_frame`); an entry that changes is the caller's and the call succeeded (`change_is_ok_and_callers`); a call that does not succeed
   changes nothing (`failure_keeps_state`).
2. **Only the account itself can install or replace its key.** `onInstall` succeeds exactly when the caller has no key and the data is 1,952
   bytes; `replaceKey` exactly when it has one and the data is 1,952 bytes; `replaceKeyFromPointer` exactly when it has one and the pointer
   is a contract holding the STOP byte and the key whose hash is given. A success sets the caller's entry to that key and nothing else
   (`install_ok_iff`, `replace_ok_iff`, `replace_pointer_ok_iff`, `ok_sets_callers_entry`).
3. **No uninstall.** `onUninstall` reverts with `CannotUninstall` for every state and every caller (`uninstall_reverts`), and an account
   that has a key keeps one through any call and any sequence of calls (`installed_stays`, `run_installed_stays`).
4. **Over any sequence.** An account whose address makes none of the calls keeps its entry (`run_untouched`), and its entry after a
   sequence is what its own calls alone give (`run_own_calls_only`).

What ties the model to the contract: the contract has no other function that is not `view` or `pure`, and no `fallback` or `receive` (`test_theOnlyStateChangingEntryPointsAreTheModelsThree`
reads the compiled ABI), `onUninstall` is `pure`, and the vectors. `OstiaValidator/Vectors.lean` writes `accounts/test/vectors/validator-authority.json`
from `step`: 621 call sequences by three accounts (15 by hand, one call and every pair of calls from the empty state by two accounts, and 100
runs of 7 calls drawn by a fixed generator over every call shape, including keys of the wrong length and pointers of five shapes). `accounts/test/Authority.t.sol` replays
every sequence against the compiled `PqValidator`, each call from its caller, and checks after each call the outcome (success or the selector
of the error), the key of each of the three accounts (installed or not, its hash, and the code of its pointer), and from the state diff of the call that
every storage write is in the two slots of the caller's own `_keys` entry and that a revert wrote nothing that stayed. Changing the contract so
that a call changes another account's key, skips a check, or removes a key fails that replay (checked on eight changes of the contract). A new
function that is not `view` or `pure`, or a `fallback` or a `receive`, fails the ABI test.

The model's one assumption beyond the contract: two keys are the same exactly when their keccak256 hashes are.

The "succeeds exactly when" theorems (`install_ok_iff`, `replace_ok_iff`, `replace_pointer_ok_iff`) assume the call has enough gas. The model has no outcome for
`MlDsa65.WriteFailed` (the contract's write of a key to a new contract failing) or for a call that runs out of gas; both revert, so they leave the state unchanged,
but the theorems do not say when they happen.

What is **not** proven: which key an account's first `onInstall` sets, and that only the account's own creation makes that call. The validator refuses a
second install, so that first `onInstall` sets the account's key for good; which key it is, and that only the creation of the account makes that call, are the
job of `PqAccountFactory`, `PqAccountProxy` (which clears Nexus's transient init flag) and Nexus's bootstrap, and none of the three is modelled here. Also not
proven: the code of `PqValidator.sol` itself (there is no extraction of Solidity: the model is held to it by the vectors,
which are a finite set); that the account's own checks (who may call `replaceKey` on the account: its ML-DSA signature or the recovery executor)
are right; ML-DSA verification (the validator's `validateUserOp` and `isValidSignatureWithSender` are `view` and cannot write); and that a pointer's
code is immutable after it is written (true under EIP-6780, on which the chain runs, where `SELFDESTRUCT` removes code only in the
transaction that created it).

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
- **Cryptography.** Nothing here proves ML-DSA secure or keccak256 free of collisions.
- **Not covered yet:** the adapters in the node (`node/`) and the guest that call `run` (they replay the vectors), the settings parser
  (`src/config.rs`, feature `config`), and the tools in `src/bin/`.

`OstiaMldsa/axioms.txt` lists the axioms each theorem depends on: only Lean's three standard axioms (`propext`, `Classical.choice`,
`Quot.sound`); no `sorry` and no added axiom. The files a reviewer reads are `Spec.lean`, `TypesExternal.lean` and `FunsExternal.lean`;
`Proofs.lean` is checked by the kernel. `Types.lean` and `Funs.lean` are the translation and are never edited by hand.

For the validator proof the trusted file is `OstiaValidator/Spec.lean` (the model and `step`: a reviewer reads it against `PqValidator.sol`), and the vectors
are what holds it to the contract. `OstiaValidator/axioms.txt` lists the axioms of each theorem: Lean's standard ones only, no `sorry`.

For the sidecar proof the trusted files are `OstiaSelect/Spec.lean` and `OstiaSelect/FunsExternal.lean`, which models two functions of the
Rust standard library that the derived `PartialEq` and `Debug` of `Key` call for its `Option<u64>` field and that Aeneas's library does not
model (no decision of `select.rs` calls either). `OstiaSelect/axioms.txt` lists the axioms of each theorem: Lean's standard ones only.

## Vectors

`OstiaMldsa/Vectors.lean` takes every expected value from `Spec.lean`:

- `check` reads `guest/mldsa/vectors/mldsa.json` (the 46 vectors the node and the guest replay) and checks each entry's gas against the
  spec, that its answer is word 0 or word 1, and that it is word 0 when the input is shorter than the fixed part.
- `edges` writes `guest/mldsa/vectors/mldsa-edges.json`: the gas at edge lengths (0, around the fixed part and a word, up to `u64::MAX`)
  under the live settings, all-zero settings and settings next to `u64::MAX`, at `0x00`, `0x11`, `0x12`, `0x13`, `0x14` and `0xff`; and
  `run` at those addresses and settings with gas limits one short, exact and `u64::MAX`. `guest/mldsa/tests/edges.rs` replays it with `cargo test`.

- `OstiaSelect/Vectors.lean` writes `sidecar/vectors/select.json` from `Spec.lean`: 125 key lists (25 written by hand to break and to keep
  each rule, at the top and bottom of the number line, with a gap, with an empty range, and at 8 and 9 entries, and every ordered pair
  of ten keys) each with whether the spec accepts it; for the hand-written accepted lists, the place `pinned` takes for each class,
  pins and block, with the verdict of `range_check` and whether a key of each class covers the block; the place `select_fold` takes for
  windows of blocks, with no key and a switch crossed; and the answers of both gates. `sidecar/tests/select_vectors.rs` replays it with
  `cargo test`, through `check_keys`, `Config::with_keys`, `pinned`, `covered_by`, `range_check`, `select_fold`, `leaf_gate` and
  `fold_gate`. `sidecar/tests/select_equiv.rs` keeps the key-list rules, the choice of a key and the fold choice as they were written
  before they moved into `select.rs`, and requires 600,000 generated lists and pins to give the same answers and the same refusal texts.

- `OstiaValidator/Vectors.lean` writes `accounts/test/vectors/validator-authority.json` from `Spec.lean` (see the validator section above);
  `accounts/test/Authority.t.sol` replays it with `forge test`, and its SHA-256 is `VALIDATOR_AUTHORITY_VECTORS_SHA256` in `PINS`, which `tests/static.sh` checks.

## How to check it

`formal/check.sh` (Linux x86_64, with curl, zstd, git and rustup) does it all; CI runs it (`.github/workflows/formal.yml`):

1. installs the tools pinned in `PINS` (`FORMAL_*`), each checked by its SHA-256 or commit: Lean 4.36.0, the Aeneas release
   `nightly-2026.12.07-7d2dc39` (Aeneas `7d2dc39`, bundling Charon 0.1.336 `e24d723`), and the Rust `nightly-2026-11-25` Charon runs on;
2. checks that `guest/mldsa/src/lib.rs`, `sidecar/src/select.rs` and `accounts/src/PqValidator.sol` are the files in `OstiaMldsa/SOURCE`, `OstiaSelect/SOURCE` and `OstiaValidator/SOURCE`;
3. translates both again (`formal/extract.sh`) and requires each `Types.lean` and `Funs.lean` byte for byte, and requires that the
   externals Aeneas asks for are exactly the ones each target's external files model;
4. fetches Mathlib's build cache (the Mathlib commit is the one Aeneas's Lean library pins, in `lake-manifest.json`) and runs `lake build`;
5. requires `#print axioms` of every theorem to be `OstiaMldsa/axioms.txt`, `OstiaSelect/axioms.txt` and `OstiaValidator/axioms.txt`;
6. runs `OstiaMldsa/Vectors.lean check` and writes the edges file, `sidecar/vectors/select.json` and `accounts/test/vectors/validator-authority.json`
   again, each of which must be the committed one.

`tests/static.sh` checks the pins, the three `SOURCE` files and the hash of the validator vectors without any tool, so a change to `src/lib.rs`, to
`select.rs` or to `PqValidator.sol` fails the light CI too (for `PqValidator.sol`: read the model again, then update `SOURCE`). After a change to either: run `formal/extract.sh <aeneas bundle>`, fix the proofs, update `SOURCE`. A change to
`select.rs` that changes what it decides breaks a proof (checked on a changed `covers`: `lake build` fails).

Measured on a 16-core Linux machine: the translation takes about 7 s and `lake build` of the proofs about 30 s once
Mathlib's cache is in place. A whole `check.sh` run in a fresh checkout took about 2.5 minutes with Mathlib's cache already downloaded
(a first download of the cache took about 100 s more). The tools take about 3.7 GB and `formal/.lake` about 8 GB, nearly all Mathlib.

## Size

ML-DSA core: against 95 lines of Rust code in `src/lib.rs` (comments, blank lines and unit tests left out): spec 69 lines (`Spec.lean`),
trusted models 67 (`TypesExternal.lean`, `FunsExternal.lean`), proofs 404 (`Proofs.lean`), vector tool 113 (`Vectors.lean`), scripts 73. The
translation (`Types.lean`, `Funs.lean`) is 398 lines, made by the tools.

Sidecar choice of a key: against 321 lines of Rust code in `sidecar/src/select.rs` (comments and blank lines left out; `lib.rs`, `fold.rs` and
`stark.rs` are 115 lines shorter for it), written in loops without early exit because Aeneas does not translate one: spec 110 lines (`Spec.lean`), trusted model 17 (`FunsExternal.lean`), proofs 792 (`Proofs.lean`), vector tool 138
(`Vectors.lean`, whose 169 lines with comments hold the lists), the axiom print-out 14. The translation (`Types.lean`, `Funs.lean`) is
1,805 lines, made by the tools (most of it the derived `Clone`, `PartialEq` and `Debug` of the types). The translation takes 2 s and
`lake build` of the proofs a few seconds once Mathlib's cache is in place.

Account validator key control: against about 30 lines of Solidity in `accounts/src/PqValidator.sol` that write a key (`onInstall`, `onUninstall`, `replaceKey`,
`replaceKeyFromPointer` and `_set`; comments and blank lines left out; the rest of the contract checks signatures and cannot write): spec 40 lines
(`Spec.lean`), no trusted model beyond it, proofs 81 (`Proofs.lean`), vector tool 96 (`Vectors.lean`, with the lists), the axiom print-out 13. Nothing is translated.
The proofs need neither Mathlib nor Aeneas: they build with Lean alone in a few seconds.
