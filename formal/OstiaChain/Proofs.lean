-- The proofs about OstiaChain/Spec.lean, checked by the kernel.
-- Nothing here is trusted: `Inv` (what holds in every state a chain can be in) is proved after every choice, and the theorems are read off it.
import OstiaChain.Spec
namespace OstiaChain

section Basic
variable {H : Txt → Txt}

theorem chain_nil (a : Txt) : chain H a [] = a := rfl
theorem chain_cons (a x : Txt) (xs : List Txt) : chain H a (x :: xs) = chain H (link H a x) xs := rfl
theorem chain_append (a : Txt) (xs ys : List Txt) : chain H a (xs ++ ys) = chain H (chain H a xs) ys := by
  simp [chain, List.foldl_append]
theorem chain_snoc (a : Txt) (xs : List Txt) (x : Txt) : chain H a (xs ++ [x]) = link H (chain H a xs) x := by
  simp [chain, List.foldl_append]

theorem chainInputs_snoc (s : Txt) (xs : List Txt) (x : Txt) :
    chainInputs H s (xs ++ [x]) = chainInputs H s xs ++ [chain H s xs ++ x] := by
  induction xs generalizing s with
  | nil => simp [chainInputs, chain]
  | cons y ys ih => simp [chainInputs, chain_cons, ih]

theorem hashed_snoc (i : Txt) (xs : List Txt) (x : Txt) :
    hashed H i (xs ++ [x]) = hashed H i xs ++ [chain H (H i) xs ++ x] := by
  simp [hashed, chainInputs_snoc]

theorem hashed_nil (i : Txt) : hashed H i [] = [i] := by simp [hashed, chainInputs]

theorem hashed_mono (i : Txt) (xs : List Txt) (x : Txt) : ∀ a ∈ hashed H i xs, a ∈ hashed H i (xs ++ [x]) := by
  intro a ha
  rw [hashed_snoc]
  exact List.mem_append_left _ ha

theorem hashed_last_mem (i : Txt) (xs : List Txt) (x : Txt) : chain H (H i) xs ++ x ∈ hashed H i (xs ++ [x]) := by
  rw [hashed_snoc]
  simp

theorem CollisionIn.symm {A B : List Txt} (h : CollisionIn H A B) : CollisionIn H B A := by
  obtain ⟨a, ha, b, hb, hne, he⟩ := h
  exact ⟨b, hb, a, ha, fun e => hne e.symm, he.symm⟩

theorem CollisionIn.mono {A A' B B' : List Txt} (hA : ∀ a ∈ A, a ∈ A') (hB : ∀ b ∈ B, b ∈ B') (h : CollisionIn H A B) :
    CollisionIn H A' B' := by
  obtain ⟨a, ha, b, hb, hne, he⟩ := h
  exact ⟨a, hA a ha, b, hB b hb, hne, he⟩

theorem hex64_length {c : Txt} (h : hex64 c = true) : c.length = 64 := by
  simp only [hex64, hexOfLength, Bool.and_eq_true, beq_iff_eq, List.all_eq_true] at h
  exact h.1

theorem hex64_head {c : Txt} (h : hex64 c = true) : ∃ x xs, c = x :: xs ∧ isHexChar x = true := by
  cases c with
  | nil => simp [hex64, hexOfLength] at h
  | cons x xs =>
    simp only [hex64, hexOfLength, Bool.and_eq_true, beq_iff_eq, List.all_eq_true] at h
    exact ⟨x, xs, rfl, h.2 x (List.mem_cons_self ..)⟩

theorem hex_append_head {c : Txt} (y : Txt) (h : hex64 c = true) : (c ++ y).head? ≠ some 'o' := by
  obtain ⟨x, xs, rfl, hx⟩ := hex64_head h
  intro e
  simp only [List.cons_append, List.head?_cons, Option.some.injEq] at e
  rw [e] at hx
  exact absurd hx (by decide)

theorem chain_hex (hF : HashIsHex H) : ∀ (xs : List Txt) (a : Txt), hex64 a = true → hex64 (chain H a xs) = true
  | [], _, ha => ha
  | x :: xs, a, _ => chain_hex hF xs (link H a x) (hF _)

theorem seedInput_head (c : Nat) (p : Txt) : (seedInput c p).head? = some 'o' := by
  simp [seedInput, tag]

/-- A seed (the hash of a text that starts with the tag) against any chain over it. -/
theorem nil_vs (hF : HashIsHex H) {ia ib : Txt} (hia : ia.head? = some 'o') {ys : List Txt}
    (h : H ia = chain H (H ib) ys) : ([] = ys ∧ ia = ib) ∨ CollisionIn H (hashed H ia []) (hashed H ib ys) := by
  rcases List.eq_nil_or_concat ys with rfl | ⟨L, y, rfl⟩
  · by_cases e : ia = ib
    · exact Or.inl ⟨rfl, e⟩
    · exact Or.inr ⟨ia, by simp [hashed_nil], ib, by simp [hashed_nil], e, h⟩
  · rw [List.concat_eq_append, chain_snoc] at h
    simp only [List.concat_eq_append]
    by_cases e : ia = chain H (H ib) L ++ y
    · exfalso
      exact hex_append_head y (chain_hex hF L (H ib) (hF ib)) (e ▸ hia)
    · exact Or.inr ⟨ia, by simp [hashed_nil], _, hashed_last_mem ib L y, e, h⟩

