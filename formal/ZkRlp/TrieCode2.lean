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

theorem packNibbles_drop_two (L : List Nat) (j : Nat) (h : j + 1 < L.length) :
    packNibbles (L.drop j) = (16 * L[j]'(by omega) + L[j + 1]'h) :: packNibbles (L.drop (j + 2)) := by
  have e1 := List.drop_eq_getElem_cons (l := L) (i := j) (by omega)
  have e2 := List.drop_eq_getElem_cons (l := L) (i := j + 1) h
  rw [e1, e2]
  simp [packNibbles]

theorem packNibbles_drop_short (L : List Nat) (j : Nat) (h : L.length ≤ j + 1) : packNibbles (L.drop j) = [] := by
  have hl : (L.drop j).length ≤ 1 := by simp; omega
  match hd : L.drop j with
  | [] => simp [packNibbles]
  | [a] => simp [packNibbles]
  | a :: b :: t => rw [hd] at hl; simp at hl

theorem nib_lt {path : Slice Std.U8} (hn : ∀ x ∈ bs path.val, x < 16) (i : Nat) (h : i < path.val.length) : (path.val[i]).val < 16 := by
  apply hn
  simp only [bs, List.mem_map]
  exact ⟨path.val[i], List.getElem_mem h, rfl⟩

theorem hex_prefix_loop_spec (path : Slice Std.U8) (hn : ∀ x ∈ bs path.val, x < 16)
    (out : alloc.vec.Vec Std.U8) (i : Std.Usize) (hil : i.val ≤ path.length) (hp : path.length ≤ 100)
    (hlen : out.length ≤ 1 + i.val) :
    trie.hex_prefix_loop path out i ⦃ r => bs r.val = bs out.val ++ packNibbles ((bs path.val).drop i.val) ⦄ := by
  unfold trie.hex_prefix_loop
  have hpl : path.val.length = path.length := rfl
  have hbl : (bs path.val).length = path.length := by simp [bs]
  apply loop.spec_decr_nat (fun x : (alloc.vec.Vec Std.U8) × Std.Usize => path.length - x.2.val)
    (fun x => x.2.val ≤ path.length ∧ x.1.length ≤ 1 + x.2.val ∧
      bs x.1.val ++ packNibbles ((bs path.val).drop x.2.val) = bs out.val ++ packNibbles ((bs path.val).drop i.val))
  · rintro ⟨o, j⟩ ⟨hjl, holen, hoj⟩
    simp only at hjl holen hoj
    unfold trie.hex_prefix_loop.body
    have hbig := usize_max_big
    have hoo : o.val.length = o.length := rfl
    by_cases hlt : j.val + 1 < path.length
    · have hj1 : j.val + 1 ≤ Std.Usize.max := by omega
      step as ⟨i1, hi1⟩
      have hc : i1 < Slice.len path := by simp [Slice.len, UScalar.lt_equiv, hi1, hlt]
      simp only [hc, if_true]
      have hjb : j.val < path.val.length := by omega
      have hj1b : j.val + 1 < path.val.length := by omega
      step as ⟨i3, hi3⟩
      have hi3v : i3.val < 16 := by rw [hi3]; exact nib_lt hn _ hjb
      step as ⟨i4, hi4⟩
      step as ⟨i5, hi5⟩
      have hi5v : i5.val < 16 := by
        rw [hi5]
        have := nib_lt hn i1.val (by omega)
        exact this
      step as ⟨i6, hi6⟩
      step as ⟨out1, hout1⟩
      step as ⟨i7, hi7⟩
      try simp only [WP.spec_ok]
      refine ⟨by omega, ?_, ?_, by omega⟩
      · have : out1.val.length = o.val.length + 1 := by simp [hout1]
        have h2 : out1.val.length = out1.length := rfl
        omega
      · have hdt := packNibbles_drop_two (bs path.val) j.val (by omega)
        have hv : i7.val = j.val + 2 := by omega
        rw [hv, ← hoj, hdt]
        have hb1 : (bs path.val)[j.val]'(by omega) = i3.val := by
          simp [bs, hi3]
        have hb2 : (bs path.val)[j.val + 1]'(by omega) = i5.val := by
          simp [bs, hi5, hi1]
        rw [hb1, hb2]
        simp only [hout1, bs, List.map_append, List.map_cons, List.map_nil]
        have : i6.val = 16 * i3.val + i5.val := by omega
        simp [this]
    · have hjn : path.length ≤ j.val + 1 := by omega
      step as ⟨i1, hi1⟩
      have hc : ¬ i1 < Slice.len path := by simp [Slice.len, UScalar.lt_equiv, hi1]; omega
      simp only [hc, if_false, WP.spec_ok]
      rw [packNibbles_drop_short _ _ (by omega)] at hoj
      simpa using hoj
  · exact ⟨hil, hlen, rfl⟩

