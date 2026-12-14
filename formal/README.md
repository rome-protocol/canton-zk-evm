# formal

Machine-checked proofs, in [Lean 4](https://lean-lang.org), about Rust code of this repository, for every input. Rust stays the language
the code is written in; the proofs are about that code, translated by [Charon](https://github.com/AeneasVerif/charon) and
[Aeneas](https://github.com/AeneasVerif/aeneas) from four crates' files in one build configuration (no features, the dev profile, for the host); what that covers, and what the builds
that run the code add to it, is under "What the translation is of". The ML-DSA proof changed no line of the Rust when it was written; the extension to `0x14` is the change to the Rust that ML-DSA-87 is. The sidecar proof needed the choice of a key
moved into a file of its own first (`sidecar/src/select.rs`), with the same behaviour (`sidecar/tests/select_equiv.rs` checks that). The account
validator is Solidity, which the tools cannot translate: its proof is about a model written by hand and held to the contract by test vectors
(see "What is proven: the account validator's key control").
The fifth part is the frame transaction rules of EIP-8141: the part that is proved on the translated Rust sits in a crate of its own (`guest/frames-proved`) that holds only the proved files, and the rest is proved on a model held to the Rust by vectors (see "What is proven: the frame rules", which says which is which). The fourth part is of a different kind again: Lean cannot read Daml, so the hash chain and the ratchet of the Daml chain (`daml/src/Zk/Chain.daml`) are
proven on a model of it written in Lean, and a vector file that the model writes is replayed against the real Daml templates.
The sixth part is the fold's slots, accumulator and checks (`fold/acc/src/lib.rs`, "What is proven: the fold's slots, accumulator and checks"): Rust again, in a crate of its own that holds only the
proved file, with two small changes first (the iterators and closures became loops, and the code moved out of `fold/src/acc.rs`), the same behaviour (`fold/tests/acc_equiv.rs` checks that), and
the two circom templates of the fold circuit written out in Lean beside the proof.

## What is proven: the ML-DSA precompile core

The crate `guest/mldsa` (`ostia-mldsa` 0.1.0), whose `src/lib.rs` (SHA-256 in `OstiaMldsa/SOURCE`) the node and the guest both call for the
precompiles at `0x12`, `0x13` and `0x14` (ML-DSA-87, which is served only when the settings carry it and from its own time).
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
theorem active87_correct (s : Option Settings) (t : Std.U64) :
    active87 s t ⦃ b => (b = true ↔ Spec.Active87 s t) ⦄
theorem serves_correct (addr : Std.U8) (s : Option Settings) (t : Std.U64) :
    serves addr s t ⦃ b => (b = true ↔ Spec.Serves addr.val s t) ⦄
theorem serves_0x14 (s : Option Settings) (t : Std.U64) : Spec.Serves 0x14 s t ↔ Spec.Active87 s t
theorem serves_only_three (addr : Nat) (s : Option Settings) (t : Std.U64)
    (h1 : addr ≠ 0x12) (h2 : addr ≠ 0x13) (h3 : addr ≠ 0x14) : ¬ Spec.Serves addr s t
theorem run_unknown_address (addr : Std.U8) (s : Settings) (input : Slice Std.U8) (gasLimit : Std.U64)
    (h1 : addr.val ≠ 18) (h2 : addr.val ≠ 19) (h3 : addr.val ≠ 20) :
    run addr s input gasLimit = ok (core.result.Result.Err Error.UnknownAddress)
theorem run_0x14_without_level (addr : Std.U8) (s : Settings) (input : Slice Std.U8) (gasLimit : Std.U64)
    (h : addr.val = 20) (hl : s.l87 = none) :
    run addr s input gasLimit = ok (core.result.Result.Err Error.UnknownAddress)
theorem gas_0x14 (addr : Std.U8) (s : Settings) (l : Level87) (n : Std.Usize) (h : addr.val = 20) (hl : s.l87 = some l) :
    gas addr s n ⦃ g => g.val = min Spec.u64Max (l.base87.val + s.per_word.val * ((n.val - 7219 + 31) / 32)) ⦄
```

In words, for every address byte, every settings value (the four of ML-DSA-44 and ML-DSA-65, and ML-DSA-87's two or none), every input of any
length and every gas limit:

1. **Never fails.** `run`, `gas`, `active`, `active87` and `serves` always return (and so do `sizes`, `base`, `parse` and `verify`, which `run` calls).
2. **Only three addresses.** Any address other than `0x12`, `0x13` and `0x14` gives `Err(UnknownAddress)`, and its gas is `u64::MAX`
   (`run_unknown_address`). `0x14` with no ML-DSA-87 in the settings (`l87 = None`) is the same, whatever the gas limit
   (`run_0x14_without_level`), so a chain whose settings have no `time87` and `base87` serves nothing at `0x14`.
3. **Gas.** At `0x12`, `0x13` and `0x14` the gas is `min(u64::MAX, base + per_word * ceil(max(0, len - fixed) / 32))`, computed over
   unbounded numbers, with `base` = `base44`, `base65` or `base87` and `fixed` = 3,732, 5,261 or 7,219 (the key and the signature of FIPS 204:
   1,312 and 2,420, 1,952 and 3,309, 2,592 and 4,627). The per-word price is the same at every level. So the saturating arithmetic never wraps,
   the gas never falls as the input grows (`gas_monotone`), and it does not depend on the input bytes (`gas_0x14` spells it for `0x14`).
4. **Charge first.** A gas limit below the gas gives `Err(OutOfGas)`, whatever ML-DSA.Verify would say.
5. **Exact answer.** Otherwise `Ok((g, out))` with `g` exactly the gas, `out` word 0 or word 1, and `out` word 1 exactly when the input
   holds at least the fixed part and libcrux's ML-DSA-44 (at `0x12`), ML-DSA-65 (at `0x13`) or ML-DSA-87 (at `0x14`) `verify`, with the empty
   context, accepts `key = input[0, pk)`, `signature = input[pk, pk + sig)`, `message = the rest` (`Spec.Accepts`).
6. **Activation.** `active(s, t)`, which is `0x12` and `0x13`, is true exactly when there are settings and `t ≥ s.time`. `active87(s, t)`, which is
   `0x14`, is true exactly when there are settings that carry ML-DSA-87 and `t ≥ time87`. `serves(addr, s, t)`, the one question both adapters ask
   per address, is `active` for `0x12` and `0x13`, `active87` for `0x14` and false for every other address (`serves_correct`, `serves_0x14`,
   `serves_only_three`). `run` itself does not look at the time.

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

## What is proven: the hash chain and the ratchet of the Daml chain

`OstiaChain/Spec.lean` is a model of the state machine of `ZkChain` and its checkpoint log (`daml/src/Zk/Chain.daml`): the head, the keys a block is proven
under, the hash chain (`hashChain`), the seat list, the party set, the checkpoint log (the first block of the chain, the last block a checkpoint covered and
the link over it) and the `BlockRecord`s, with the choices `Advance`, `AddSeat`, `RemoveSeat`, `SetParties`, `SetProgram`, `SetChangeDelay`, `AddFoldKey` and `Checkpoint`, each a function
that refuses or gives the next state (`SetChangeDelay` and `AddFoldKey` archive the log and make it again, so each has its own rule and leaves the log's first block,
last block and last link as they were). Every other choice (`SetGasCap`, `AddContract`, `AddTwin`, `AddPin`, `ChangePin`, `PauseLegs`,
`UnpauseLegs`, `RenewPause`, `SetLegLimits`, the proposals) sets none of these fields and is the model's `other`, which always succeeds (more than
the code does, which is safe for what is proven). What the model leaves to checks outside it (the legs, the gas cap, the quota, the pause, each seat's check, the
sidecar's answer, the fold key's coverage and keys, the range of a change delay) is one flag, `rest`, or is left out. Text is a list of characters and the hash `H` is an unspecified function of text.

```lean
theorem ratchet (hc : s.hashChain.isSome = true) (h : advance H s a = some s') : a.proofHash.isSome = true
theorem advance_keeps_chain (hc : s.hashChain.isSome = true) (h : advance H s a = some s') : s'.hashChain.isSome = true
theorem never_unset (h : step H s c = some s') (hc : s.hashChain.isSome = true) : s'.hashChain.isSome = true
theorem never_unset_steps (h : Steps H s s') (hc : s.hashChain.isSome = true) : s'.hashChain.isSome = true
theorem addSeat_needs_chain (h : addSeat s seat named = some s') : s.hashChain.isSome = true
theorem seats_after_chain (hr : Reachable H s) (hs : s.seats ≠ none) : s.hashChain.isSome = true
theorem log_iff_chain (hr : Reachable H s) : s.log.isSome = true ↔ s.hashChain.isSome = true
theorem setChangeDelay_keeps_log (h : setChangeDelay s named = some s') :
    s'.log = s.log ∧ (s.hashChain.isSome = true → named = true ∧ s.log.isSome = true)
theorem setChangeDelay_before_n (h : setChangeDelay s named = some s') (hn : s.hashChain = none) : named = false
theorem addFoldKey_keeps_log (h : addFoldKey s fromBlock = some s') :
    s'.log = s.log ∧ ∃ lg, s.log = some lg ∧ lg.lastNumber < fromBlock
theorem link_recurrence (seed : Txt) (hs : List Txt) (h : Txt) :
    chain H seed (hs ++ [h]) = link H (chain H seed hs) h
theorem chain_links (hr : Reachable H s) (hc : s.hashChain = some l) :
    ∃ r0 rest, chainRecs s = r0 :: rest ∧ Walk H (seedOf H s.chainId r0.parentHash) r0.number (r0 :: rest) ∧
      (∀ r ∈ r0 :: rest, hex64 r.blockHash = true) ∧ l = chain H (seedOf H s.chainId r0.parentHash) (hashesOf (r0 :: rest))
theorem chain_inj (hF : HashIsHex H) :
    ∀ (n : Nat) (xs ys : List Txt) (ia ib : Txt), xs.length ≤ n → (∀ x ∈ xs, hex64 x = true) → (∀ y ∈ ys, hex64 y = true) →
      ia.head? = some 'o' → ib.head? = some 'o' → chain H (H ia) xs = chain H (H ib) ys →
      (xs = ys ∧ ia = ib) ∨ CollisionIn H (hashed H ia xs) (hashed H ib ys)
theorem histories_agree (hF : HashIsHex H) (h1 : Reachable H s1) (h2 : Reachable H s2) (hc1 : s1.hashChain = some l) (hc2 : s2.hashChain = some l) :
    ∃ r1 rest1 r2 rest2, chainRecs s1 = r1 :: rest1 ∧ chainRecs s2 = r2 :: rest2 ∧
      ((hashesOf (r1 :: rest1) = hashesOf (r2 :: rest2) ∧ seedInput s1.chainId r1.parentHash = seedInput s2.chainId r2.parentHash) ∨
        CollisionIn H (hashed H (seedInput s1.chainId r1.parentHash) (hashesOf (r1 :: rest1)))
          (hashed H (seedInput s2.chainId r2.parentHash) (hashesOf (r2 :: rest2))))
theorem checkpoint_iff (hl : s.log = some lg) :
    checkpoint H s count hashes record rest = some s' ↔
      ((2 ≤ count ∧ count = hashes.length ∧ (∀ x ∈ hashes, hex64 x = true) ∧ rest = true ∧ record ∈ s.records ∧
          record.number = lg.lastNumber + count ∧ record.link = some (chain H lg.lastLink hashes)) ∧
        s' = { s with log := some { lg with lastNumber := lg.lastNumber + count, lastLink := chain H lg.lastLink hashes } })
theorem checkpoint_binds (hF : HashIsHex H) (hr : Reachable H s) (h : checkpoint H s count hashes record rest = some s') :
    ∃ r0 rest0 lg k, chainRecs s = r0 :: rest0 ∧ s.log = some lg ∧ record ∈ r0 :: rest0 ∧ record.number = r0.number + k ∧
      (hashes = ((hashesOf (r0 :: rest0)).take (k + 1)).drop (lg.lastNumber + 1 - r0.number) ∨
        CollisionIn H (hashed H (seedInput s.chainId r0.parentHash) ((hashesOf (r0 :: rest0)).take (lg.lastNumber + 1 - r0.number) ++ hashes))
          (hashed H (seedInput s.chainId r0.parentHash) ((hashesOf (r0 :: rest0)).take (k + 1))))
theorem window_complete (hr : Reachable H s) (hl : s.log = some lg) (hP : chainRecs s = r0 :: rest0)
    (hk : (r0 :: rest0)[k]? = some record) (hjk : lg.lastNumber + 1 - r0.number ≤ k + 1) :
    windowAccepts H lg.lastLink (((hashesOf (r0 :: rest0)).take (k + 1)).drop (lg.lastNumber + 1 - r0.number)) record.link = true
```

In words, for every state a chain can be in (`Reachable`: the state `ChainProposal.Accept` makes, and what any choice does to a state it can be in):

1. **The ratchet.** Where `hashChain` is set, `Advance` succeeds only for a block that carries a proof hash (`ratchet`; it holds in every state, so in the
   reachable ones). The block that does carry one extends the chain (`advance_keeps_chain`).
2. **Nothing unsets the hash chain.** After any choice that succeeds, or any run of them, a chain whose `hashChain` is set has it set (`never_unset`,
   `never_unset_steps`).
3. **Seats come after the chain.** `AddSeat` succeeds only after `hashChain` is set (`addSeat_needs_chain`); a state with a seat list has it set
   (`seats_after_chain`); the checkpoint log exists exactly when it is set (`log_iff_chain`, a statement about the model's states, not about the ledger: see the
   assumptions below). `SetChangeDelay` and `AddFoldKey` each archive the log and make it again: both leave its first block, last block and last link as they were
   (`setChangeDelay_keeps_log`, `addFoldKey_keeps_log`); `SetChangeDelay` from block N succeeds only when the call names the log, and before block N only when it names none
   (`setChangeDelay_before_n`); `AddFoldKey` succeeds only for a block above the log's last (`addFoldKey_keeps_log`).
4. **The chain.** The link over a block is the hash of the previous link and the block's hash, one text after the other (`link_recurrence`); the first is over
   the seed, which is over the tag, the chain id and the hash of block N-1. In every reachable state with `hashChain` set to `l`, the records that carry a link
   are block N and every block after it, each one's link is that over its hash after the one before it, all hashes are 64 hex digits, and `l` is the last link
   (`chain_links`, whose `Walk` is that statement for the records).
5. **Two histories.** Two reachable states with the same final link have the same blocks in the same order (and the same seed text), or the hash maps two different
   texts to one value (`histories_agree`, from `chain_inj`). Collision resistance is not an axiom, and it is not stated as "the hash has a collision": that
   statement (two different texts, any texts, with one hash) is always true of a hash with 256-bit outputs, so `... ∨ Collision` would prove nothing. The theorems end in
   `CollisionIn H A B` instead: some text of `A` and a different text of `B` have the same hash, where `A` and `B` are the texts the two chains actually hash, `hashed H input hashes`
   (the seed input, then for each block the previous link and the block's hash, one text after the other). For two chains over the real SHA-256 such a pair is a
   SHA-256 collision that can be named and checked, and `chain_inj_of_no_collision` shows the other side: if no two different texts of the two chains share a hash, the chains are equal. (An injective hash cannot be assumed: a hash with 64-hex outputs is never injective.) `HashIsHex H` (the hash is 64
   lowercase hex digits, as `T.sha256` is) is a hypothesis of those theorems; the Daml test checks it for the hashes it makes.
6. **The window check.** With the log `lg`, `Checkpoint` succeeds if and only if the other conditions hold (at least two blocks, as many as hashes, each 64 hex digits, the
   rest, the record is one of the chain's, at the window's last number) and the record's stored link is the link recomputed over the supplied hashes from the log's
   last link, and then the new log ends at the window's last block with that link (`checkpoint_iff`); a record whose link is not that one is refused
   (`checkpoint_needs_link`). The window it takes is exactly the committed blocks between the log's last block and the record's, in order, or the hash maps two different texts of
   the two chains to one value (`checkpoint_binds`); and the real hashes of such a window always pass (`window_complete`). The log's last link is always the link over the blocks
   it has checkpointed (`inv_reachable`, the invariant every theorem above is proved from; it holds after every choice). (`window_iff` only restates the definition of the
   window check; the claims are the two before it.)

What the model does not say, and what it assumes:

- **The link is over the block hash, not the proof hash.** `chainLink` takes the previous link and `b.blockHash`; the proof hash (`proofSha256`) must be
  present (the ratchet) and 64 hex digits, and names the proof the sidecar reads, and it is not part of any link. The theorems are about the sequence of
  block hashes.
- **Records: a trust assumption.** The model takes a `BlockRecord` that `Checkpoint` fetches to be one that `Advance` of this same chain made. `Checkpoint` matches the
  record only by chain id, operator and confirmer, and the templates `BlockRecord`, `CheckpointLog` and `CheckpointRecord` can each be created by their two
  signatories, the operator and the confirmer, outside the choices. The theorems hold while those two parties (who sign the checkpoint log and the checkpoint record, and
  the block record) make no `BlockRecord`, `CheckpointLog` or `CheckpointRecord` outside the choices, do not archive the log, and run no second chain with the same chain id and the same two
  parties: if they did, with the same seed, the builder could checkpoint one chain's records on the other's log. So `log_iff_chain` and the other theorems are statements
  about the model's states, not about the ledger; the ledger's states are the model's only under this assumption.
- **Daml code as written.** The proofs are about the model. The vector file below ties the model to the real templates, for the traces it holds. The lines of
  `Chain.daml` that the model reads (the chain's creation, `chainSeed` and `chainLink`, the ratchet, the hash chain block of `Advance`, `SetChangeDelay`, the window lines of
  `Checkpoint`, `AddFoldKey`, `withLog`) are pinned by their content (`ZK_CHAIN_SOURCE_SHA256` in `PINS`): a change to what any of them says, a comment included, fails
  `tests/static.sh`, and so does a new line that makes a `ZkChain` or sets `hashChain`, so the model is looked at. The block's hash check of `Advance` (64 lowercase hex digits, which the
  injectivity proofs need; the sidecar's answer is not checked for it) has traces of its own: with a proof hash a block with an upper-case or a 63-digit hash is refused,
  before block N it is taken.
- **Cryptography.** SHA-256 is not proven; it is the function the vectors are made with.

## What is proven: the frame rules

`guest/frames-proved` (`ostia-frames-proved` 0.1.0) holds the decisions of the frame transaction rules that the node and the guest must agree on: the 256-bit
arithmetic, `APPROVE` and the frame loop, the nonce start check, the gas anchors and the settlement, the preimage of the signature hash, and the check of a
protocol verifier, for the scheme (precompile and lengths) of any row of the table in `ostia-frames` (`claims.rs`: `0x7713` and `0x7714` today; a new row changes neither this crate nor these proofs). `ostia-frames` (`guest/frames`) depends on it and re-exports it under the names it had, so the runtime builds
call the very files that are translated. The crate is built to be translated whole:

- **Only the proved files.** Its folder holds `Cargo.toml`, `Cargo.lock` and the files of `src/` that `OstiaFramesProved/SOURCE` lists (their SHA-256), and nothing
  else (`guard.sh`). `Cargo.toml` and `Cargo.lock` are pinned in `TRUSTED`: `build = false`, no feature, no dependency, edition 2021. `translate.sh` copies exactly
  those files, so no build script, no cargo configuration and no other file reaches cargo, and `lib.rs` of the translation is the `lib.rs` of the build. There is no
  `config` feature to add a file: the settings reader, the codec and the rest of `ostia-frames` are another crate.
- **Written for the translation.** Array lengths are decimal integer literals, there is no `macro_rules` and no const generic parameter, and a const generic
  argument is an integer literal: `config-scan.py` refuses in this crate a const item whose value is not one integer literal or its own type's constructor over an array of integer literals (so no
  call, operator, cast or path), a generic argument that is the name of a const item of the file (whatever the name is written like: `N`, `L8`, `len`) or is written like a
  constant (`LEN`, `usize::BITS`), and a block as a generic argument. Loops are index loops, and the bytes of a frame's `data` are read through a trait, `Data`, so that no loop
  carries a reference (Aeneas translates none that does). The engines pass in keccak and the ML-DSA check through two more traits (`PartsHash`, `Crypto`): a
  theorem about them holds for every implementation, and keccak is never modelled as a function with a property.
- **Scope.** The translation is of this crate with no features, in the dev profile, for the host, as for the other targets. The runtime builds differ in profile
  and in target (the guest's riscv64); `config-scan.py` refuses what would mean something else there (`cfg`, the profile, the target, the build environment).

What is proven so far, for every input (`⦃ r => P r ⦄` means that the function returns `ok r`: no panic, no overflow, no index out of bounds, and `P r` holds;
`Spec.val` is the number a `U256` holds, four little-endian limbs):

```lean
theorem u256_less_than (x y : u256.U256) : u256.U256.less_than x y ⦃ r => (r = true ↔ Spec.val x < Spec.val y) ⦄
theorem u256_at_least (x y : u256.U256) : u256.U256.at_least x y ⦃ r => (r = true ↔ Spec.val y ≤ Spec.val x) ⦄
theorem u256_checked_add (x y : u256.U256) : u256.U256.checked_add x y ⦃ r => (r = none ↔ 2 ^ 256 ≤ Spec.val x + Spec.val y) ∧ ∀ z, r = some z → Spec.val z = Spec.val x + Spec.val y ⦄
theorem u256_checked_sub (x y : u256.U256) : u256.U256.checked_sub x y ⦃ r => (r = none ↔ Spec.val x < Spec.val y) ∧ ∀ z, r = some z → Spec.val z + Spec.val y = Spec.val x ⦄
theorem u256_checked_mul_u64 (x : u256.U256) (n : Std.U64) : u256.U256.checked_mul_u64 x n ⦃ r => (r = none ↔ 2 ^ 256 ≤ Spec.val x * n.val) ∧ ∀ z, r = some z → Spec.val z = Spec.val x * n.val ⦄
theorem u256_min_mul_u64 (x : u256.U256) (n : Std.U64) (cap : u256.U256) : u256.U256.min_mul_u64 x n cap ⦃ z => Spec.val z = min (Spec.val x * n.val) (Spec.val cap) ⦄
theorem u256_div_u64 (x : u256.U256) (d : Std.U64) : u256.U256.div_u64 x d ⦃ z => Spec.val z = Spec.val x / d.val ⦄
theorem fees_budget {D : Type} (tx : types.FrameTx D) (a : anchors.Anchors) (base : u256.U256) : fees.fees tx a base ⦃ r => ... ⦄
```

In words: every operation on 256-bit numbers returns the exact result of the arithmetic or says it does not fit (no wrapping); `fees` is `Overflow` for a gas
of 0, `InsufficientMaxFee` when `max_fee` is below `base_fee * max_gas`, and otherwise returns the required fee, the priority fee (the smaller of the tip times the
gas and what the budget leaves), their sum, and the price `GASPRICE` returns, as the arithmetic says, with the sum (the most the payer can be charged) never above
`max_fee`.

Seven more theorems tie single functions of the translated Rust to the model of Part B (`OstiaFramesProved/Challenge.lean`, "Refinement"): each says that the function returns (no panic, no overflow, no
index out of bounds) and that its result, read as the model's value by the definitions at the end of `Spec.lean`, is what the model's function gives. They are `check_start_refines` (`check_start` and `Model.checkStart`),
`frame_loop_new_refines`, `set_approval_refines`, `finish_refines`, `begin_frame_refines` and `end_frame_refines` (the frame loop's constructor, setter and finish, and `begin_frame` and `end_frame`, each against
`Model.Loop.new`, `setApproval`, `Loop.finish`, `beginFrame` and `endFrame`) and `verifier_check_refines` (`verifier::check` and `Model.checkClaim`, for any keccak and any check of a precompile that the model's `Crypto` describes, and any scheme).

### Part B: the model of rule set 1, and what it is held to the Rust by

The rest of the frame rules is proven on **a model, not on the translated Rust**. `OstiaFramesProved/Model.lean` is an executable model of rule set 1 in plain Lean (natural numbers, lists, no dependency):
`APPROVE` (`decideApprove`), the frame loop (`beginFrame`, `endFrame`, `Loop.finish`), the adapter that drives it (`applyEv`, `runFrame`, `runFrames`, `runTx`), the start checks, the gas
anchors, the fee budget and the settlement (`anchorsOf`, `feesOf`, `settleOf`, `runWhole`), the signature hash's preimage as the pieces the Rust hashes (`sigPiecesC`, `preimage`) and the
check of a verifier (`checkClaim`, `verifyClaim`, over a `Scheme`: a precompile and the lengths of its key and signature). It is a trusted file (`TRUSTED`): a reviewer reads it against EIP-8141 as pinned and `guest/frames-proved/src`. The model is held to the
Rust in one way: **the vector file `guest/frames/vectors/frames-model.json`**, which `OstiaFramesProved/Vectors.lean` writes from the model (`lake env lean --run`, compared byte for byte by
`check.sh vectors`) and `guest/frames/tests/model_vectors.rs` replays through `ostia-frames-proved`: the 1,920 rows of the `APPROVE` table, 215 frame-loop scripts driven as the model's adapter drives the
loop (the same `begin_frame`, events, `end_frame`, restore of a failed frame and of a failed batch, and what the loop reports after every frame), 16 fee and settlement cases (the anchors, the fee budget,
the settlement), 16 transactions' preimages (the pieces joined, byte for byte) and 28 verifier cases (the two rows' schemes and one that no row has, with a test keccak and a test check of a precompile that the tool and the test define the same way). `PINS`
records the file's SHA-256 (`FRAMES_MODEL_VECTORS_SHA256`), which `tests/static.sh` checks. A difference between the model and the Rust shows as a failed replay; nothing proves the two equal.

The pinned statements (`OstiaFramesProved/Challenge.lean`, names under `ostia_frames_proved.Model`), in words:

- **L2a, approval.** A SENDER frame runs only when the sender is approved (`sender_frame_needs_approval`, `sender_frame_runs_only_after_approval`). Every grant of `APPROVE` moves the approval forward
  (`approve_grant_moves_forward`); a frame whose flags have no scope bit can never be approved (`approve_needs_a_scope_bit`), and the static rule `ApproveScopeInBatch` gives that to every frame of an atomic
  batch (the hypothesis `NoScopeInBatch` of the run theorems). After any prefix of a run, the next frame leaves the approval at least as it was (`approval_moves_forward`), keeps a payer once set
  (`payer_never_changes`), takes its approval with it when it fails (`failed_frame_takes_its_approval`) and changes nothing when it is skipped (`skipped_frame_changes_nothing`). A transaction that
  ends with no payer is `NoPayer` (`finish_bad_iff`, `finish_ok_iff`), and one the run accepts has exactly one payer, an approved sender and `max_cost` taken from that payer (`valid_tx_has_exactly_one_payer`).
- **How the adapter may call `set_approval`.** `FrameLoop::set_approval` is a public setter in the Rust. The model fixes its use (`applyEv`): the adapter commits the grant `APPROVE` returned, and only
  when the new-account gas was paid, or it restores a value the approval held earlier in the same frame (an enclosing call reverted). It restores the sender's nonce, the sender's creations and
  what was taken from the payer with it. The theorems hold for that use; whether an adapter calls it that way is the adapters' rules (design 5.6), covered by the vectors and the differential run.
- **L2b, the signature hash.** The preimage is `0x06 || rlp(tx')` written as the pieces `preimage::build` makes, joined in order. It is injective on every covered field
  (`preimage_is_injective_on_covered_fields`: chain id, nonce, sender, each frame's mode, flags, target, limits, value and data, or for a proof frame its claim and the length of its proof, the fees and
  the blob list), and the proof's bytes past the claim are not in it (`preimage_ignores_proof_bytes`). The proof builds a prefix code of RLP headers, strings and lists. Collision resistance of keccak is
  a premise about the two specific preimages and nothing else: `sig_hash_binds_every_covered_field` ends in `∨ CollisionIn H (preimage t) (preimage t')`, never in injectivity of the hash, and
  `collision_premise_is_neither_empty_nor_always_true` shows the premise is false for an injective hash and true for a constant one.
- **L2c, the nonce.** The start check accepts exactly when the chain id and the nonce are the expected ones (`start_check_iff`). An `APPROVE` raises the sender's nonce by one exactly when it sets the payer from
  none, and by nothing otherwise (`approve_event_nonce`, `payment_grant_sets_payer_once`, `other_grants_keep_payer`). A valid transaction ends with the start nonce plus one for the payment plus one for each account
  the sender created (`valid_tx_has_exactly_one_payer`): the deploy case is signed at 0, the CREATE2 makes 1 and the payment 2 (`deploy_nonce_zero_one_two`). The nonce is never below its start value
  (`nonce_never_below_start`) and does not fall between frames when no batch is open (`nonce_does_not_fall_outside_a_batch`; inside a batch a failure returns it to the batch's start). After a valid transaction the
  same signed transaction fails the start check on every chain (`signed_transaction_is_included_once`).
- **L2d, gas and payer.** The fee budget adds up and `max_cost` is never above `max_fee` (`fee_budget_adds_up`); the settlement adds up, base fee paid, priority fee paid and refund being exactly `max_cost`
  (`settle_adds_up`); a transaction pays at least its intrinsic cost, since the calldata floor is never below it, and at most `max_gas` (`gas_used_at_least_intrinsic`); after the fee budget is accepted the
  settlement is never `Overflow` (`settle_never_overflows`) and, once the anchors fit 64 bits and the fee fields 256, every amount of it does (`settle_fits_machine_words`); only the payer is charged, the base fee
  and the priority fee paid and never more than `max_fee` (`only_the_payer_is_charged`), and an invalid transaction moves no value (`invalid_moves_no_value`).
- **L2e, the verifiers.** A claim to a protocol verifier holds exactly when the proof has the scheme's length (its key length and its signature length: 5,261 or 7,219 bytes for the two rows today), the gas after the entry
  access covers the configured gas, the keccak of the proof's first `key_len` bytes is the key, and the scheme's precompile accepts the message under that key and the rest of the proof (`check_claim_iff`, and on the input
  `key || msg || proof` `verify_claim_iff`). Keccak and the check are the fields of a structure, `Crypto`, so the theorems hold for every function that fills them and every scheme.

**Not proven yet (Lean follows the Rust, in PRs of its own):** the 32 statements above are about the model, not about the translated Rust. What is proven on the Rust is the 256-bit arithmetic, `fees` and the seven
single-function refinements listed before Part B. Not yet proven: the refinement of the other decisions of the Rust to the model, that is `approve`, `settle` and the anchors' loops, `verify_claim` and `preimage::build` (the
translated Rust of these is covered by the vectors above, which tie each to the model); the composition of the refinements, which would carry the statements L2a to L2e (approval, the signature hash's preimage, the nonce, gas
and payer, the verifiers) from the model to the translated Rust; and, with it, L1 (the model as the Rust's equal, which today is the vector replay and the seven refinements) and L3 (the vectors as a proof). Nothing here
claims more than the statements pinned in `Challenge.lean`. Also outside the proofs: the table of verifiers and `Env` in `ostia-frames/src/claims.rs`, which map a row to its scheme (the lengths are the precompile crate's `sizes`) and call
`ostia_mldsa::run` through `precompile_accepts` (the real-signature tests `tests/verifiers.rs` and `tests/verifiers87.rs` and the vectors `claims65.json` and `claims87.json` hold it); the static rules (`checks.rs`: the model takes
`ApproveScopeInBatch` as a hypothesis); the codec; the settings; and what the two engines' adapters do with the pieces (the vectors and the differential run).

`invalid_moves_no_value` holds by the model's definition of `ledger` (it is `0` for every invalid result): it is not a property of a run, and it makes no claim about the engines. What holds an engine to it is a rule outside this crate
and outside the proofs: an `Err` of these rules means the transaction is invalid (`error.rs`), and an invalid transaction makes its block invalid, so it is never applied and moves no value.

**Assumed for Part B**, beside Part A's: (1) keccak is collision resistant, as a premise about the two inputs of one theorem (`CollisionIn`), never as injectivity of the hash and never as a clause that
holds for every hash; (2) the checks of the precompiles are an opaque function (`Crypto.verify`): libcrux-ml-dsa 0.0.12 is not re-proved, and nothing is assumed about what they compute; keccak is
opaque in the same way (`Crypto.keccak`, `sigHash`'s `H`); (3) the Lean kernel, Charon and Aeneas, as for Part A; (4) the translation: the Rust that the node and the guest run is the crate that is
translated, and the model is held to it by the vectors only; (5) **EIP-6780**: an account created and self-destructed in the same transaction is deleted, so its nonce goes back to 0, the one way the EVM lets a
nonce fall. The nonce theorems assume the sender does not do this (the model has no such event): an account whose code can self-destruct in the transaction that creates it could have that transaction
replayed. The test account has no `SELFDESTRUCT`.

The translation asks for six functions of the Rust standard library that Aeneas's library does not model: `Clone`, `Default`, `PartialEq` and `Debug` of `Option`,
`PartialEq::ne` of `bool` and the formatting of a field-less enum. `OstiaFramesProved/FunsExternal.lean` models them (they are reached only through the derived
traits of the crate's types, and no decision calls one) and is pinned in `TRUSTED`.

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

## What is proven: the fold's slots, accumulator and checks

`fold/acc/src/lib.rs` (SHA-256 in `OstiaFold/SOURCE`) is the code that the fold's reference runs (`fold/SPEC.md` sections 3 and 6 to 9): a leaf's 64 public slots (`leaf_slots`), one step of the
accumulator (`step`), the accumulator of a window (`accumulator`), the circuit's two templates as functions (`normalize` and `aggregate`), the outputs of a fold (`outputs`, `window_outputs`) and the verifier's
check of a folded proof (`check_window`). It is a crate of its own, `zk-fold-acc` (`fold/acc`), which holds that file and nothing else, so that nothing compiled with it can change what it means: no features, no build
script (`build = false` in its `Cargo.toml`, which `TRUSTED` pins with its `Cargo.lock`), edition 2021, literal array lengths, no macro (`tests/static.sh` checks each). `zk-fold` depends on it and re-exports it, so the
fold's other files, the sidecar and the explorer's browser module build the same code. The hash is a parameter, as it was: `step`, `accumulator`, `window_outputs`, `normalize` and `check_window` take any `F: Family + ?Sized`
(a `&dyn Family` still goes in), and the proofs are about every family that returns for every input.

Moving the code was a small refactor, with the same behaviour: the iterators and closures became loops over an index (the translation of `Iterator::zip`, `all`, `any` and `core::array::from_fn` would have been the
proof's trouble, not the code's), `[u64; STEP_INPUT]` became `[u64; 68]`, `accumulator` stopped going through `prefixes` (which stays in `zk-fold`, as does `key_words`: neither is proven), and the 64 slots are made
from one function of the position (`leaf_byte`) instead of a byte array. `fold/tests/acc_equiv.rs` keeps the code as it was, a copy of each function written with the iterators, the closures and the `&dyn Family`, and
requires the code in use to give the same answer on 3,000 generated cases for each of two families (ZisK's BLAKE3 and a stand-in), with the values at the edges of the field and of `u64` (`0`, `p - 1`, `p`, `p + 1`,
`u64::MAX`), windows of 0 to 9 blocks, pairs of outputs that join and pairs in which one part of the join is moved by `p` or to another value, and, for `check_window`, the fold of a window with up to three outputs changed,
other keys, shorter windows and arbitrary outputs: the same value, or the same refusal.

`OstiaFold/Spec.lean` states what each must be, over natural numbers (a run of elements is a `List Nat`; the hash is `Spec.Hash`, a function from a run to four, and the proofs hold for any family `inst` that
`Spec.Computes inst fam H`: for every input it returns, and the four words it returns are `H` of the input; that is all that is assumed of a family). `OstiaFold/Proofs.lean` proves the code equal to it for every input.

```lean
theorem leaf_slots_spec (h : Array Std.U8 32#usize) :
    zk_fold_acc.leaf_slots h ⦃ r => Spec.nums r = Spec.slots (Spec.hashBytes h) ⦄
theorem step_input {F : Type} (inst : zk_fold_acc.Family F) (fam : F) (acc : Array Std.U64 4#usize) (sl : Array Std.U64 64#usize) :
    ∃ input : Slice Std.U64, zk_fold_acc.step inst fam acc sl = inst.linear_hash fam input ∧
      input.val.length = 68 ∧ (∀ x ∈ input.val, x.val < Spec.P) ∧ input.val.map (·.val) = Spec.stepInput (Spec.nums acc) (Spec.nums sl)
theorem accumulator_spec ... :
    zk_fold_acc.accumulator inst fam hs ⦃ w => Spec.nums w = Spec.acc H (Spec.windowBytes hs) ⦄
theorem accumulator_injective ... (hcol : Spec.NoCollision H (Spec.stepInputs H (Spec.windowBytes hs1)) (Spec.stepInputs H (Spec.windowBytes hs2)))
    (hz : Spec.NoZeroPreimage H (Spec.stepInputs H (Spec.windowBytes hs1) ++ Spec.stepInputs H (Spec.windowBytes hs2)))
    (heq : zk_fold_acc.accumulator inst fam hs1 = zk_fold_acc.accumulator inst fam hs2) : hs1.val = hs2.val
theorem check_window_spec ... : zk_fold_acc.check_window inst fam o hs vk root ⦃ r =>
      r = Spec.checkWindow H (Spec.nums o) (Spec.windowBytes hs) (Spec.nums vk) (Spec.nums root) ⦄
theorem check_window_accepts ... : zk_fold_acc.check_window inst fam o hs vk root ⦃ r =>
      (r = core.result.Result.Ok () ↔ Spec.Accepts H (Spec.nums o) (Spec.windowBytes hs) (Spec.nums vk) (Spec.nums root)) ⦄
theorem leaf_not_fold ... : zk_fold_acc.check_window inst fam s hs vk root ⦃ r => r ≠ core.result.Result.Ok () ⦄   -- s: the slots of any leaf
theorem fold_not_leaf ... : o ≠ s                                                                                   -- o: a fold of a window; s: the slots of any leaf
theorem aggregate_spec (a b : Array Std.U64 64#usize) :
    zk_fold_acc.aggregate a b ⦃ r => Spec.mapNums r = Spec.aggregate (Spec.nums a) (Spec.nums b) ⦄
theorem aggregate_accepts (a b : Array Std.U64 64#usize) :
    zk_fold_acc.aggregate a b ⦃ r => ((∃ o, r = core.result.Result.Ok o) ↔ Spec.Joins (Spec.nums a) (Spec.nums b)) ⦄
theorem circom_normalize (H : Spec.Hash) (publics free : List Nat) (hpc : ∀ x ∈ publics, x < Spec.P) (hfc : ∀ x ∈ free, x < Spec.P) :
    Spec.Circom.normalizePublics H publics free = Spec.normalize H publics free Spec.Circom.programVk Spec.Circom.rootC
```

(The 17 statements are in `OstiaFold/Challenge.lean`; `normalize_spec`, `window_outputs_spec`, `step_spec`, `acc_injective`, `aggregate_count` and `circom_aggregate` are the others.) In words, for every family that returns, every
window of block hashes and every outputs:

1. **The slots** are exactly `0x20 ‖ h ‖ zeros`, 256 bytes, packed four to a slot, little-endian, 64 slots (`leaf_slots_spec`, `Spec.slots`).
2. **A step** hashes exactly 68 elements, each canonical: the four of the accumulator and the 64 slots, each reduced below `p` (`step_input`); and it is `H` of that run (`step_spec`).
3. **The accumulator** of a window is `acc_i = H(acc_(i-1) ‖ s(h_i))` from `ACC_0` (`accumulator_spec`).
4. **F1a, the accumulator binds the window.** Two windows with one accumulator are the same window, in the same order, with the same count and the same hashes (`accumulator_injective`, from `acc_injective`),
   unless the premises about the inputs of the two windows' steps fail. The collision resistance is a premise about those inputs and no others: `NoCollision H A B` says that no two different inputs, one of `A` and one of
   `B`, have the same hash in the field, where `A` and `B` are the 68-element inputs that the two windows' steps actually hash (`Spec.stepInputs`), and `NoZeroPreimage` says that none of them hashes to `ACC_0`
   (the count is bound through that: two windows of different lengths with one accumulator would give an input that hashes to `ACC_0`, `fold/SPEC.md` section 6). It is not injectivity of the hash, which no hash of four
   words has, and it is not "there is no collision", which is false of every hash with 256-bit outputs: `acc_injective` is vacuously true of neither. For the same window twice both premises hold of any hash that is injective in the field on the hashed inputs and sends none of them to `ACC_0`; for
   BLAKE3, a failure of either would name a collision of two of those inputs or a preimage of `ACC_0`.
5. **F1a, what `check_window` accepts**: it returns what `Spec.checkWindow` says, the six checks in order with the refusal of the first that fails (`check_window_spec`), and it accepts if and only if the outputs
   equal the fold of exactly that window under the pinned keys, in the field: at least two blocks, every output after the layout zero, the program key and the root the keys given, the count the number of blocks, the first
   accumulator `ACC_0` and the last the window's accumulator (`check_window_accepts`, `Spec.Accepts`).
6. **A leaf is never read as a fold, and a fold never as a leaf**: the slots of any leaf are refused by `check_window` for every window and every pair of keys (`leaf_not_fold`: the first accumulator `ACC_0` has
   word 0 equal to 0, and a leaf's word 0 is at least `0x20`), and the outputs of a fold of a window are never the slots of a leaf (`fold_not_leaf`). This is the layout; the recurser's flag (1 for a leaf, 0 for a fold) and its
   check of the domain are the circuit's, tested in `fold/tests/recurser.rs` and `fold/tests/real_fold.rs`.
7. **F1b, `aggregate`** accepts only when the first part's last accumulator is the second's first and the two have the same program key and root, in the field (`aggregate_spec`, `aggregate_accepts`); the result starts
   where the first starts, ends where the second ends and has the first's keys; and the count is the sum of the two counts in the field: exactly their sum when it is below `p`, wrapping past `p` only there
   (`aggregate_count`).
8. **7b, the circuit's two templates.** `Spec.Circom.normalizePublics` and `Spec.Circom.aggregatePublics` are `fold/circuits/normalize.circom` and `fold/circuits/aggregate.circom` written out in Lean (the 68 hashed
   inputs, the constants `PROGRAM_VK` and `ROOT_C`, the four constraints of each kind, the 17 outputs and the sum in the field). For every inputs that are field elements they compute what the Rust reference computes
   (`circom_normalize`, `circom_aggregate`). A change to either circom file fails `tests/static.sh` until the transcription is read against it and `OstiaFold/CIRCOM` is made again. The same functions write the vectors:
   `OstiaFold/Vectors.lean` makes `fold/vectors/acc-lean.json` from the spec and the transcription, with a BLAKE3 of its own, and `fold/tests/lean_vectors.rs` replays it against the code over ZisK's BLAKE3: the 13
   inputs that `fold/tests/circuit_check.sh` runs through the circuit's hash (both tests build them with one function, `circuit_inputs` in `fold/tests/common/mod.rs`, and the replay requires the file's cases to be those), the leaf slots, windows of 0 to 8 blocks, `normalize` on those inputs
   and on an accumulator written with a value at or above `p`, 20 joins and refusals of `aggregate` (every word of the keys, values moved by `p`, a count that wraps) and 22 cases of `check_window`.

What is **not** proven here, and what the work found:

- The hash. `zk-fold`'s BLAKE3 (`Blake3_8::linear_hash` of ZisK's fields crate) is not translated: the theorems are about every family that returns, and `fold/tests/family.rs` and `fold/tests/vectors.rs` check that it is the
  definition of `fold/SPEC.md` section 5. The step's input is proven to be 68 canonical elements; that BLAKE3 returns for them is the premise `Spec.Computes`.
- `key_words`, `key_bytes` and `prefixes` (they stay in `zk-fold`), the plan of the folds (`fold/src/plan.rs`), the CLI, and the recurser's own checks.
- `Spec.Circom.normalizePublics` reads `LinearHash(68, 2, 1)`, the hash the circuit's `normalize` template calls, as the family's `H`. Nothing proves this: `fold/tests/circuit_check.sh` tests it on 13 inputs, and
  `circom_normalize` rests on it.
- That the circuit's templates are what `ZisK`'s recurser runs: `OstiaFold/Spec.lean` transcribes the two circom files, a reviewer reads the transcription against them, and `fold/tests/recurser.rs` and the real
  folds test the circuit itself.
- `check_window` takes `block_hashes.len() as u64`; on a platform where a slice could hold `p` or more elements the count could not match, so a window of that size is never accepted (`Spec.Accepts` asks the count below `p`).
  No bug and no gap in the tests was found: the old and new code agree on every generated case, and the Lean vectors agree with the code on every case.

## What is trusted, and what is not proven

- **libcrux-ml-dsa 0.0.12.** `verify` is not proven: `FunsExternal.lean` models `ml_dsa_44::verify`, `ml_dsa_65::verify` and `ml_dsa_87::verify` as three
  unspecified functions of their four inputs (`Libcrux.verify44`, `Libcrux.verify65`, `Libcrux.verify87`). That says they return for every input and depend
  only on their inputs; nothing about what they compute is assumed. The key and signature types and their `new` are modelled as the
  wrappers of `[u8; SIZE]` they are (`TypesExternal.lean`). The crate's ACVP and differential tests and the fuzz run below cover `verify` itself, libcrux's own proofs do not (see below).
- **`u64::saturating_mul`**, which Aeneas's library does not model, is modelled in `FunsExternal.lean` as Aeneas models `saturating_add`.
- **`Option<T>`'s `PartialEq::eq` and `Debug::fmt`**, which the derived traits of `Settings` call for its `Option<Level87>` field, are modelled in
  `FunsExternal.lean` (equal contents, and no output, as Aeneas models its own `Debug` helpers), in the namespace `ostia_mldsa` because the sidecar's translation asks for the same two
  functions and `Challenge.lean` loads both targets, where one name cannot be declared twice. No decision of the crate calls either.
- **The models of the Rust standard library in Aeneas's Lean library** (`saturating_add`, `saturating_sub`, `div_ceil`, `split_at`,
  `TryFrom<&[u8]>` for arrays, the integer casts, `Option::ok_or`, `?`), the **translation** by Charon and Aeneas, and the **Lean kernel**.
  Charon reads each proved file as its own pinned nightly rustc sees it in one configuration (no features, the dev profile, for the host), not as the node's, the sidecar's, the guest's or the
  browser module's compiler does in theirs (`ostia-mldsa` with the feature `config`, the release profile, the guest for riscv64, the explorer's browser module for wasm32). `config-scan.py` refuses code
  in the three proved files that is written to mean something else in another configuration (see "What the translation is of"); it does not read the other files that are compiled together with them,
  or the dependencies, and it does not cover other targets. The vector files below, replayed by the crate's tests, are a test of the builds against the spec, not a link between the translation and
  the builds. The width of `usize` is left open in the theorems (32 or 64 bits); that is a property of the model, and the check does not translate for a second target.
- **Cryptography.** Nothing here proves ML-DSA secure or keccak256 free of collisions.
- **Not proven:** the adapters in the node (`node/src/evm.rs`) and the guest (`guest/crates/clients/reth/guest/src/mldsa.rs`) that call `run`: they are tied
  to the spec by replaying the vector files below, not by a proof. Also the settings parser (`src/config.rs`, feature `config`) and the tools in `src/bin/`.

The sidecar proof trusts `OstiaSelect/FunsExternal.lean`, which models two functions of the Rust standard library that the derived
`PartialEq` and `Debug` of `Key` call for its `Option<u64>` field and that Aeneas's library does not model (no decision of `select.rs`
calls either). `Types.lean` and `Funs.lean` of each target are the translation and are never edited by hand.

The fold proof trusts `OstiaFold/FunsExternal.lean`, which models the one function of the Rust standard library that the derived `Debug` of `Refusal` calls and that Aeneas's library
does not model (`Formatter::debug_c_like_enum_write_str`; no decision of `fold/acc/src/lib.rs` calls it), and `OstiaFold/Spec.lean`, which is the spec and also the transcription of the two circom templates:
a reviewer reads the transcription against `fold/circuits/normalize.circom` and `fold/circuits/aggregate.circom` (their SHA-256 are in `OstiaFold/CIRCOM`, which `tests/static.sh` and `check.sh` check, so a
change to either file is a change the reviewer has to read the transcription against).

The hash chain model's trusted files are `OstiaChain/Spec.lean` (the model: a reviewer reads it against `Chain.daml`) and `OstiaChain/Challenge.lean` (its theorems), and
`OstiaChain/Vectors.lean` ties the model to the templates (its SHA-256, which is computed from the first primes and checked against the two standard test messages at every run,
and the traces); the validator proof trusts `OstiaValidator/Spec.lean` (the model and `step`: a reviewer reads it against `PqValidator.sol`) and `OstiaValidator/Challenge.lean`, and the vectors
are what holds it to the contract. Neither has a translation or an `axioms.txt`: the comparator below judges every theorem of all five targets, and permits Lean's three standard axioms only.

## How the statements are checked

A reviewer reads the statements and what they use, never the proofs. What a reviewer reads is pinned:

- `OstiaMldsa/Challenge.lean`, `OstiaSelect/Challenge.lean`, `OstiaValidator/Challenge.lean`, `OstiaChain/Challenge.lean`, `OstiaFold/Challenge.lean` and `OstiaFramesProved/Challenge.lean` state the theorems above (12, 13, 12, 20, 17 and 47), each under
  the name it has in its `Proofs.lean`, with `sorry` as the proof, and `OstiaSelect/Challenge.lean` defines `mapNat`, which `select_fold_spec` uses. Each imports
  only its `Spec.lean` (which imports the translation and the models), so nothing of a `Proofs.lean` is loaded while a statement is read.
  `Challenge.lean` imports the five. (`inv_reachable` of the chain model, the invariant its other theorems are proved from, is not one of the twenty: it is how the proofs are made.)
- `formal/TRUSTED` holds the SHA-256 of those files and of the rest of what decides the verdict or tests the checker:
  - the toolchain and the Lake configuration: `lean-toolchain`, `lakefile.toml`, `lake-manifest.json`, `comparator.json`, `Challenge.lean`;
  - the list of the files of `formal/` (`FILES`, below) and the scripts and the workflow that decide the verdict and test the checker:
    `guard.sh`, `check.sh`, `translate.sh`, `sandbox.sh`, `config-scan.py`, `CONFIG` (the lines of the proved files that `config-scan.py` excuses), `tests/guard.sh`, `tests/attacks.sh`, `tests/sandbox.sh` and `.github/workflows/formal.yml`;
  - what the translation is made from and by (and, for the frame rules, `guest/frames-proved/Cargo.toml` and `Cargo.lock`): `TRANSLATOR` (the translator's pins: the Aeneas release, the SHA-256 of its bundle, the Charon commit and the
    Rust nightly Charon runs on), the select crate's `Cargo.toml`, `Cargo.lock` and `src/lib.rs` (the file that points at `sidecar/src/select.rs`),
    and `guest/mldsa/Cargo.toml`, `guest/mldsa/Cargo.lock`, `fold/acc/Cargo.toml` and `fold/acc/Cargo.lock` (the crates' manifests, which name a build script, features and targets, and the packages
    each is translated with, by version and checksum). These are the only files of the three crates, with `guest/mldsa/src/lib.rs`, `sidecar/src/select.rs` and `fold/acc/src/lib.rs` (the `SOURCE` files), that `translate.sh` copies; `translate.sh` checks the copies against these hashes before it fetches or runs anything;
  - everything under `tests/attacks/` (the samples and the fixtures of the three tests);
  - each `Spec.lean` (the six of them), `OstiaFramesProved/Model.lean` and the models (`OstiaMldsa/TypesExternal.lean`, `OstiaMldsa/FunsExternal.lean`, `OstiaSelect/FunsExternal.lean`, `OstiaFold/FunsExternal.lean`, `OstiaFramesProved/FunsExternal.lean`).

  `tests/static.sh` and `check.sh` check it without any Lean tool, so a change to any of them is a change to `TRUSTED` in the same diff.
  What is **not** pinned is what the proofs and the vectors are made of: `Proofs.lean`, `Solution.lean`, `Vectors.lean`, the `SOURCE` files
  (checked against the Rust instead), `Types.lean` and `Funs.lean` (the translation: checked byte for byte against a fresh translation, made in a
  sandbox, from files that are the pinned ones, before anything is built, and checked to name the proved file in every `Source:` comment, below), this file and `tests/static.sh`. A pull request runs the scripts it carries, so the pin does not stop a change to them: it
  makes the change visible in `TRUSTED`, where the reviewer reads it. After reading the change, update the list and then `TRUSTED` with
  `git ls-files formal | LC_ALL=C sort > formal/FILES` and
  `sha256sum $(sed 's/^[0-9a-f]*  //' formal/TRUSTED) > formal/TRUSTED.new && mv formal/TRUSTED.new formal/TRUSTED` (from the repository root;
  `tests/static.sh` requires the list and its order). `tests/static.sh` also requires `comparator.json` to name exactly the theorems the
  five challenge files state and to permit only the three axioms below, and the challenge files to import only their `Spec.lean`.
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
  - a **`.cargo/config.toml`** (or `.cargo/config`) in `guest/mldsa`, `guest`, `formal/select-crate`, `fold/acc`, `fold`, `formal` or the repository root, the folders cargo would read
    it from if it ran in them (it can name a rustc wrapper, a linker or a runner, or replace the registry); `translate.sh` does not copy one, so none reaches cargo either way;
  - a translation that names another file than the proved one: every `Source:` comment in `Types.lean` and `Funs.lean` of a target that is about the crate
    itself must name `src/lib.rs` (`OstiaMldsa` and `OstiaFold`) or `src/../../../sidecar/src/select.rs` (`OstiaSelect`), and the others only the Rust standard library
    (`/rustc/library/...`) and `libcrux-ml-dsa` 0.0.12; each `SOURCE` file must name `guest/mldsa/src/lib.rs`, `sidecar/src/select.rs` or `fold/acc/src/lib.rs`, and `OstiaFold/CIRCOM` must name exactly `fold/circuits/normalize.circom` and `fold/circuits/aggregate.circom`. So a crate wrapper
    that points at a frozen copy of the file shows in the comments, even where a translation was made again from it and `TRUSTED` with it. The comments do not show a
    `Cargo.toml` that names a build script or turns on a feature: those are kept out by `translate.sh`, which copies each crate's `Cargo.toml` only if it is the file `TRUSTED` pins (below).

  `tests/guard.sh` requires each way round it to be refused, by `guard.sh` and by both parts of `check.sh`, before anything is fetched
  (fixtures in `tests/attacks/repo/`), and requires a change of any file of the translation that `TRUSTED` pins to be refused as a changed trusted file.

The checker is `lake comparator`, part of the pinned Lean release (4.36.0, commit `611c117b`, `FORMAL_LEAN_VERSION`, `FORMAL_LEAN_COMMIT` and
the release's SHA-256 in `PINS`), which the Lean developers made to judge an untrusted proof against a trusted statement. With
`comparator.json` it:

1. builds `Challenge` in a sandbox (`bwrap`: the root read-only and `/home`, `/root`, `/tmp`, `/run` and `/var` covered with an empty tmpfs, the project read-only except `.lake`, no
   network, every namespace unshared), then `Solution` (`Solution.lean` imports the five `Proofs.lean`) in a second one, and exports each with the release's `leanexport`, as plain
   kernel terms. Its own process never loads an `.olean` built from the project. In CI no `Proofs.lean` has been built when
   `Challenge` is, so none of its instances, notations, elaborators, attributes or code is in scope there;
2. for each of the 114 theorems, requires the constant in the solution to be a theorem with the challenge's name, universe parameters and
   type, compared as kernel terms (no elaboration), and every constant that type uses (the spec, the translation, Aeneas's library,
   Mathlib, down to the kernel's built-in constants) to be the same declaration in both exports, definitions included (so `mapNat` in
   `Proofs.lean` must be the one in `OstiaSelect/Challenge.lean`);
3. collects the axioms each theorem's proof uses, through every constant it depends on, and rejects any but `propext`,
   `Classical.choice` and `Quot.sound` (`sorry` is the axiom `sorryAx`);
4. replays the solution's export through Lean's kernel (`leanchecker`) and, with `--paranoid`, through the five other checkers the
   release bundles (`leanchecker-paranoid`, `lean4lean`, `nanoda`, `con-leche`, `con-ron`); each theorem and every declaration it depends
   on is checked again, and every checker must accept. So a declaration that entered the environment without the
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
3. the three crates are translated again (`translate.sh`, below: from a fresh copy of each, made of its pinned files only, after `config-scan.py` has read the three proved files) and the committed `Types.lean` and `Funs.lean` of each target are required byte for byte, so the
   files the build of `Challenge` compiles are what the pinned tools make of the pinned Rust. Nothing has been built by Lake yet;
4. `lake exe cache get` fetches Mathlib's build cache (the one Lake call outside the sandbox, with no `.lake` and no `lakefile.lean` present);
5. `lake comparator` builds `Challenge`, then `Solution`, each in the sandbox: the verdict. Of the files built before it, none is outside `TRUSTED`
   except the translation of step 3 and Mathlib's cache; no `Proofs.lean` is built or loaded;
6. `tests/guard.sh`, `tests/attacks.sh` and `tests/sandbox.sh` test the guard, the checker, and the translation: that no file a pull request controls reaches cargo, and the sandboxes.

**What the translation is of.** Three files, in one configuration: `guest/mldsa/src/lib.rs`, as the crate `ostia-mldsa` made of its pinned `Cargo.toml`, `Cargo.lock` and that file, `sidecar/src/select.rs`,
as a crate of `formal/select-crate` made of its pinned files and that file, and `fold/acc/src/lib.rs`, as the crate `zk-fold-acc` made of its pinned `Cargo.toml`, `Cargo.lock` and that file, each built by Charon with no features, in the dev profile, for the host. The builds that run the code are others:
the node and the guest build `ostia-mldsa` with the feature `config`, in the release profile, and the guest for riscv64; the sidecar builds `select.rs` in the release profile with its own
features, as a module among the sidecar's other files, and the explorer's browser module builds it for wasm32; `zk-fold-acc` is built as a dependency of `zk-fold` (the sidecar and the explorer's browser module link that one), in the release profile and for wasm32, with no other file in its crate. A `#[cfg(feature = "config")]` branch in `verify`, a `#[cfg(not(debug_assertions))]` or a `#[cfg(target_arch = "riscv64")]` one, a `cfg!`, a `debug_assert!`, an `env!` or an `include_str!` is invisible
to the translation and yet changes what the builds do, and the committed translation would still match byte for byte. So before anything is fetched or run, `translate.sh` runs `config-scan.py` (pinned in `TRUSTED`) on the copy of
`guest/mldsa/src/lib.rs`, of `sidecar/src/select.rs` and of `fold/acc/src/lib.rs` and refuses code that means something else in another configuration: the conditional compilation attributes and macros (`cfg`, `cfg_attr`, `cfg!`, `cfg_select!`), the
profile (`debug_assertions`, `debug_assert*!`, overflow checks), the target (`target_*`, `size_of`, `align_of`, `offset_of`, native byte order, inline assembly, feature detection), the build environment (`env!`, `option_env!`, `file!`,
`line!`, `column!`, `module_path!`), other files (`include*!`), and catching a panic (the node unwinds, the guest does not). It reads Rust tokens, as the compiler does (comments, strings and character literals are skipped, raw
identifiers are read as the names they spell), refuses the names wherever they stand (so `use core::env as e` is refused as well as `env!`), and also reads the raw text for the same names. The only lines it excuses are the ones
`CONFIG` lists, each with the exact line after it: `#[cfg(feature = "config")]` on `mod config;` and on the re-export of its three names (the settings parser, which is not proven, see "What is trusted"), and `#[cfg(test)]` on `mod tests {`;
each only on the top level of the file and at most as often as `CONFIG` has it. With the feature `config` on, the file `src/config.rs` is added to the crate; it is not translated and not read by the scanner.
What is left to the pinned `Cargo.toml` and `Cargo.lock`: the features of the dependencies (libcrux is modelled as external functions, so its own configuration is not covered; see "What is trusted").
Integer overflow is a failure in the translation and wraps in a release build; the theorems say that no input overflows (the `⦃ ⦄` form above), so a release build never takes the path where the two differ.

What the check guarantees, then: the committed translation is what a fresh translation of the three pinned files makes, in the one configuration above, and the proofs are about that translation. The scanner
keeps the three files themselves free of the constructs listed. What the check does not cover today: the other files that are compiled together with the proved files in the builds that run them (`src/config.rs`
with the feature `config`, the other files of the sidecar), and targets other than the host, among them the guest's riscv64 build and the browser module's wasm32 build. So the proofs are statements about the
three files as translated, in that configuration; they are not yet a statement about everything those builds run. Narrowing that scope is planned work.
`tests/sandbox.sh` tries each construct above in each of the three files (a throwaway copy, with `SOURCE` made again, where the committed translation would still match), and the scanner's own cases.

**What runs before the verdict, and where.** Charon runs `cargo` on each crate, and cargo runs code: the crate's own build script (`build.rs`, or the file a `build = "..."` in
its `Cargo.toml` names), the build scripts and procedural macros of its dependencies (`libcrux-macros` and the build scripts of the others), and the programs a
`.cargo/config.toml` names. So `translate.sh` lets no file a pull request controls reach cargo, and runs what does run in a sandbox:

- **Only pinned files reach cargo.** Each crate is translated from a fresh copy made of its `Cargo.toml` and `Cargo.lock` (SHA-256 in `TRUSTED`), its `src/lib.rs` and, for the select crate,
  `sidecar/src/select.rs` (SHA-256 in the `SOURCE` files). The copy is checked against those hashes before anything is fetched or run. A `build.rs`, a `.cargo/config.toml`, a
  `rust-toolchain` file or any other file of the crate's folder is not in the copy, and a changed `Cargo.toml` (one that names a build script, or another source, or a feature) is not
  the pinned one and is refused. The `src/bin` and `benches` files that `guest/mldsa/Cargo.toml` names, which cargo wants to see, are empty stand-ins made by `translate.sh`.
- **Each crate has a `CARGO_HOME` and a target folder of its own**, new and empty; nothing is shared between the crates or with the user's `~/.cargo`. `cargo fetch --locked` runs
  outside a sandbox, in the copy: it reads `Cargo.toml` and `Cargo.lock`, downloads the locked packages (by version and checksum) and runs no code of any package.
- **Charon runs in a sandbox of its own** (`sandbox.sh`, built like the sandbox of `lake comparator`, whose build, export and kernel steps cover `/home`, `/root`, `/tmp`, `/run` and `/var` (`forbiddenPaths` in `Lake/CLI/Check.lean`; only its dependency resolution, which has the network, is not in a sandbox): the root read-only, `/home`, `/root`, `/tmp`, `/run` and `/var` covered with an empty
  tmpfs, so the Docker socket in `/var/run` and the user's session bus in `/run/user` are not there; every namespace unshared, so no network and no process of the machine is seen; a new
  session; a cleared environment; it dies with its parent). It reads the copy, the Aeneas bundle, the Rust toolchain and the folder of `cargo`, all read-only, and writes its crate's
  `CARGO_HOME`, target folder and temporary folder, and one folder for its LLBC file. It does not see the output folder, the repository, the pinned tools or the other crate's folders.
- **Aeneas runs alone in a second sandbox of the same shape**: it reads the LLBC file, writes a folder of its own, and sees nothing else. `translate.sh` then checks the
  externals Aeneas asks for and copies `Types.lean` and `Funs.lean` (regular files) into the output folder, and `check.sh` compares those with the committed ones and copies
  nothing into `formal/`.

What still runs in Charon's sandbox is the build scripts and procedural macros of the dependencies that the pinned `Cargo.lock` locks, and Charon with its Rust toolchain: that is the part
of the translation that is trusted, as the pinned tools are. A program there can write its own crate's `CARGO_HOME`, target folder and LLBC file, and so can change the LLBC file
Aeneas reads; it cannot reach the repository, the pinned tools, the output folder, another crate's folders, `HOME` or any socket of the machine.

`tests/sandbox.sh` tests both. Its first part puts the fixture `tests/attacks/repo/MldsaBuildScript.txt`, a program that tries every attempt below, where a pull request could put code that
cargo runs, in a throwaway copy of the repository: as a `build.rs` in `guest/mldsa`, as a build script that a changed `Cargo.toml` names with `build = "..."`, and as a build script with a changed
`src/lib.rs` (and its `SOURCE` made again) and a background process that rewrites the translation with the committed files. The fixture must never run, the `build =` copy must be refused
as a `Cargo.toml` that is not the pinned one, and the translation of the changed file must be what the changed file makes, not the committed one. The second part builds the fixture as a
program and runs it in the sandbox of Charon and in the sandbox of Aeneas: it tries to write `formal/lakefile.lean`, `formal/Challenge.lean` and `guest/mldsa/src/lib.rs` of the throwaway
copy, a `lake` of a throwaway tools folder, the output folder (with a background writer), a `config.toml` in the `CARGO_HOME` of the other crate, `HOME`, `~/.cargo` and `~/.rustup`; to reach the
network, the Docker daemon, the user's session bus and sockets that the test makes itself in `/var/tmp` and `/run/lock`; and it writes its own folder, which must work. Every attempt but that
one must be refused, nothing may change outside the sandbox, and the sandbox must show no process of the machine.

The vectors run in a job of their own on another machine and give no verdict on the proofs: `check.sh vectors` runs `guard.sh`, checks `TRUSTED` and the `SOURCE` files,
and builds the five specs (outside `TRUSTED`) and runs the `Vectors.lean` files, none of it in a sandbox. That job catches only an honest mistake (a vector file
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
  `ml_dsa_generic.rs` (where `verify` and `verify_internal` are), `ml_dsa_44.rs`, `ml_dsa_65.rs`, `ml_dsa_87.rs` (read the same way on 2026-12-09), `encoding/` (`signature`, `verification_key`), `matrix.rs` or `ntt.rs`;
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

`guest/mldsa/fuzz/` is a cargo-fuzz (libFuzzer) target, `verify`: the first byte, modulo 3, picks ML-DSA-44 (0x12), ML-DSA-65 (0x13) or ML-DSA-87 (0x14), then key, signature and message of any
bytes (a short key or signature is zero-padded, so every input reaches libcrux's `verify`). It runs `ostia_mldsa::run` and requires no panic, the gas the crate
computes, an answer of word 0 or 1, and out of gas one gas short. It is built with debug assertions and overflow checks on, which the deployed builds do not have: a
finding there that only overflows would be a note, not a panic of the precompile.

```
cargo install cargo-fuzz --locked --version 0.13.2
cd guest/mldsa
fuzz/seed.sh /tmp/corpus            # the 72 vectors of vectors/mldsa.json as seeds (needs jq and xxd)
LIBCRUX_DISABLE_SIMD128=1 LIBCRUX_DISABLE_SIMD256=1 cargo +nightly-2026-11-25 fuzz run verify --debug-assertions /tmp/corpus -- -max_total_time=1200 -max_len=16384
```

Record of the runs, made before ML-DSA-87 was added, when the target covered the first two levels (2026-12-08, on a 16-core Linux build machine, Rust `nightly-2026-11-25`, cargo-fuzz 0.13.2, libfuzzer-sys 0.4.13, libcrux 0.0.12 with the same
`libcrux-*` versions and checksums as `guest/mldsa/Cargo.lock`, the target at commit `9c93e6c`, 46 seeds, `-max_len=16384`):

- Run 1: one worker, 1,201 s, 2,108,655 executions (1,755 per second), 340 units added to the corpus, peak 445 MB. No crash, no timeout, no out-of-memory.
- Run 2: eight workers (`-jobs=8 -workers=8`) from the corpus of run 1, 1,201 s each, 22,562,791 executions in all, the corpus at 721 files. No crash, no timeout, no out-of-memory, no panic or error in any of the eight logs.

This is evidence, not a proof: it shows that these inputs, and the mutations libFuzzer found from the valid vectors, do not panic `verify`.

## Vectors

`OstiaMldsa/Vectors.lean` takes every expected value from `Spec.lean`:

- `check` reads `guest/mldsa/vectors/mldsa.json` (the 72 vectors the node and the guest replay) and checks each entry's gas against the
  spec, that its answer is word 0 or word 1, and that it is word 0 when the input is shorter than the fixed part.
- `edges` writes `guest/mldsa/vectors/mldsa-edges.json`: the gas at edge lengths (0, around the fixed part and a word, up to `u64::MAX`)
  under the live settings with and without ML-DSA-87, all-zero settings and settings next to `u64::MAX`, at `0x00`, `0x11`, `0x12`, `0x13`, `0x14`, `0x15` and `0xff`; and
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
  (`0x00`, `0x11`, `0x15`, `0xff`, and `0x14` where the settings carry no ML-DSA-87) are the stock set's;
- the guest (`guest/crates/clients/reth/guest/src/mldsa.rs`, the same two test names), through the call the precompile makes, and through the factory's EVM
  for the unknown addresses.

The `gas` rows are replayed through the adapters for the 143 rows whose input (at most 1 MiB of zeros) fits in memory: exactly the spec's gas passes and one
less is out of gas. The other 237 rows are not replayed through the adapters: 193 are at unknown addresses (the adapters never charge those; the unknown-address
test above covers them) and 44 have inputs over 1 MiB (lengths up to `u64::MAX`); the crate checks all of them on `gas` itself.
`vectors/mldsa.json` and `vectors/mldsa-edges.json` are each pinned by SHA-256 in `PINS` (`MLDSA_VECTORS_SHA256`, `MLDSA_EDGES_SHA256`); `tests/static.sh`,
the node and guest workflows and the guest's test check them, so no test replays a file that is not the pinned one.

- `OstiaValidator/Vectors.lean` writes `accounts/test/vectors/validator-authority.json` from `Spec.lean` (see the validator section above);
  `accounts/test/Authority.t.sol` replays it with `forge test`, and its SHA-256 is `VALIDATOR_AUTHORITY_VECTORS_SHA256` in `PINS`, which `tests/static.sh` checks.
- `OstiaChain/Vectors.lean` writes `daml/vectors/zk-chain-v1.json` from `Spec.lean`, with the real hash (SHA-256 of the ASCII text, as `T.sha256`): 31 traces and 340 steps, 204 taken and 136 refused
  (23 traces written by hand to keep and break each rule, and 8 from a fixed pseudo-random generator that chooses among what the model says is possible), each a fresh
  chain of the Daml test fixture and a list of choices (blocks with and without a proof hash and blocks the chain refuses, among them blocks whose hash is not 64 lowercase hex digits,
  seats up to the ninth, program keys, party changes, change delays and fold keys, each directly and through the proposal the confirmer accepts, with the log named and not named,
  before and after block N, checkpoints of right and tampered windows, pauses), with, for each, whether the chain takes it and what the chain holds after it (head, hash
  chain, log, seats). The same traces are written as Daml data (`daml/test/src/Zk/ChainModelVectors.daml`, which names the file's SHA-256), and
`daml/test/src/Zk/ChainModelTest.daml` replays every step against the real `ZkChain` and `CheckpointLog` (`daml/test.sh`; CI runs it): the chain must take or
  refuse each step as the model says and hold what it says afterwards. The file's SHA-256 is `ZK_CHAIN_VECTORS_SHA256` in `PINS`, which `tests/static.sh`
  checks (with the Daml data). `OstiaChain/Vectors.lean check` also checks `daml/vectors/hash-chain-v1.json` (a seed and three links) against the model.
- `OstiaFramesProved/Vectors.lean` writes `guest/frames/vectors/frames-model.json` from `Model.lean` (see "What is proven: the frame rules", Part B): the `APPROVE` table, the frame-loop scripts with
  the adapter's events, the anchors, fees and settlement, the signature hash's preimage and the verifier cases (the two schemes of the table, and one that no row has). `guest/frames/tests/model_vectors.rs` replays it through `ostia-frames-proved`, its SHA-256 is
  `FRAMES_MODEL_VECTORS_SHA256` in `PINS` (checked by `tests/static.sh`), and `check.sh vectors` makes it again from the model and requires the committed bytes.

## How to check it

`formal/check.sh` (Linux x86_64, with curl, zstd, git and rustup) does it all, in two parts; CI runs each in a job of its own, on a fresh
machine (`.github/workflows/formal.yml`). The jobs `proof` and `vectors` run on every push to main and on a pull request that touches a path of the workflow's `pull_request` filter (the files listed next; `tests/ci_triggers_static.py` fails if a file pinned by `formal/*/SOURCE`, `formal/OstiaFold/CIRCOM`, `formal/TRUSTED` or `formal/FILES` is outside it). `proof` (about 12 minutes) and `vectors` (about 5) do not run on a draft pull request: they run when the pull request is marked ready and on every push after. A first job
decides whether the change touches `formal/`, `guest/mldsa/`, `sidecar/src/select.rs`, `sidecar/vectors/`, `daml/vectors/`, `daml/test/src/Zk/ChainModelVectors.daml`, `accounts/src/PqValidator.sol`, `accounts/test/vectors/`, `fold/acc/`, `fold/circuits/`, `fold/vectors/acc-lean.json`, `PINS` or the workflow, and if
not both are skipped, which counts as passed. A pull request outside the filter does not start the workflow, so neither job can be a required check unless the filter is taken out.

`formal/check.sh proof` (needs `bwrap`, from the package `bubblewrap`, with user namespaces allowed):

1. requires `formal/` to be the files of `FILES` and nothing else, and the rest `guard.sh clean` requires (above);
2. checks `TRUSTED`, and that `guest/mldsa/src/lib.rs`, `sidecar/src/select.rs`, `fold/acc/src/lib.rs` and `accounts/src/PqValidator.sol` are the files in `OstiaMldsa/SOURCE`, `OstiaSelect/SOURCE`, `OstiaFold/SOURCE` and `OstiaValidator/SOURCE`, and that the two circom templates are the files in `OstiaFold/CIRCOM`;
3. installs Lean 4.36.0, checked by the SHA-256 and the commit in `PINS`;
4. installs the Aeneas release `nightly-2026.12.07-7d2dc39` (Aeneas `7d2dc39`, the commit `lakefile.toml` requires, bundling Charon 0.1.336 `e24d723`) and the Rust
   `nightly-2026-11-25` Charon runs on, each checked against `formal/TRANSLATOR` (the bundle by its SHA-256), translates the three crates again (`formal/translate.sh`: a fresh
   copy of each made of its pinned files only, the locked packages fetched, then Charon and Aeneas each in a sandbox of its own) and requires each `Types.lean` and
   `Funs.lean` byte for byte, and that the externals Aeneas asks for are exactly the ones each target's external files model;
5. fetches Mathlib's build cache (the Mathlib commit is the one Aeneas's Lean library pins, in `lake-manifest.json`);
6. runs `lake comparator --paranoid --config comparator.json` (above): the verdict, on the five targets;
7. runs `formal/tests/guard.sh`, `formal/tests/attacks.sh` and `formal/tests/sandbox.sh`: every attack on the files Lake reads is refused, every sample in
   `tests/attacks/` is rejected for its reason, no file a pull request controls reaches cargo, and a program in the sandboxes of Charon and Aeneas cannot reach the
   repository, the tools, the output folder, another crate's `CARGO_HOME`, the network, or the Docker socket and the session bus of the machine.

`formal/check.sh vectors` requires the same files, checks `TRUSTED`, the five `SOURCE` files and `CIRCOM`, installs Lean, builds the six specs (no proof) and runs
`OstiaMldsa/Vectors.lean check`, then writes the edges file, `sidecar/vectors/select.json`, `accounts/test/vectors/validator-authority.json`, `daml/vectors/zk-chain-v1.json`
and `daml/test/src/Zk/ChainModelVectors.daml` again, and `fold/vectors/acc-lean.json`, each of which must be the committed one, and checks `daml/vectors/hash-chain-v1.json` against the model.

`tests/static.sh` checks the pins, the four `SOURCE` files, the two circom templates (`OstiaFold/CIRCOM`), the hash of the fold's Lean vectors, the manifest of the fold crate, the hash of the validator vectors, the hash chain vector file and its Daml data and the content of
the lines of `Chain.daml` that the model reads, without any tool, so a change to `src/lib.rs`, to `select.rs`, to `fold/acc/src/lib.rs`, to `PqValidator.sol` or to a pinned line of
`Chain.daml` fails the light CI too (for `PqValidator.sol`: read the model again, then update `SOURCE`). After a change to `src/lib.rs`, `select.rs` or `fold/acc/src/lib.rs`: make the translations
again with `OUT=$(mktemp -d); formal/translate.sh <aeneas bundle> "$OUT" && cp -r "$OUT"/Ostia* formal/` (it runs Charon and so cargo only in its sandboxes, from the pinned files),
fix the proofs, update `SOURCE`. A change to `select.rs` that changes what it decides breaks a proof (checked on a changed `covers`: the proof no longer builds). After a change to the hash chain model or its traces:
`lake env lean --run OstiaChain/Vectors.lean json > ../daml/vectors/zk-chain-v1.json`, the same with `daml > ../daml/test/src/Zk/ChainModelVectors.daml`, and the file's
SHA-256 into `ZK_CHAIN_VECTORS_SHA256` in `PINS`. Checked on changes: the proof no longer builds when `Checkpoint` stops checking the record's link, when `Advance` stops checking the block's hash,
or when `SetChangeDelay` is always taken; the Daml replay fails when `Advance` loses its hash check, when `withLog` stops refusing a call that names no log or names one before block N, and when `AddFoldKey`
stops checking the key's block (`hexOfLength 64 b.blockHash` deleted, the old traces still pass); `tests/static.sh` fails when one pinned line of `Chain.daml` is changed in what it says (the old count check did not). After a change to a pinned line of `Chain.daml`: read the model against the change first, and then put the SHA-256 of the lines
(`chain_model_lines` in `tests/static.sh`) into `ZK_CHAIN_SOURCE_SHA256`.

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

ML-DSA core: against 147 lines of Rust code in `src/lib.rs` (comments, blank lines and unit tests left out; 95 before ML-DSA-87): spec 91 lines
(`Spec.lean`), trusted models 92 (`TypesExternal.lean`, `FunsExternal.lean`), pinned statements 48 (`Challenge.lean`), proofs 659 (`Proofs.lean`), vector tool 123 (`Vectors.lean`). The
translation (`Types.lean`, `Funs.lean`) is 581 lines, made by the tools.

Sidecar choice of a key: against 321 lines of Rust code in `sidecar/src/select.rs` (comments and blank lines left out; `lib.rs`, `fold.rs` and
`stark.rs` are 115 lines shorter for it), written in loops without early exit because Aeneas does not translate one: spec 110 lines (`Spec.lean`), trusted model 17 (`FunsExternal.lean`), proofs 792 (`Proofs.lean`), vector tool 138
(`Vectors.lean`, whose 169 lines with comments hold the lists), pinned statements 73 (`Challenge.lean`). The translation (`Types.lean`, `Funs.lean`) is
1,805 lines, made by the tools (most of it the derived `Clone`, `PartialEq` and `Debug` of the types). The translation takes 2 s and
`lake build` of the proofs a few seconds once Mathlib's cache is in place.

Account validator key control: against about 30 lines of Solidity in `accounts/src/PqValidator.sol` that write a key (`onInstall`, `onUninstall`, `replaceKey`,
`replaceKeyFromPointer` and `_set`; comments and blank lines left out; the rest of the contract checks signatures and cannot write): spec 40 lines
(`Spec.lean`), no trusted model beyond it, proofs 81 (`Proofs.lean`), vector tool 96 (`Vectors.lean`, with the lists), the axiom print-out 13. Nothing is translated.
The proofs need neither Mathlib nor Aeneas: they build with Lean alone in a few seconds.

Hash chain model of the Daml chain: against about 2,400 lines of Daml in `daml/src/Zk/Chain.daml` (of which the model reads the choices that set the head, the
keys, the hash chain, the seats and the log, about 300), spec 170 lines of Lean (`Spec.lean`, 260 with comments), proofs 620 (`Proofs.lean`, 720 with comments),
vector tool 380 (`Vectors.lean`, 459 with comments, of which the SHA-256 is 70), the axiom print-out 21. Daml test 210 lines (`ChainModelTest.daml`) and the generated
data. No tool translation is involved: `lake build` of the model and the proofs takes under 10 s on a 16-core machine (nothing here uses Mathlib), and the vector tool
about 2 s, and the Daml test about 2.5 minutes with the rest of the Daml tests.

Fold: against 246 lines of Rust code in `fold/acc/src/lib.rs` (comments and blank lines left out; written in loops and with `[u64; 68]` where the code it came from had iterators, closures and `STEP_INPUT`):
spec 114 lines (`Spec.lean`, 159 with comments; it holds the transcription of the two circom templates), trusted model 10 (`FunsExternal.lean`, 13 with comments), pinned statements 83 (`Challenge.lean`, 112 with comments), proofs 1,024 (`Proofs.lean`, 1,153 with
comments), vector tool 198 (`Vectors.lean`, 251 with comments). The translation (`Types.lean`, `Funs.lean`) is 768 lines, made by the tools.