/-- Two chains over seeds with the same final link are the same chain, or the hash maps two different texts that the two chains hash to one value: the two seed
inputs, and for each chain the previous link and block hash of each of its blocks. -/
theorem chain_inj (hF : HashIsHex H) :
    ∀ (n : Nat) (xs ys : List Txt) (ia ib : Txt), xs.length ≤ n →
      (∀ x ∈ xs, hex64 x = true) → (∀ y ∈ ys, hex64 y = true) →
      ia.head? = some 'o' → ib.head? = some 'o' →
      chain H (H ia) xs = chain H (H ib) ys → (xs = ys ∧ ia = ib) ∨ CollisionIn H (hashed H ia xs) (hashed H ib ys) := by
  intro n
  induction n with
  | zero =>
    intro xs ys ia ib hlen hx hy hia hib h
    have hxs : xs = [] := List.length_eq_zero_iff.mp (by omega)
    subst hxs
    exact nil_vs hF hia h
  | succ n ih =>
    intro xs ys ia ib hlen hx hy hia hib h
    rcases List.eq_nil_or_concat xs with rfl | ⟨L, x, rfl⟩
    · exact nil_vs hF hia h
    · rcases List.eq_nil_or_concat ys with rfl | ⟨M, y, rfl⟩
      · rcases nil_vs hF hib h.symm with ⟨h1, _⟩ | hc
        · exact absurd h1.symm (by simp)
        · exact Or.inr hc.symm
      · simp only [List.concat_eq_append] at h hx hy hlen ⊢
        rw [chain_snoc, chain_snoc] at h
        unfold link at h
        by_cases e : chain H (H ia) L ++ x = chain H (H ib) M ++ y
        · have hl1 := hex64_length (chain_hex hF L (H ia) (hF ia))
          have hl2 := hex64_length (chain_hex hF M (H ib) (hF ib))
          obtain ⟨e1, e2⟩ := List.append_inj e (by rw [hl1, hl2])
          rcases ih L M ia ib (by simp at hlen; omega) (fun z hz => hx z (by simp [hz]))
              (fun z hz => hy z (by simp [hz])) hia hib e1 with ⟨h1, h2⟩ | hc
          · exact Or.inl ⟨by rw [h1, e2], h2⟩
          · exact Or.inr (hc.mono (hashed_mono ia L x) (hashed_mono ib M y))
        · exact Or.inr ⟨_, hashed_last_mem ia L x, _, hashed_last_mem ib M y, e, h⟩

/-- If no two different texts that the two chains hash share a hash, two chains with the same final link are the same chain. (An injective hash cannot be
assumed: with 64-hex outputs, HashIsHex rules it out. This hypothesis can hold, and holds for SHA-256 unless a SHA-256 collision is found among these texts.) -/
theorem chain_inj_of_no_collision (hF : HashIsHex H) {xs ys : List Txt} {ia ib : Txt}
    (hx : ∀ x ∈ xs, hex64 x = true) (hy : ∀ y ∈ ys, hex64 y = true) (hia : ia.head? = some 'o') (hib : ib.head? = some 'o')
    (hnc : ¬ CollisionIn H (hashed H ia xs) (hashed H ib ys))
    (h : chain H (H ia) xs = chain H (H ib) ys) : xs = ys ∧ ia = ib := by
  rcases chain_inj hF xs.length xs ys ia ib (Nat.le_refl _) hx hy hia hib h with h1 | hc
  · exact h1
  · exact absurd hc hnc

/-- Same seed: the same final link means the same blocks, or two different texts that the two chains hash have one hash. -/
theorem chain_cancel (hF : HashIsHex H) {ia : Txt} (hia : ia.head? = some 'o') {xs ys : List Txt}
    (hx : ∀ x ∈ xs, hex64 x = true) (hy : ∀ y ∈ ys, hex64 y = true)
    (h : chain H (H ia) xs = chain H (H ia) ys) : xs = ys ∨ CollisionIn H (hashed H ia xs) (hashed H ia ys) := by
  rcases chain_inj hF xs.length xs ys ia ia (Nat.le_refl _) hx hy hia hia h with ⟨h1, _⟩ | hc
  · exact Or.inl h1
  · exact Or.inr hc

end Basic

/-! ## The records of a chain -/
section Records
variable {H : Txt → Txt}

theorem Walk_snoc : ∀ (xs : List Rec) (prev : Txt) (n : Nat) (r : Rec), Walk H prev n xs → r.number = n + xs.length →
    r.link = some (link H (chain H prev (hashesOf xs)) r.blockHash) → Walk H prev n (xs ++ [r])
  | [], prev, n, r, _, hn, hl => by
    simp only [List.length_nil, Nat.add_zero] at hn
    simp only [hashesOf, List.map_nil, chain_nil] at hl
    exact ⟨hn, hl, trivial⟩
  | x :: xs, prev, n, r, ⟨h1, h2, h3⟩, hn, hl => by
    refine ⟨h1, h2, Walk_snoc xs (link H prev x.blockHash) (n + 1) r h3 ?_ ?_⟩
    · simp only [List.length_cons] at hn; omega
    · simpa [hashesOf, chain] using hl

theorem Walk_get : ∀ (P : List Rec) (prev : Txt) (n k : Nat) (r : Rec), Walk H prev n P → P[k]? = some r →
    r.number = n + k ∧ r.link = some (chain H prev (hashesOf (P.take (k + 1))))
  | [], _, _, _, _, _, h => by simp at h
  | x :: xs, prev, n, 0, r, ⟨h1, h2, _⟩, h => by
    simp only [List.getElem?_cons_zero, Option.some.injEq] at h
    subst h
    exact ⟨by simpa using h1, by simpa [hashesOf, chain] using h2⟩
  | x :: xs, prev, n, k + 1, r, ⟨_, _, h3⟩, h => by
    simp only [List.getElem?_cons_succ] at h
    obtain ⟨a, b⟩ := Walk_get xs _ _ k r h3 h
    exact ⟨by omega, by simpa [hashesOf, chain] using b⟩

