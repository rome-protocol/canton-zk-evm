-- Needs no review (see Proofs.lean). trie::ordered_root returns the root of the ordered trie of OstiaRlp/Trie.lean.
import ZkRlp.TrieRec3
open Aeneas Aeneas.Std Result ControlFlow
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace zk_rlp.Proof
open zk_rlp OstiaRlp
open zk_rlp.Spec (bs)

theorem kk_push_lt (ks ks1 : alloc.vec.Vec (alloc.vec.Vec Std.U8)) (v : alloc.vec.Vec Std.U8) (h : ks1.val = ks.val ++ [v]) (t : Nat)
    (ht : t < ks.length) : kk ks1 t = kk ks t := by
  have hl : t < (Kd ks).length := by simpa [Kd] using ht
  simp only [kk, Kd, h, List.map_append]
  rw [List.getElem?_append_left (by simpa using ht)]

theorem kk_push_eq (ks ks1 : alloc.vec.Vec (alloc.vec.Vec Std.U8)) (v : alloc.vec.Vec Std.U8) (h : ks1.val = ks.val ++ [v]) :
    kk ks1 ks.length = bs v.val := by
  simp only [kk, Kd, h, List.map_append]
  rw [List.getElem?_append_right (by simp)]
  simp

theorem entriesFrom_eq (vals : List (List Nat)) : ∀ s, entriesFrom s vals =
    (List.range' s vals.length).map (fun i => (keyOf i, (vals[i - s]?).getD [])) := by
  induction vals with
  | nil => intro s; simp [entriesFrom]
  | cons v vs ih =>
    intro s
    simp only [entriesFrom, List.length_cons, List.range'_succ, List.map_cons]
    rw [ih (s + 1)]
    congr 1
    · simp [keyOf]
    · apply List.map_congr_left
      intro i hi
      have hi' := List.mem_range'_1.mp hi
      have : i - s = (i - (s + 1)) + 1 := by omega
      simp [this]

theorem le_maxKeyLen : ∀ (m : List Entry) (a : Nat), a ≤ m.foldl (fun a e => max a e.1.length) a ∧
    ∀ e ∈ m, e.1.length ≤ m.foldl (fun a e => max a e.1.length) a
  | [], a => by simp
  | x :: t, a => by
    have ih := le_maxKeyLen t (max a x.1.length)
    simp only [List.foldl_cons]
    refine ⟨le_trans (le_max_left _ _) ih.1, ?_⟩
    intro e he
    rcases List.mem_cons.mp he with rfl | he
    · exact le_trans (le_max_right _ _) ih.1
    · exact ih.2 e he

theorem ordered_loop_spec (spans : alloc.vec.Vec rlp.Span) :
    ∀ (keys : alloc.vec.Vec (alloc.vec.Vec Std.U8)) (all : alloc.vec.Vec Std.Usize) (i : Std.Usize), i.val ≤ spans.length →
      keys.length = i.val → (∀ j < i.val, kk keys j = keyOf j) → all.val.map (·.val) = List.range i.val →
      trie.ordered_root_loop spans keys all i ⦃ r =>
        r.1.length = spans.length ∧ (∀ j < spans.length, kk r.1 j = keyOf j) ∧ r.2.val.map (·.val) = List.range spans.length ⦄ := by
  intro keys all i hi hkl hk hall
  unfold trie.ordered_root_loop
  have hbig := usize_max_big
  have hsl : spans.length ≤ Std.Usize.max := spans.property
  have hlt64 := usize_max_lt
  apply loop.spec_decr_nat (fun x : (alloc.vec.Vec (alloc.vec.Vec Std.U8)) × (alloc.vec.Vec Std.Usize) × Std.Usize => spans.length - x.2.2.val)
    (fun x => x.2.2.val ≤ spans.length ∧ x.1.length = x.2.2.val ∧ (∀ j < x.2.2.val, kk x.1 j = keyOf j) ∧
      x.2.1.val.map (·.val) = List.range x.2.2.val)
  · rintro ⟨ks, al, j⟩ ⟨hj, hkl', hk', hal'⟩
    simp only at hj hkl' hk' hal'
    unfold trie.ordered_root_loop.body
    by_cases hlt : j < alloc.vec.Vec.len spans
    · simp only [hlt, if_true]
      have hj' : j.val < spans.length := by simpa [UScalar.lt_equiv] using hlt
      step as ⟨i2, hi2⟩
      step with (be_bytes_spec i2) as ⟨v, hv, hvl⟩
      have hbe : (be i2.val).length ≤ 8 := by
        have := congrArg List.length hv
        simp [bs] at this
        have h5 : v.val.length = v.length := rfl
        omega
      step with (string_spec (alloc.vec.Vec.deref v) (by rw [deref_length]; omega)) as ⟨v1, hv1⟩
      have hbe' : (be j.val).length ≤ 8 := by rw [← hi2]; exact hbe
      have hv1b : bs v1.val = encStr (be j.val) := by rw [hv1, deref_val, hv, hi2]
      have hv1l : v1.length ≤ 17 := by
        have h2 := length_encStr (be j.val) (by omega)
        have h3 : (bs v1.val).length = v1.length := by simp [bs]
        rw [hv1b] at h3
        omega
      step with (nibbles_spec (alloc.vec.Vec.deref v1) (by rw [deref_length]; omega)) as ⟨v2, hv2⟩
      have hv2b : bs v2.val = keyOf j.val := by
        rw [hv2, deref_val, hv1b]
        rfl
      have hpush : ks.length < Std.Usize.max := by omega
      step as ⟨ks1, hks1⟩
      have hpush2 : al.length < Std.Usize.max := by
        have : al.val.length = j.val := by
          have := congrArg List.length hal'
          simpa using this
        have h5 : al.val.length = al.length := rfl
        omega
      step as ⟨al1, hal1⟩
      step as ⟨j1, hj1⟩
      try simp only [WP.spec_ok]
      refine ⟨by omega, ?_, ?_, ?_, by omega⟩
      · have : ks1.val.length = ks.val.length + 1 := by simp [hks1]
        have h5 : ks1.val.length = ks1.length := rfl
        have h6 : ks.val.length = ks.length := rfl
        omega
      · intro t ht
        by_cases htj : t < j.val
        · rw [kk_push_lt ks ks1 v2 hks1 t (by omega)]
          exact hk' t htj
        · have : t = j.val := by omega
          have h7 := kk_push_eq ks ks1 v2 (by simpa using hks1)
          rw [this]
          rw [hkl'] at h7
          rw [h7]
          exact hv2b
      · rw [hal1, hj1, List.range_succ, ← hal']
        simp
    · simp only [hlt, if_false, WP.spec_ok]
      have hjn : j.val = spans.length := by
        have : ¬ j.val < spans.length := by simpa [UScalar.lt_equiv] using hlt
        omega
      refine ⟨by omega, ?_, ?_⟩
      · rw [hjn] at hk'; exact hk'
      · rw [hjn] at hal'; exact hal'
  · exact ⟨hi, hkl, hk, hall⟩

/-- The values of the spans: the bytes of `data` they cover. -/
def spanVals (data : Slice Std.U8) (spans : alloc.vec.Vec rlp.Span) : List (List Nat) :=
  spans.val.map fun s => ((bs data.val).drop s.start.val).take (s.«end».val - s.start.val)

theorem ordered_root_main {K : Type} {KI : Keccak K} {kc : List Nat → List Nat}
    (hk : ∀ s : Slice Std.U8, KI.keccak s ⦃ a => bs a.val = kc (bs s.val) ⦄) (data : Slice Std.U8) (spans : alloc.vec.Vec rlp.Span)
    (hdl : data.length + 100 ≤ Std.Usize.max) (hsp : ∀ s ∈ spans.val, s.start.val ≤ s.«end».val ∧ s.«end».val ≤ data.length) :
    trie.ordered_root KI data spans ⦃ r => bs r.val = orderedRoot kc (spanVals data spans) ⦄ := by
  unfold trie.ordered_root
  have hbig := usize_max_big
  have hlt64 := usize_max_lt
  have hsl : spans.length ≤ Std.Usize.max := spans.property
  step as ⟨b, hb⟩
  by_cases hge : spans.length = 0
  · have hbt : b = true := by rw [hb]; simp [hge]
    simp only [hbt, if_true]
    have hsn : spans.val = [] := List.length_eq_zero_iff.mp hge
    step as ⟨s1, hs1⟩
    have hs1v : bs s1.val = [128] := by
      rw [hs1, Array.val_to_slice]
      simp [bs, Array.make]
    refine WP.spec_mono (hk s1) ?_
    intro a ha
    rw [ha, hs1v]
    simp [orderedRoot, spanVals, hsn, trieRoot, trieNode, entriesFrom, maxKeyLen, nodeF, enc, encStr, lenHeader]
  · have hbf : b = false := by
      cases hbb : b
      · rfl
      · exact absurd (hb.mp hbb) hge
    simp only [hbf, Bool.false_eq_true, if_false]
    step with (ordered_loop_spec spans (alloc.vec.Vec.new (alloc.vec.Vec Std.U8)) (alloc.vec.Vec.new Std.Usize) 0#usize
      (by simp) (by simp) (by simp) (by simp)) as ⟨res, hres1, hres2, hres3⟩
    obtain ⟨keys, all⟩ := res
    try simp only at hres1 hres2 hres3
    -- the environment of the trie code
    let VF : Nat → List Nat := fun i => ((spanVals data spans)[i]?).getD []
    have hnk : keys.length = spans.length := hres1
    have env : Env KI kc keys data spans keyOf VF :=
      { hk := hk
        keyv := fun i hi => hres2 i (by omega)
        k18 := fun i hi => keyOf_length_le i (by omega)
        k16 := fun i hi => keyOf_lt16 i (by omega)
        spanv := by
          intro i hi
          have hi' : i < spans.val.length := hi
          refine ⟨spans.val[i], List.getElem?_eq_getElem hi', (hsp _ (List.getElem_mem hi')).1, (hsp _ (List.getElem_mem hi')).2, ?_⟩
          simp [VF, spanVals, List.getElem?_map, List.getElem?_eq_getElem hi']
        dlen := hdl }
    have hallL : all.val.map (·.val) = List.range spans.length := hres3
    have hn0 : 0 < spans.length := Nat.pos_of_ne_zero hge
    have tinv : TInv keys.length spans.length keyOf (all.val.map (·.val)) (0#usize).val := by
      rw [hallL]
      refine ⟨?_, List.nodup_range, ?_, ?_, ?_, ?_⟩
      · intro h
        have := congrArg List.length h
        simp at this
        omega
      · intro i hi
        have := List.mem_range.mp hi
        omega
      · intro a ha b hb h
        have ha' := List.mem_range.mp ha
        have hb' := List.mem_range.mp hb
        exact keyOf_prefix_free a b (by omega) (by omega) h
      · refine ⟨fun a ha => by simp, fun a ha b hb => by simp⟩
      · intro i hi
        have := List.mem_range.mp hi
        exact keyOf_length_le i (by omega)
    have hents : Ents keyOf VF (List.range spans.length) = entriesFrom 0 (spanVals data spans) := by
      rw [entriesFrom_eq, List.range_eq_range']
      have hlen : (spanVals data spans).length = spans.length := by simp [spanVals]
      rw [hlen]
      simp only [Ents]
      apply List.map_congr_left
      intro i hi
      simp [VF]
    set m := entriesFrom 0 (spanVals data spans) with hm
    have hF : ∀ x ∈ all.val.map (·.val), (keyOf x).length + 1 ≤ (maxKeyLen m + 1) + (0#usize).val := by
      intro x hx
      rw [hallL] at hx
      have hx' := List.mem_range.mp hx
      have hmem : (keyOf x, VF x) ∈ m := by
        rw [← hents]
        simp only [Ents, List.mem_map]
        exact ⟨x, hx, rfl⟩
      have h2 : (keyOf x).length ≤ maxKeyLen m := (le_maxKeyLen m 0).2 _ hmem
      have h3 : (0#usize).val = 0 := by simp
      omega
    have hnode : trie.node KI keys data spans all 0#usize ⦃ r => bs r.val = nodeF kc (maxKeyLen m + 1) (0#usize).val (Ents keyOf VF (all.val.map (·.val))) ⦄ :=
      node_main env 18 all 0#usize (maxKeyLen m + 1) (by simp) (by simp) tinv hF
    step with hnode as ⟨v, hv⟩
    refine WP.spec_mono (hk (alloc.vec.Vec.deref v)) ?_
    intro a ha
    rw [ha, deref_val, hv, hallL, hents]
    rfl

end zk_rlp.Proof
