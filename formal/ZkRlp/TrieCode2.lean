-- Needs no review (see Proofs.lean). The small functions of trie.rs, continued: hex-prefix, the reference to a node, the indexing of the keys, the group of keys with a nibble.
import ZkRlp.TrieCode1
open Aeneas Aeneas.Std Result ControlFlow
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace zk_rlp.Proof
open zk_rlp OstiaRlp
open zk_rlp.Spec (bs)

/-- The keys of the code as lists of numbers. -/
def Kd (keys : alloc.vec.Vec (alloc.vec.Vec Std.U8)) : List (List Nat) := keys.val.map (fun v => bs v.val)

/-- The key `i`, empty when there is none. -/
def kk (keys : alloc.vec.Vec (alloc.vec.Vec Std.U8)) (i : Nat) : List Nat := ((Kd keys)[i]?).getD []

theorem nibble_of_spec (keys : alloc.vec.Vec (alloc.vec.Vec Std.U8)) (i d : Std.Usize) (hi : i.val < keys.length)
    (hd : d.val < (kk keys i.val).length) :
    trie.nibble_of keys i d ⦃ r => (kk keys i.val)[d.val]? = some r.val ⦄ := by
  unfold trie.nibble_of
  step as ⟨v, hv⟩
  have hvk : kk keys i.val = bs v.val := by
    simp [kk, Kd, hv, List.getElem?_map, List.getElem?_eq_getElem hi]
  rw [hvk] at hd ⊢
  have hd' : d.val < v.length := by simpa [bs] using hd
  step as ⟨x, hx⟩
  simp [bs, hx, List.getElem?_map, List.getElem?_eq_getElem hd']

theorem packNibbles_append_pair : ∀ (xs : List Nat) (a b : Nat), xs.length % 2 = 0 → packNibbles (xs ++ [a, b]) = packNibbles xs ++ [16 * a + b]
  | [], a, b, _ => by simp [packNibbles]
  | [x], a, b, h => by simp at h
  | x :: y :: t, a, b, h => by
    simp only [List.cons_append, packNibbles]
    rw [packNibbles_append_pair t a b (by simp only [List.length_cons] at h; omega)]
    simp

theorem hex_prefix_loop_spec (path : Slice Std.U8) (hn : ∀ x ∈ bs path.val, x < 16)
    (i0 : Nat) (hpar : (path.length - i0) % 2 = 0) (hi0l : i0 ≤ path.length) (hd : Nat)
    (out : alloc.vec.Vec Std.U8) (i : Std.Usize) (hi : i0 ≤ i.val) (hil : i.val ≤ path.length) (hipar : (i.val - i0) % 2 = 0)
    (hlen : out.length ≤ path.length + 1)
    (ho : bs out.val = hd :: packNibbles (((bs path.val).drop i0).take (i.val - i0))) :
    trie.hex_prefix_loop path out i ⦃ r => bs r.val = hd :: packNibbles ((bs path.val).drop i0) ⦄ := by
  unfold trie.hex_prefix_loop
  apply loop.spec_decr_nat (fun x : (alloc.vec.Vec Std.U8) × Std.Usize => path.length - x.2.val)
    (fun x => i0 ≤ x.2.val ∧ x.2.val ≤ path.length ∧ (x.2.val - i0) % 2 = 0 ∧ x.1.length ≤ path.length + 1 ∧
      bs x.1.val = hd :: packNibbles (((bs path.val).drop i0).take (x.2.val - i0)))
  · rintro ⟨o, j⟩ ⟨hj0, hjl, hjp, holen, hoj⟩
    simp only at hj0 hjl hjp holen hoj
    unfold trie.hex_prefix_loop.body
    trace_state
    sorry
  · exact ⟨hi, hil, hipar, hlen, ho⟩

theorem nib_lt {path : Slice Std.U8} (hn : ∀ x ∈ bs path.val, x < 16) (i : Nat) (h : i < path.val.length) : (path.val[i]).val < 16 := by
  apply hn
  simp only [bs, List.mem_map]
  exact ⟨path.val[i], List.getElem_mem h, rfl⟩

theorem hex_prefix_spec (path : Slice Std.U8) (leaf : Bool) (hp : path.length ≤ 100) (hn : ∀ x ∈ bs path.val, x < 16) :
    trie.hex_prefix path leaf ⦃ r => bs r.val = hexPrefix leaf (bs path.val) ⦄ := by
  have hbp : path.val.length = path.length := rfl
  unfold trie.hex_prefix
  cases leaf
  · simp only [Bool.false_eq_true, if_false]
    step as ⟨i1, hi1⟩
    simp at hi1
    by_cases hodd : i1 = 1#usize
    · simp only [hodd, if_true]
      have h1 : i1.val = 1 := by rw [hodd]; rfl
      have hodd' : path.length % 2 = 1 := by omega
      have hpos : 0 < path.length := by omega
      have hn0 := nib_lt hn 0 (by omega)
      step*
      trace "ODD false"
      trace_state
      all_goals sorry
    · simp only [hodd, if_false]
      step*
      trace "EVEN false"
      trace_state
      all_goals sorry
  · simp only [if_true]
    step as ⟨i1, hi1⟩
    simp at hi1
    by_cases hodd : i1 = 1#usize
    · simp only [hodd, if_true]
      have h1 : i1.val = 1 := by rw [hodd]; rfl
      have hodd' : path.length % 2 = 1 := by omega
      have hpos : 0 < path.length := by omega
      have hn0 := nib_lt hn 0 (by omega)
      step*
      trace "ODD true"
      trace_state
      all_goals sorry
    · simp only [hodd, if_false]
      step*
      trace "EVEN true"
      trace_state
      all_goals sorry

theorem reference_spec {K : Type} (KI : Keccak K) (kc : List Nat → List Nat)
    (hk : ∀ s : Slice Std.U8, ∃ a, KI.keccak s = ok a ∧ bs a.val = kc (bs s.val)) (encoded : alloc.vec.Vec Std.U8) :
    trie.reference KI encoded ⦃ r => bs r.val = ref kc (bs encoded.val) ⦄ := by
  unfold trie.reference
  by_cases hlt : encoded.length < 32
  · have h : alloc.vec.Vec.len encoded < 32#usize := by simp [UScalar.lt_equiv, hlt]
    simp only [h, if_true]
    refine (WP.spec_ok encoded).mpr ?_
    simp [ref, bs, hlt]
  · have h : ¬ alloc.vec.Vec.len encoded < 32#usize := by simp [UScalar.lt_equiv, hlt]
    simp only [h, if_false]
    obtain ⟨a, ha, hab⟩ := hk (alloc.vec.Vec.deref encoded)
    rw [ha]
    simp only [bind_tc_ok]
    trace_state
    sorry

theorem group_of_spec (keys : alloc.vec.Vec (alloc.vec.Vec Std.U8)) (idxs : alloc.vec.Vec Std.Usize) (depth : Std.Usize) (nibble : Std.U8)
    (hs : ∀ x ∈ idxs.val, x.val < keys.length ∧ depth.val < (kk keys x.val).length) :
    trie.group_of keys idxs depth nibble ⦃ r => r.val.map (·.val) =
      (idxs.val.map (·.val)).filter (fun i => (kk keys i)[depth.val]? == some nibble.val) ⦄ := by
  unfold trie.group_of trie.group_of_loop
  apply loop.spec_decr_nat (fun x : (alloc.vec.Vec Std.Usize) × Std.Usize => idxs.length - x.2.val)
    (fun x => x.2.val ≤ idxs.length ∧ x.1.val.map (·.val) = ((idxs.val.map (·.val)).take x.2.val).filter (fun i => (kk keys i)[depth.val]? == some nibble.val))
  · rintro ⟨g, j⟩ ⟨hj, hg⟩
    simp only at hj hg
    unfold trie.group_of_loop.body
    dsimp only
    by_cases hlt : j < idxs.len
    · simp only [hlt, if_true]
      have hj' : j.val < idxs.length := by simpa [UScalar.lt_equiv] using hlt
      step as ⟨i1, hi1⟩
      have hxmem : i1 ∈ idxs.val := by rw [hi1]; exact List.getElem_mem _
      obtain ⟨hxk, hxd⟩ := hs i1 hxmem
      refine WP.spec_bind (nibble_of_spec keys i1 depth hxk hxd) ?_
      intro i2 hi2
      have hgl : g.val.length = g.length := rfl
      have hil : idxs.val.length = idxs.length := rfl
      have hglen : g.length ≤ j.val := by
        have := congrArg List.length hg
        have h2 : (List.filter (fun i => (kk keys i)[depth.val]? == some nibble.val) (List.take j.val (List.map (fun x => x.val) idxs.val))).length ≤ j.val := by
          calc _ ≤ (List.take j.val (List.map (fun x => x.val) idxs.val)).length := List.length_filter_le _ _
            _ ≤ j.val := by simp
        rw [List.length_map] at this
        omega
      have hvl : idxs.length ≤ Std.Usize.max := idxs.property
      by_cases heq : i2 = nibble
      · simp only [heq, if_true]
        have hpush : g.length < Std.Usize.max := by omega
        step as ⟨g1, hg1⟩
        have hj1 : j.val + 1 ≤ Std.Usize.max := by omega
        step as ⟨j1, hj1'⟩
        trace_state
        sorry
      · simp only [heq, if_false]
        trace_state
        sorry
    · simp only [hlt, if_false]
      trace_state
      sorry
  · simp

end zk_rlp.Proof