theorem Walk_mem (P : List Rec) (prev : Txt) (n : Nat) (r : Rec) (hW : Walk H prev n P) (hr : r ∈ P) :
    ∃ k, P[k]? = some r ∧ r.number = n + k ∧ r.link = some (chain H prev (hashesOf (P.take (k + 1)))) := by
  obtain ⟨k, hk⟩ := List.mem_iff_getElem?.mp hr
  exact ⟨k, hk, Walk_get P prev n k r hW hk⟩

theorem chainRecs_push_none (s : State) (b : Block) : chainRecs (push s b none) = chainRecs s := by
  simp [chainRecs, push, recOf, List.filter_append]

theorem chainRecs_push_some (s : State) (b : Block) (l : Txt) :
    chainRecs (push s b (some l)) = chainRecs s ++ [recOf b (some l)] := by
  simp [chainRecs, push, recOf, List.filter_append]

end Records

/-! ## The invariant: what holds in every state a chain can be in -/
section Invariant
variable {H : Txt → Txt}

/-- A state with its hash chain set to `l`: the records that carry a link are `r0 :: rest`, block N first, each the link over its hash after the one before
(`Walk`, from the seed over the hash of block N-1) and all with 64-digit hashes; `l` is the link over all of them; the head is the last of them; the log
starts at block N, its last link is the link over the blocks it has checkpointed (`lg.lastNumber + 1 - r0.number` of them), and that is no more than there are. -/
def Good (H : Txt → Txt) (s : State) (l : Txt) (r0 : Rec) (rest : List Rec) (lg : Log) : Prop :=
  chainRecs s = r0 :: rest ∧
  Walk H (seedOf H s.chainId r0.parentHash) r0.number (r0 :: rest) ∧
  (∀ r ∈ r0 :: rest, hex64 r.blockHash = true) ∧
  l = chain H (seedOf H s.chainId r0.parentHash) (hashesOf (r0 :: rest)) ∧
  s.headNumber = r0.number + rest.length ∧
  s.log = some lg ∧ lg.startNumber = r0.number ∧
  r0.number ≤ lg.lastNumber + 1 ∧ lg.lastNumber + 1 - r0.number ≤ rest.length + 1 ∧
  lg.lastLink = chain H (seedOf H s.chainId r0.parentHash) (hashesOf ((r0 :: rest).take (lg.lastNumber + 1 - r0.number)))

/-- Before the hash chain is set: no log, no seat, no record with a link. After: `Good`. -/
structure Inv (H : Txt → Txt) (s : State) : Prop where
  pre : s.hashChain = none → s.log = none ∧ s.seats = none ∧ chainRecs s = []
  post : ∀ l, s.hashChain = some l → ∃ r0 rest lg, Good H s l r0 rest lg

theorem inv_start (c : Nat) (g vk rc : Txt) (p : Nat) : Inv H (initState c g vk rc p) := by
  refine ⟨fun _ => ⟨rfl, rfl, rfl⟩, fun l hl => ?_⟩
  simp [initState] at hl

theorem Inv.seats (hI : Inv H s) (x : Option (List Nat)) (hx : s.hashChain = none → x = none) : Inv H { s with seats := x } := by
  refine ⟨fun h => ?_, fun l h => hI.post l h⟩
  obtain ⟨h1, _, h3⟩ := hI.pre h
  exact ⟨h1, hx h, h3⟩

theorem Inv.parties (hI : Inv H s) (x : Nat) : Inv H { s with parties := x } := ⟨hI.pre, hI.post⟩

theorem Inv.program (hI : Inv H s) (vk root : Txt) : Inv H { s with programVK := vk, rootC := root } := ⟨hI.pre, hI.post⟩

theorem advanceOk_none (hok : advanceOk s a = true) (hp : a.proofHash = none) :
    s.hashChain = none ∧ a.block.programVK = s.programVK ∧ a.block.rootC = s.rootC ∧ a.block.parentHash = s.headHash ∧
      a.block.number = s.headNumber + 1 := by
  simp [advanceOk, hp] at hok
  obtain ⟨h1, h2, h3, h4, h5, _⟩ := hok
  exact ⟨h1, h2, h3, h4, h5⟩

theorem advanceOk_some (hok : advanceOk s a = true) (hp : a.proofHash = some ph) :
    hex64 a.block.blockHash = true ∧ a.block.programVK = s.programVK ∧ a.block.rootC = s.rootC ∧
      a.block.parentHash = s.headHash ∧ a.block.number = s.headNumber + 1 := by
  simp [advanceOk, hp] at hok
  obtain ⟨⟨_, _, h1⟩, h2, h3, h4, h5, _⟩ := hok
  exact ⟨h1, h2, h3, h4, h5⟩