theorem hex_prefix_spec (path : Slice Std.U8) (leaf : Bool) (hp : path.length ≤ 100) (hn : ∀ x ∈ bs path.val, x < 16) :
    trie.hex_prefix path leaf ⦃ r => bs r.val = hexPrefix leaf (bs path.val) ⦄ := by
  have hbp : path.val.length = path.length := rfl
  have hbl : (bs path.val).length = path.length := by simp [bs]
  have hbig := usize_max_big
  have hli := Slice.len_val path
  unfold trie.hex_prefix
  cases leaf
  · simp only [Bool.false_eq_true, if_false]
    step as ⟨i1, hi1⟩
    by_cases hodd : i1 = 1#usize
    · simp only [hodd, if_true]
      have h1 : i1.val = 1 := by rw [hodd]; rfl
      have hodd' : path.length % 2 = 1 := by omega
      have hpos : 0 < path.length := by omega
      have hn0 := nib_lt hn 0 (by omega)
      step as ⟨x1, hx1⟩
      step as ⟨x2, hx2⟩
      step as ⟨x3, hx3⟩
      step as ⟨x4, hx4⟩
      step as ⟨x, hx⟩
      refine WP.spec_mono (hex_prefix_loop_spec path hn x 1#usize (by simp; omega) hp (by simp [hx, alloc.vec.Vec.new])) ?_
      intro r hr
      rw [hr]
      have hne : bs path.val ≠ [] := List.length_pos_iff.mp (by rw [hbl]; exact hpos)
      obtain ⟨n, t, hP⟩ := List.exists_cons_of_ne_nil hne
      have hn0' : n = path.val[0].val := by
        have : (bs path.val)[0]'(by omega) = path.val[0].val := by simp [bs]
        rw [← this]; simp [hP]
      have hmod : ¬ (bs path.val).length % 2 = 0 := by omega
      have hx3v : x3.val = n := by rw [hx3, hn0']
      have hx4v : x4.val = 16 + n := by omega
      have ht : (t.length + 1) % 2 = 1 := by have := hbl; rw [hP] at this; simp at this; omega
      simp only [hexPrefix, hmod, if_false, hP]
      simp [bs, hx, hx4v, alloc.vec.Vec.new, hP, ht]
    · simp only [hodd, if_false]
      have h1 : i1.val ≠ 1 := fun h => hodd (by apply UScalar.eq_of_val_eq; simpa using h)
      have hmod : (bs path.val).length % 2 = 0 := by omega
      step as ⟨x1, hx1⟩
      step as ⟨x, hx⟩
      refine WP.spec_mono (hex_prefix_loop_spec path hn x 0#usize (by simp) hp (by simp [hx, alloc.vec.Vec.new])) ?_
      intro r hr
      rw [hr]
      simp only [hexPrefix, hmod, if_true]
      simp [bs, hx, hx1, alloc.vec.Vec.new]
  · simp only [if_true]
    step as ⟨i1, hi1⟩
    by_cases hodd : i1 = 1#usize
    · simp only [hodd, if_true]
      have h1 : i1.val = 1 := by rw [hodd]; rfl
      have hodd' : path.length % 2 = 1 := by omega
      have hpos : 0 < path.length := by omega
      have hn0 := nib_lt hn 0 (by omega)
      step as ⟨x1, hx1⟩
      step as ⟨x2, hx2⟩
      step as ⟨x3, hx3⟩
      step as ⟨x4, hx4⟩
      step as ⟨x, hx⟩
      refine WP.spec_mono (hex_prefix_loop_spec path hn x 1#usize (by simp; omega) hp (by simp [hx, alloc.vec.Vec.new])) ?_
      intro r hr
      rw [hr]
      have hne : bs path.val ≠ [] := List.length_pos_iff.mp (by rw [hbl]; exact hpos)
      obtain ⟨n, t, hP⟩ := List.exists_cons_of_ne_nil hne
      have hn0' : n = path.val[0].val := by
        have : (bs path.val)[0]'(by omega) = path.val[0].val := by simp [bs]
        rw [← this]; simp [hP]
      have hmod : ¬ (bs path.val).length % 2 = 0 := by omega
      have hx3v : x3.val = n := by rw [hx3, hn0']
      have hx4v : x4.val = 48 + n := by omega
      have ht : (t.length + 1) % 2 = 1 := by have := hbl; rw [hP] at this; simp at this; omega
      simp only [hexPrefix, hmod, if_false, hP, if_true]
      simp [bs, hx, hx4v, alloc.vec.Vec.new, hP, ht]
    · simp only [hodd, if_false]
      have h1 : i1.val ≠ 1 := fun h => hodd (by apply UScalar.eq_of_val_eq; simpa using h)
      have hmod : (bs path.val).length % 2 = 0 := by omega
      step as ⟨x1, hx1⟩
      step as ⟨x, hx⟩
      refine WP.spec_mono (hex_prefix_loop_spec path hn x 0#usize (by simp) hp (by simp [hx, alloc.vec.Vec.new])) ?_
      intro r hr
      rw [hr]
      simp only [hexPrefix, hmod, if_true]
      simp [bs, hx, hx1, alloc.vec.Vec.new]

theorem reference_spec {K : Type} (KI : Keccak K) (kc : List Nat → List Nat)
    (hk : ∀ s : Slice Std.U8, KI.keccak s ⦃ a => bs a.val = kc (bs s.val) ⦄) (encoded : alloc.vec.Vec Std.U8) :
    trie.reference KI encoded ⦃ r => bs r.val = ref kc (bs encoded.val) ⦄ := by
  unfold trie.reference
  by_cases hlt : encoded.length < 32
  · have h : alloc.vec.Vec.len encoded < 32#usize := by simp [UScalar.lt_equiv, hlt]
    simp only [h, if_true]
    refine (WP.spec_ok encoded).mpr ?_
    simp [ref, bs, hlt]
  · have h : ¬ alloc.vec.Vec.len encoded < 32#usize := by simp [UScalar.lt_equiv, hlt]
    simp only [h, if_false]
    try dsimp only
    refine WP.spec_bind (hk (alloc.vec.Vec.deref encoded)) ?_
    intro a ha
    step as ⟨s1, hs1⟩
    have hs1v : s1.val = a.val := by rw [hs1]; exact Array.val_to_slice a
    have hs1l : s1.length = 32 := by rw [hs1, Array.length_to_slice]; rfl
    have hbig := usize_max_big
    refine WP.spec_mono (string_spec s1 (by omega)) ?_
    intro v hv
    have hlt2 : ¬ (bs encoded.val).length < 32 := by simpa [bs] using hlt
    simp only [ref, if_neg hlt2]
    rw [hv, hs1v, ha]
    first | rfl | simp [enc, alloc.vec.Vec.deref]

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
      have hxj : (idxs.val.map (·.val))[j.val]? = some i1.val := by
        simp [List.getElem?_map, List.getElem?_eq_getElem (show j.val < idxs.val.length from hj'), hi1]
      by_cases heq : i2 = nibble
      · simp only [heq, if_true]
        have hpush : g.length < Std.Usize.max := by omega
        step as ⟨g1, hg1⟩
        have hj1 : j.val + 1 ≤ Std.Usize.max := by omega
        step as ⟨j1, hj1'⟩
        try simp only [WP.spec_ok]
        refine ⟨by omega, ?_, by omega⟩
        have hpred : ((kk keys i1.val)[depth.val]? == some nibble.val) = true := by
          rw [hi2, heq]; simp
        rw [hj1', List.take_succ, hxj, Option.toList_some, List.filter_append, ← hg, hg1]
        simp [hpred]
      · simp only [heq, if_false]
        have hj1 : j.val + 1 ≤ Std.Usize.max := by omega
        step as ⟨j1, hj1'⟩
        try simp only [WP.spec_ok]
        refine ⟨by omega, ?_, by omega⟩
        have hpred : ((kk keys i1.val)[depth.val]? == some nibble.val) = false := by
          rw [hi2]
          have : i2.val ≠ nibble.val := fun h => heq (UScalar.eq_of_val_eq h)
          simp [this]
        rw [hj1', List.take_succ, hxj, Option.toList_some, List.filter_append, ← hg]
        simp [hpred]
    · simp only [hlt, if_false, WP.spec_ok]
      have hjn : j.val = idxs.length := by
        have : ¬ j.val < idxs.length := by simpa [UScalar.lt_equiv] using hlt
        omega
      rw [hg, hjn]
      have : idxs.length = (idxs.val.map (·.val)).length := by simp
      rw [this, List.take_length]
  · simp

end zk_rlp.Proof