theorem inv_advance (hI : Inv H s) (h : advance H s a = some s') : Inv H s' := by
  unfold advance at h
  by_cases hok : advanceOk s a = true
  · simp only [hok, ↓reduceIte] at h
    cases hc : s.hashChain with
    | none =>
      cases hp : a.proofHash with
      | none =>
        simp only [hc, hp, Option.some.injEq] at h
        subst h
        obtain ⟨_, _⟩ := advanceOk_none hok hp
        obtain ⟨h1, h2, h3⟩ := hI.pre hc
        refine ⟨fun _ => ⟨h1, h2, ?_⟩, fun l hl => ?_⟩
        · rw [chainRecs_push_none]; exact h3
        · simp [push] at hl
      | some ph =>
        simp only [hc, hp, Option.some.injEq] at h
        subst h
        obtain ⟨hb, hvk, hrc, hpar, hnum⟩ := advanceOk_some hok hp
        obtain ⟨h1, h2, h3⟩ := hI.pre hc
        refine ⟨fun hn => by simp [push] at hn, fun l hl => ?_⟩
        have hl' : l = link H (seedOf H s.chainId s.headHash) a.block.blockHash := by
          simp [push] at hl; exact hl.symm
        subst hl'
        refine ⟨recOf a.block (some (link H (seedOf H s.chainId s.headHash) a.block.blockHash)), [],
          { startNumber := a.block.number, lastNumber := a.block.number - 1, lastLink := seedOf H s.chainId s.headHash }, ?_⟩
        have hrs : chainRecs (push s a.block (some (link H (seedOf H s.chainId s.headHash) a.block.blockHash))) =
            [recOf a.block (some (link H (seedOf H s.chainId s.headHash) a.block.blockHash))] := by
          rw [chainRecs_push_some, h3]; rfl
        refine ⟨hrs, ?_, ?_, ?_, ?_, rfl, rfl, ?_, ?_, ?_⟩
        · simp [Walk, recOf, push, hpar]
        · intro r hr; simp [recOf] at hr; subst hr; exact hb
        · simp [recOf, push, hpar, chain, hashesOf]
        · simp [recOf, push]
        · simp [recOf] <;> omega
        · simp [recOf] <;> omega
        · have hz : a.block.number - 1 + 1 - a.block.number = 0 := by omega
          simp [recOf, push, hpar, chain, hashesOf, hz]
    | some l =>
      cases hp : a.proofHash with
      | none => simp [hc, hp] at h
      | some ph =>
        simp only [hc, hp, Option.some.injEq] at h
        subst h
        obtain ⟨hb, hvk, hrc, hpar, hnum⟩ := advanceOk_some hok hp
        refine ⟨fun hn => by simp [push] at hn, fun l' hl' => ?_⟩
        have hl'' : l' = link H l a.block.blockHash := by simp [push] at hl'; exact hl'.symm
        subst hl''
        obtain ⟨r0, rest, lg, g1, g2, g3, g4, g5, g6, g7, g8, g9, g10⟩ := hI.post l hc
        refine ⟨r0, rest ++ [recOf a.block (some (link H l a.block.blockHash))], lg, ?_⟩
        have hch : chainRecs (push s a.block (some (link H l a.block.blockHash))) =
            r0 :: (rest ++ [recOf a.block (some (link H l a.block.blockHash))]) := by
          rw [chainRecs_push_some, g1]; rfl
        have hlen : (rest ++ [recOf a.block (some (link H l a.block.blockHash))]).length = rest.length + 1 := by simp
        refine ⟨hch, ?_, ?_, ?_, ?_, g6, g7, g8, ?_, ?_⟩
        · exact Walk_snoc (r0 :: rest) _ _ _ g2 (by simp [recOf]; omega) (by simp [recOf, g4, push])
        · intro r hr
          simp only [List.mem_cons, List.mem_append, List.not_mem_nil, or_false] at hr
          rcases hr with rfl | hr | rfl
          · exact g3 _ (List.mem_cons_self ..)
          · exact g3 _ (List.mem_cons_of_mem _ hr)
          · simpa [recOf] using hb
        · have : hashesOf (r0 :: (rest ++ [recOf a.block (some (link H l a.block.blockHash))])) =
              hashesOf (r0 :: rest) ++ [a.block.blockHash] := by simp [hashesOf, recOf]
          show link H l a.block.blockHash = chain H (seedOf H s.chainId r0.parentHash) _
          rw [this, chain_snoc, ← g4]
        · show a.block.number = r0.number + _
          omega
        · omega
        · have hj : lg.lastNumber + 1 - r0.number ≤ (r0 :: rest).length := by simp; omega
          have : (r0 :: (rest ++ [recOf a.block (some (link H l a.block.blockHash))])).take (lg.lastNumber + 1 - r0.number) =
              (r0 :: rest).take (lg.lastNumber + 1 - r0.number) := by
            show ((r0 :: rest) ++ [_]).take _ = _
            exact List.take_append_of_le_length hj
          show lg.lastLink = chain H (seedOf H s.chainId r0.parentHash) (hashesOf (List.take _ (r0 :: (rest ++ _))))
          rw [this]; exact g10
  · simp [hok] at h


theorem checkpoint_some (h : checkpoint H s count hashes record rest = some s') :
    ∃ lg, s.log = some lg ∧ 2 ≤ count ∧ count = hashes.length ∧ (∀ x ∈ hashes, hex64 x = true) ∧ rest = true ∧ record ∈ s.records ∧
      record.number = lg.lastNumber + count ∧ record.link = some (chain H lg.lastLink hashes) ∧
      s' = { s with log := some { lg with lastNumber := lg.lastNumber + count, lastLink := chain H lg.lastLink hashes } } := by
  unfold checkpoint at h
  cases hl : s.log with
  | none => simp [hl] at h
  | some lg =>
    simp only [hl] at h
    split at h
    · rename_i hc
      simp only [Bool.and_eq_true, decide_eq_true_eq, beq_iff_eq, List.all_eq_true, windowAccepts] at hc
      obtain ⟨h1, h2, h3, h4, h5, h6, h7⟩ := hc
      exact ⟨lg, rfl, h1, h2, h3, h4, h5, h6, h7, (Option.some.inj h).symm⟩
    · simp at h

/-- D2, what `Checkpoint` accepts, for the log `lg`: it succeeds if and only if the other conditions hold and the record's stored link is the link recomputed over the
supplied hashes from the log's last link; and then the new log ends at the window's last block, with that link. -/
theorem checkpoint_iff (hl : s.log = some lg) :
    checkpoint H s count hashes record rest = some s' ↔
      ((2 ≤ count ∧ count = hashes.length ∧ (∀ x ∈ hashes, hex64 x = true) ∧ rest = true ∧ record ∈ s.records ∧
          record.number = lg.lastNumber + count ∧ record.link = some (chain H lg.lastLink hashes)) ∧
        s' = { s with log := some { lg with lastNumber := lg.lastNumber + count, lastLink := chain H lg.lastLink hashes } }) := by
  constructor
  · intro h
    obtain ⟨lg', hl', h1, h2, h3, h4, h5, h6, h7, e⟩ := checkpoint_some h
    rw [hl] at hl'
    obtain rfl := Option.some.inj hl'
    exact ⟨⟨h1, h2, h3, h4, h5, h6, h7⟩, e⟩
  · rintro ⟨⟨h1, h2, h3, h4, h5, h6, h7⟩, rfl⟩
    unfold checkpoint
    simp only [hl]
    split
    · rfl
    · rename_i hc
      exfalso
      apply hc
      simp only [Bool.and_eq_true, decide_eq_true_eq, beq_iff_eq, List.all_eq_true, windowAccepts]
      exact ⟨h1, h2, h3, h4, h5, h6, h7⟩

/-- D2, a window whose record's stored link is not the link recomputed over its hashes is refused. -/
theorem checkpoint_needs_link (hl : s.log = some lg) (h : record.link ≠ some (chain H lg.lastLink hashes)) :
    checkpoint H s count hashes record rest = none := by
  cases hc : checkpoint H s count hashes record rest with
  | none => rfl
  | some s' => exact absurd ((checkpoint_iff hl).mp hc).1.2.2.2.2.2.2 h

theorem setChangeDelay_some (h : setChangeDelay s named = some s') : s' = s ∧ logNamed s named = true := by
  unfold setChangeDelay at h
  split at h
  · rename_i hc
    exact ⟨(Option.some.inj h).symm, hc⟩
  · simp at h

theorem addFoldKey_some (h : addFoldKey s fromBlock = some s') : s' = s ∧ ∃ lg, s.log = some lg ∧ lg.lastNumber < fromBlock := by
  unfold addFoldKey at h
  cases hl : s.log with
  | none => simp [hl] at h
  | some lg =>
    simp only [hl] at h
    split at h
    · rename_i hc
      exact ⟨(Option.some.inj h).symm, lg, rfl, of_decide_eq_true hc⟩
    · simp at h

theorem inv_checkpoint (hI : Inv H s) (h : checkpoint H s count hashes record rest = some s') : Inv H s' := by
  obtain ⟨lg, hl, h1, _, _, _, h5, h6, h7, rfl⟩ := checkpoint_some h
  refine ⟨fun hn => absurd (hI.pre hn).1 (by simp [hl]), fun l hl' => ?_⟩
  obtain ⟨r0, rest0, lg', g1, g2, g3, g4, g5, g6, g7, g8, g9, g10⟩ := hI.post l hl'
  rw [hl] at g6
  obtain rfl := Option.some.inj g6
  have hmem : record ∈ r0 :: rest0 := by
    rw [← g1]
    exact List.mem_filter.mpr ⟨h5, by simp [h7]⟩
  obtain ⟨k, hk1, hk2, hk3⟩ := Walk_mem _ _ _ record g2 hmem
  have hk : k < (r0 :: rest0).length := (List.getElem?_eq_some_iff.mp hk1).1
  simp only [List.length_cons] at hk
  have hj : lg.lastNumber + count + 1 - r0.number = k + 1 := by omega
  refine ⟨r0, rest0, { lg with lastNumber := lg.lastNumber + count, lastLink := chain H lg.lastLink hashes }, g1, g2, g3, g4, g5, rfl, g7, ?_, ?_, ?_⟩
  · show r0.number ≤ lg.lastNumber + count + 1
    omega
  · show lg.lastNumber + count + 1 - r0.number ≤ rest0.length + 1
    omega
  · show chain H lg.lastLink hashes = chain H (seedOf H s.chainId r0.parentHash) (hashesOf (List.take (lg.lastNumber + count + 1 - r0.number) (r0 :: rest0)))
    rw [hj]
    rw [h7] at hk3
    exact (Option.some.inj hk3)

theorem inv_step (hI : Inv H s) (h : step H s c = some s') : Inv H s' := by
  cases c with
  | advance a => exact inv_advance hI h
  | addSeat seat named =>
    simp only [step, addSeat] at h
    split at h
    · rename_i hc
      obtain rfl := Option.some.inj h
      simp only [Bool.and_eq_true] at hc
      exact hI.seats _ (fun hn => by simp [hn] at hc)
    · simp at h
  | removeSeat seat named =>
    simp only [step, removeSeat] at h
    split at h
    · rename_i hc
      obtain rfl := Option.some.inj h
      simp only [Bool.and_eq_true] at hc
      refine hI.seats _ (fun hn => ?_)
      have := (hI.pre hn).2.1
      simp [this] at hc
    · simp at h
  | setParties new named rest =>
    simp only [step, setParties] at h
    split at h
    · obtain rfl := Option.some.inj h
      exact hI.parties _
    · simp at h
  | setProgram vk root =>
    simp only [step, setProgram] at h
    split at h
    · obtain rfl := Option.some.inj h
      exact hI.program _ _
    · simp at h
  | checkpoint count hashes record rest => exact inv_checkpoint hI h
  | setChangeDelay named =>
    obtain ⟨rfl, _⟩ := setChangeDelay_some h
    exact hI
  | addFoldKey fromBlock =>
    obtain ⟨rfl, _⟩ := addFoldKey_some h
    exact hI
  | other =>
    simp only [step] at h
    obtain rfl := Option.some.inj h
    exact hI

theorem inv_reachable (hr : Reachable H s) : Inv H s := by
  induction hr with
  | start c g vk rc p => exact inv_start c g vk rc p
  | next c _ hs ih => exact inv_step ih hs


end Invariant

/-! ## D1: the ratchet -/
section Ratchet
variable {H : Txt → Txt}

theorem advance_ok_of_some (h : advance H s a = some s') : advanceOk s a = true := by
  unfold advance at h
  by_cases hok : advanceOk s a = true
  · exact hok
  · simp [hok] at h

/-- D1, the ratchet: where the hash chain is set, `Advance` succeeds only for a block that carries a proof hash. -/
theorem ratchet (hc : s.hashChain.isSome = true) (h : advance H s a = some s') : a.proofHash.isSome = true := by
  have hok := advance_ok_of_some h
  simp only [advanceOk, Bool.and_eq_true, Bool.or_eq_true] at hok
  rcases hok.1 with h1 | h1
  · simp only [Option.isNone_iff_eq_none] at h1
    simp [h1] at hc
  · exact h1

theorem advance_keeps_chain (hc : s.hashChain.isSome = true) (h : advance H s a = some s') : s'.hashChain.isSome = true := by
  have hp := ratchet hc h
  unfold advance at h
  by_cases hok : advanceOk s a = true
  · simp only [hok, ↓reduceIte] at h
    cases hh : s.hashChain with
    | none => simp [hh] at hc
    | some l =>
      cases hq : a.proofHash with
      | none => simp [hq] at hp
      | some ph =>
        simp only [hh, hq, Option.some.injEq] at h
        subst h
        simp [push]
  · simp [hok] at h

/-- D1, nothing unsets the hash chain: after any choice that succeeds, a chain whose hash chain is set has it set. -/
theorem never_unset (h : step H s c = some s') (hc : s.hashChain.isSome = true) : s'.hashChain.isSome = true := by
  cases c with
  | advance a => exact advance_keeps_chain hc h
  | addSeat seat named =>
    simp only [step, addSeat] at h
    split at h
    · obtain rfl := Option.some.inj h; exact hc
    · simp at h
  | removeSeat seat named =>
    simp only [step, removeSeat] at h
    split at h
    · obtain rfl := Option.some.inj h; exact hc
    · simp at h
  | setParties new named rest =>
    simp only [step, setParties] at h
    split at h
    · obtain rfl := Option.some.inj h; exact hc
    · simp at h
  | setProgram vk root =>
    simp only [step, setProgram] at h
    split at h
    · obtain rfl := Option.some.inj h; exact hc
    · simp at h
  | checkpoint count hashes record rest =>
    obtain ⟨lg, _, _, _, _, _, _, _, _, rfl⟩ := checkpoint_some h
    exact hc
  | setChangeDelay named =>
    obtain ⟨rfl, _⟩ := setChangeDelay_some h
    exact hc
  | addFoldKey fromBlock =>
    obtain ⟨rfl, _⟩ := addFoldKey_some h
    exact hc
  | other =>
    simp only [step] at h
    obtain rfl := Option.some.inj h
    exact hc

/-- D1, nothing ever unsets the hash chain: along any run of choices. -/
theorem never_unset_steps (h : Steps H s s') (hc : s.hashChain.isSome = true) : s'.hashChain.isSome = true := by
  induction h with
  | refl => exact hc
  | tail c _ hs ih => exact never_unset hs ih

/-- D1, `AddSeat` succeeds only after the hash chain is set. -/
theorem addSeat_needs_chain (h : addSeat s seat named = some s') : s.hashChain.isSome = true := by
  simp only [addSeat] at h
  split at h
  · rename_i hc
    simp only [Bool.and_eq_true] at hc
    exact hc.1
  · simp at h

/-- D1, a seat is listed only after the hash chain is set, in every state a chain can be in. -/
theorem seats_after_chain (hr : Reachable H s) (hs : s.seats ≠ none) : s.hashChain.isSome = true := by
  cases hc : s.hashChain with
  | none => exact absurd ((inv_reachable hr).pre hc).2.1 hs
  | some _ => rfl

/-- D1, the log exists exactly when the hash chain is set. -/
theorem log_iff_chain (hr : Reachable H s) : s.log.isSome = true ↔ s.hashChain.isSome = true := by
  have hI := inv_reachable hr
  constructor
  · intro hl
    cases hc : s.hashChain with
    | none => simp [(hI.pre hc).1] at hl
    | some _ => rfl
  · intro hc
    cases hh : s.hashChain with
    | none => simp [hh] at hc
    | some l =>
      obtain ⟨r0, rest, lg, _, _, _, _, _, g6, _⟩ := hI.post l hh
      simp [g6]

/-- `SetChangeDelay` keeps the log's first block, last block and last link, and from block N it succeeds only when the call names the log. -/
theorem setChangeDelay_keeps_log (h : setChangeDelay s named = some s') :
    s'.log = s.log ∧ (s.hashChain.isSome = true → named = true ∧ s.log.isSome = true) := by
  obtain ⟨hs, hc⟩ := setChangeDelay_some h
  refine ⟨by rw [hs], fun hh => ?_⟩
  unfold logNamed at hc
  cases hch : s.hashChain with
  | none => simp [hch] at hh
  | some l =>
    cases named <;> cases hlg : s.log <;> simp [hch, hlg] at hc ⊢

/-- `SetChangeDelay` before block N succeeds only when the call names no log. -/
theorem setChangeDelay_before_n (h : setChangeDelay s named = some s') (hn : s.hashChain = none) : named = false := by
  obtain ⟨_, hc⟩ := setChangeDelay_some h
  unfold logNamed at hc
  cases named <;> cases hlg : s.log <;> simp [hn, hlg] at hc ⊢

/-- `AddFoldKey` keeps the log's first block, last block and last link, and succeeds only for a block above the log's last. -/
theorem addFoldKey_keeps_log (h : addFoldKey s fromBlock = some s') :
    s'.log = s.log ∧ ∃ lg, s.log = some lg ∧ lg.lastNumber < fromBlock := by
  obtain ⟨hs, hlg⟩ := addFoldKey_some h
  exact ⟨by rw [hs], hlg⟩

end Ratchet

/-! ## D2: the chain -/
section ChainLaws
variable {H : Txt → Txt}

/-- D2, `link(n) = H(link(n-1) || hash(n))`, over a run of blocks. -/
theorem link_recurrence (seed : Txt) (hs : List Txt) (h : Txt) :
    chain H seed (hs ++ [h]) = link H (chain H seed hs) h := chain_snoc seed hs h

/-- D2, in every state a chain can be in with its hash chain set to `l`, the records that carry a link are `r0 :: rest`, the first over the seed, each
the link over its block's hash after the one before, and `l` is the last. -/
theorem chain_links (hr : Reachable H s) (hc : s.hashChain = some l) :
    ∃ r0 rest, chainRecs s = r0 :: rest ∧ Walk H (seedOf H s.chainId r0.parentHash) r0.number (r0 :: rest) ∧
      (∀ r ∈ r0 :: rest, hex64 r.blockHash = true) ∧ l = chain H (seedOf H s.chainId r0.parentHash) (hashesOf (r0 :: rest)) := by
  obtain ⟨r0, rest, lg, g1, g2, g3, g4, _⟩ := (inv_reachable hr).post l hc
  exact ⟨r0, rest, g1, g2, g3, g4⟩

/-- D2, two accepted histories with the same final link have the same blocks in the same order (and the same seed text), or the hash maps two different texts that
the two histories hash to one value: the two seed inputs, and for each history the previous link and block hash of each of its blocks. -/
theorem histories_agree (hF : HashIsHex H) (h1 : Reachable H s1) (h2 : Reachable H s2) (hc1 : s1.hashChain = some l) (hc2 : s2.hashChain = some l) :
    ∃ r1 rest1 r2 rest2, chainRecs s1 = r1 :: rest1 ∧ chainRecs s2 = r2 :: rest2 ∧
      ((hashesOf (r1 :: rest1) = hashesOf (r2 :: rest2) ∧ seedInput s1.chainId r1.parentHash = seedInput s2.chainId r2.parentHash) ∨
        CollisionIn H (hashed H (seedInput s1.chainId r1.parentHash) (hashesOf (r1 :: rest1)))
          (hashed H (seedInput s2.chainId r2.parentHash) (hashesOf (r2 :: rest2)))) := by
  obtain ⟨r1, rest1, g1, _, g3, g4⟩ := chain_links h1 hc1
  obtain ⟨r2, rest2, f1, _, f3, f4⟩ := chain_links h2 hc2
  refine ⟨r1, rest1, r2, rest2, g1, f1, ?_⟩
  have hx : ∀ x ∈ hashesOf (r1 :: rest1), hex64 x = true := by
    intro x hx; simp only [hashesOf, List.mem_map] at hx
    obtain ⟨r, hr, rfl⟩ := hx; exact g3 r hr
  have hy : ∀ x ∈ hashesOf (r2 :: rest2), hex64 x = true := by
    intro x hx; simp only [hashesOf, List.mem_map] at hx
    obtain ⟨r, hr, rfl⟩ := hx; exact f3 r hr
  exact chain_inj hF _ _ _ _ _ (Nat.le_refl _) hx hy (seedInput_head _ _) (seedInput_head _ _) (g4.symm.trans f4)

/-- D2, the same for one chain: the same chain id and the same final link give the same hash of block N-1 and the same blocks, or a collision among the texts the
two histories hash. -/
theorem histories_agree_same_chain (hF : HashIsHex H) (h1 : Reachable H s1) (h2 : Reachable H s2) (hid : s1.chainId = s2.chainId)
    (hc1 : s1.hashChain = some l) (hc2 : s2.hashChain = some l) :
    ∃ r1 rest1 r2 rest2, chainRecs s1 = r1 :: rest1 ∧ chainRecs s2 = r2 :: rest2 ∧
      ((hashesOf (r1 :: rest1) = hashesOf (r2 :: rest2) ∧ r1.parentHash = r2.parentHash) ∨
        CollisionIn H (hashed H (seedInput s1.chainId r1.parentHash) (hashesOf (r1 :: rest1)))
          (hashed H (seedInput s2.chainId r2.parentHash) (hashesOf (r2 :: rest2)))) := by
  obtain ⟨r1, rest1, r2, rest2, e1, e2, h⟩ := histories_agree hF h1 h2 hc1 hc2
  refine ⟨r1, rest1, r2, rest2, e1, e2, ?_⟩
  rcases h with ⟨ha, hb⟩ | hc
  · left
    refine ⟨ha, ?_⟩
    rw [hid] at hb
    simp only [seedInput, List.append_assoc, List.append_cancel_left_eq, List.cons.injEq, true_and] at hb
    exact hb
  · exact Or.inr hc

/-- D2, the window check accepts if and only if recomputing over the supplied hashes gives the stored link. -/
theorem window_iff (last : Txt) (hashes : List Txt) (stored : Option Txt) :
    windowAccepts H last hashes stored = true ↔ stored = some (chain H last hashes) := by
  simp [windowAccepts]

/-- D2, a checkpoint that the chain accepts has exactly the hashes of the committed blocks it covers: the blocks after the log's last one, up to the
window's last record, in order; or the hash maps two different texts to one value, among the texts that the check and the committed chain hash: the seed input,
then the previous link and block hash of each block, for the log's blocks followed by the window's hashes (what `Checkpoint` hashes, from the log's last link)
against the committed blocks up to the record. -/
theorem checkpoint_binds (hF : HashIsHex H) (hr : Reachable H s) (h : checkpoint H s count hashes record rest = some s') :
    ∃ r0 rest0 lg k, chainRecs s = r0 :: rest0 ∧ s.log = some lg ∧ record ∈ r0 :: rest0 ∧ record.number = r0.number + k ∧
      (hashes = ((hashesOf (r0 :: rest0)).take (k + 1)).drop (lg.lastNumber + 1 - r0.number) ∨
        CollisionIn H (hashed H (seedInput s.chainId r0.parentHash) ((hashesOf (r0 :: rest0)).take (lg.lastNumber + 1 - r0.number) ++ hashes))
          (hashed H (seedInput s.chainId r0.parentHash) ((hashesOf (r0 :: rest0)).take (k + 1)))) := by
  have hI := inv_reachable hr
  obtain ⟨lg, hl, h1, h2, h3, _, h5, h6, h7, -⟩ := checkpoint_some h
  cases hc : s.hashChain with
  | none => exact absurd (hl.symm.trans (hI.pre hc).1) (by simp)
  | some l =>
    obtain ⟨r0, rest0, lg', g1, g2, g3, g4, g5, g6, g7, g8, g9, g10⟩ := hI.post l hc
    rw [hl] at g6
    obtain rfl := Option.some.inj g6
    have hmem : record ∈ r0 :: rest0 := by
      rw [← g1]
      exact List.mem_filter.mpr ⟨h5, by simp [h7]⟩
    obtain ⟨k, hk1, hk2, hk3⟩ := Walk_mem _ _ _ record g2 hmem
    refine ⟨r0, rest0, lg, k, g1, hl, hmem, hk2, ?_⟩
    have hk : k < (r0 :: rest0).length := (List.getElem?_eq_some_iff.mp hk1).1
    simp only [List.length_cons] at hk
    have hjk : lg.lastNumber + 1 - r0.number ≤ k + 1 := by omega
    rw [h7] at hk3
    have e := Option.some.inj hk3
    rw [g10, ← chain_append] at e
    have hm : ∀ n, hashesOf ((r0 :: rest0).take n) = (hashesOf (r0 :: rest0)).take n := fun n => by
      simp [hashesOf, List.map_take]
    have hhex : ∀ x ∈ hashesOf (r0 :: rest0), hex64 x = true := by
      intro x hx; simp only [hashesOf, List.mem_map] at hx
      obtain ⟨r, hr, rfl⟩ := hx; exact g3 r hr
    rw [hm, hm] at e
    have hx : ∀ x ∈ (hashesOf (r0 :: rest0)).take (lg.lastNumber + 1 - r0.number) ++ hashes, hex64 x = true := by
      intro x hx
      rcases List.mem_append.mp hx with hx | hx
      · exact hhex x (List.mem_of_mem_take hx)
      · exact h3 x hx
    have hy : ∀ x ∈ (hashesOf (r0 :: rest0)).take (k + 1), hex64 x = true := fun x hx => hhex x (List.mem_of_mem_take hx)
    rcases chain_cancel hF (seedInput_head s.chainId r0.parentHash) hx hy e with he | hcol
    · left
      have hmin : ((hashesOf (r0 :: rest0)).take (k + 1)).take (lg.lastNumber + 1 - r0.number) =
          (hashesOf (r0 :: rest0)).take (lg.lastNumber + 1 - r0.number) := by
        rw [List.take_take, Nat.min_eq_left hjk]
      have e2 : (hashesOf (r0 :: rest0)).take (lg.lastNumber + 1 - r0.number) ++ hashes =
          (hashesOf (r0 :: rest0)).take (lg.lastNumber + 1 - r0.number) ++
            (((hashesOf (r0 :: rest0)).take (k + 1)).drop (lg.lastNumber + 1 - r0.number)) := by
        rw [he, ← hmin]
        exact (List.take_append_drop _ _).symm
      exact List.append_cancel_left e2
    · exact Or.inr hcol

/-- D2, the other way: the real hashes of a window always pass the check against the record of the window's last block. -/
theorem window_complete (hr : Reachable H s) (hl : s.log = some lg) (hP : chainRecs s = r0 :: rest0)
    (hk : (r0 :: rest0)[k]? = some record) (hjk : lg.lastNumber + 1 - r0.number ≤ k + 1) :
    windowAccepts H lg.lastLink (((hashesOf (r0 :: rest0)).take (k + 1)).drop (lg.lastNumber + 1 - r0.number)) record.link = true := by
  have hI := inv_reachable hr
  cases hc : s.hashChain with
  | none => exact absurd (hl.symm.trans (hI.pre hc).1) (by simp)
  | some l =>
    obtain ⟨r0x, rest0x, lg', g1, g2, g3, g4, g5, g6, g7, g8, g9, g10⟩ := hI.post l hc
    rw [hP] at g1
    obtain ⟨rfl, rfl⟩ := List.cons.inj g1
    rw [hl] at g6
    obtain rfl := Option.some.inj g6
    obtain ⟨_, hk3⟩ := Walk_get _ _ _ k record g2 hk
    have hm : ∀ n, hashesOf ((r0 :: rest0).take n) = (hashesOf (r0 :: rest0)).take n := fun n => by
      simp [hashesOf, List.map_take]
    rw [window_iff, hk3, g10, ← chain_append, hm, hm]
    have hmin : ((hashesOf (r0 :: rest0)).take (k + 1)).take (lg.lastNumber + 1 - r0.number) =
        (hashesOf (r0 :: rest0)).take (lg.lastNumber + 1 - r0.number) := by
      rw [List.take_take, Nat.min_eq_left hjk]
    have hfin : (hashesOf (r0 :: rest0)).take (lg.lastNumber + 1 - r0.number) ++
        ((hashesOf (r0 :: rest0)).take (k + 1)).drop (lg.lastNumber + 1 - r0.number) =
        (hashesOf (r0 :: rest0)).take (k + 1) := by
      rw [← hmin]
      exact List.take_append_drop _ _
    rw [hfin]

end ChainLaws
end OstiaChain
