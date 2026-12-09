-- Needs no review (see Proofs.lean). trie::node returns the encoding of the trie's node (OstiaRlp/Trie.lean).
import ZkRlp.TrieRec2
open Aeneas Aeneas.Std Result ControlFlow
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace zk_rlp.Proof
open zk_rlp OstiaRlp
open zk_rlp.Spec (bs)

theorem agreeAt_eq (keys : alloc.vec.Vec (alloc.vec.Vec Std.U8)) (KF : Nat → List Nat) (L : List Nat) (e0 d j : Nat)
    (hK : ∀ x ∈ L, kk keys x = KF x) (he0 : e0 ∈ L) :
    agreeAt keys L e0 d j = agreeK KF L e0 d j := by
  unfold agreeAt agreeK
  rw [Bool.eq_iff_iff]
  simp only [List.all_eq_true]
  constructor
  · intro h x hx
    have := h x hx
    rwa [hK x hx, hK e0 he0] at this
  · intro h x hx
    have := h x hx
    rwa [hK x hx, hK e0 he0]

theorem agree_all {KF : Nat → List Nat} {L : List Nat} {e0 d t : Nat} (h : agreeK KF L e0 d t = true) :
    ∀ x ∈ L, (KF x)[d + t]? = (KF e0)[d + t]? := by
  unfold agreeK at h
  rw [List.all_eq_true] at h
  intro x hx
  simpa using h x hx

theorem node_main {K : Type} {KI : Keccak K} {kc : List Nat → List Nat} {keys : alloc.vec.Vec (alloc.vec.Vec Std.U8)} {data : Slice Std.U8}
    {spans : alloc.vec.Vec rlp.Span} {KF VF : Nat → List Nat} (env : Env KI kc keys data spans KF VF) :
    ∀ (μ : Nat) (idxs : alloc.vec.Vec Std.Usize) (depth : Std.Usize) (F : Nat), 18 - depth.val = μ → depth.val ≤ 18 →
      TInv keys.length spans.length KF (idxs.val.map (·.val)) depth.val →
      (∀ x ∈ idxs.val.map (·.val), (KF x).length + 1 ≤ F + depth.val) →
      NodeOk KI kc keys data spans KF VF idxs depth F := by
  intro μ
  induction μ using Nat.strong_induction_on with
  | _ μ IH =>
  intro idxs depth F hμ hd18 hinv hF
  unfold NodeOk
  rw [trie.node]
  have hbig := usize_max_big
  have hdl := env.dlen
  by_cases h1 : alloc.vec.Vec.len idxs = 1#usize
  · -- a leaf
    simp only [h1, if_true]
    have hl1 : idxs.length = 1 := by
      have := congrArg UScalar.val h1
      simpa using this
    obtain ⟨x, hx⟩ := List.length_eq_one_iff.mp hl1
    try simp only [alloc.vec.Vec.index_slice_index]
    step with (alloc.vec.Vec.index_usize_spec idxs 0#usize (by simp [hl1])) as ⟨i1, hi1⟩
    have h3 : idxs.val[0]? = some i1 := by
      rw [hi1]; simp [List.getElem?_eq_getElem (show 0 < idxs.val.length by simp [hx])]
    have hxi1 : x = i1 := by rw [hx] at h3; simpa using h3
    have hxi : idxs.val = [i1] := by rw [hx, hxi1]
    have hLi : idxs.val.map (·.val) = [i1.val] := by rw [hxi]; rfl
    have hxL : i1.val ∈ idxs.val.map (·.val) := by rw [hLi]; simp
    obtain ⟨hxk, hxs⟩ := hinv.inb _ hxL
    have hKx := env.keyv i1.val hxk
    have hdv : depth.val ≤ (KF i1.val).length := hinv.ag.1 _ hxL
    have h18x := env.k18 i1.val hxk
    obtain ⟨sp, hsp, hsp1, hsp2, hVx⟩ := env.spanv i1.val hxs
    try simp only [alloc.vec.Vec.index_slice_index]
    step with (alloc.vec.Vec.index_usize_spec keys i1 hxk) as ⟨v, hv⟩
    have hvk0 : kk keys i1.val = bs v.val := by
      simp [kk, Kd, hv, List.getElem?_map, List.getElem?_eq_getElem hxk]
    have hvk : bs v.val = KF i1.val := by rw [← hvk0, hKx]
    have hvl : v.length = (KF i1.val).length := by
      have := congrArg List.length hvk
      simpa [bs] using this
    have hrf : ({ start := depth } : core.ops.range.RangeFrom Std.Usize).start ≤ v.length := by
      show depth.val ≤ v.length
      omega
    step with (alloc.vec.Vec.index_RangeFrom_spec v { start := depth } hrf) as ⟨s, hs, hsl⟩
    have hbs : bs s.val = (KF i1.val).drop depth.val := by
      rw [hs, ← hvk]
      simp [bs, List.map_drop]
    have hsl18 : s.length ≤ 100 := by
      show s.length ≤ 100
      simp only [] at hsl
      omega
    have hn16 : ∀ n ∈ bs s.val, n < 16 := by
      rw [hbs]
      intro n hn
      exact env.k16 _ hxk n (List.mem_of_mem_drop hn)
    step with (hex_prefix_spec s true hsl18 hn16) as ⟨v1, hv1⟩
    have hhp := length_hexPrefix true ((KF i1.val).drop depth.val)
    have hv1len : v1.length ≤ 20 := by
      have h2 := congrArg List.length hv1
      have h3 : (bs v1.val).length = v1.length := by simp [bs]
      have h4 : ((KF i1.val).drop depth.val).length = (KF i1.val).length - depth.val := by simp
      rw [hbs] at h2
      omega
    step with (string_spec (alloc.vec.Vec.deref v1) (by rw [deref_length]; omega)) as ⟨leaf, hleaf⟩
    have hleafv : bs leaf.val = encStr (hexPrefix true ((KF i1.val).drop depth.val)) := by
      rw [hleaf, deref_val, hv1, hbs]
    have hleafl : leaf.length ≤ 40 := by
      have h2 := length_encStr (hexPrefix true ((KF i1.val).drop depth.val)) (by omega)
      have h3 : (bs leaf.val).length = leaf.length := by simp [bs]
      rw [hleafv] at h3
      have h4 : ((KF i1.val).drop depth.val).length = (KF i1.val).length - depth.val := by simp
      omega
    try simp only [alloc.vec.Vec.index_slice_index]
    step with (alloc.vec.Vec.index_usize_spec spans i1 hxs) as ⟨sp', hsp'⟩
    have h2 : spans.val[i1.val]? = some sp' := by
      rw [hsp']; simp [List.getElem?_eq_getElem hxs]
    have hsp'sp : sp' = sp := Option.some.inj (h2.symm.trans hsp)
    have hr0 : sp'.start.val ≤ sp'.«end».val := by rw [hsp'sp]; exact hsp1
    have hr1 : sp'.«end».val ≤ data.length := by rw [hsp'sp]; exact hsp2
    have hr0' : ({ start := sp'.start, «end» := sp'.«end» } : core.ops.range.Range Std.Usize).start ≤
        ({ start := sp'.start, «end» := sp'.«end» } : core.ops.range.Range Std.Usize).«end» := by
      show sp'.start.val ≤ sp'.«end».val
      exact hr0
    have hr1' : ({ start := sp'.start, «end» := sp'.«end» } : core.ops.range.Range Std.Usize).«end» ≤ data.length := by
      show sp'.«end».val ≤ data.length
      exact hr1
    step with (core.slice.index.SliceIndexRangeUsizeSlice.index.step_spec { start := sp'.start, «end» := sp'.«end» } data hr0' hr1') as ⟨s3, hs3, hs3l⟩
    have hs3v : bs s3.val = VF i1.val := by
      rw [hVx, ← hsp'sp, hs3]
      simp [bs, List.slice, List.map_drop, List.map_take]
    have hs3len : s3.length ≤ data.length := by
      show s3.length ≤ data.length
      simp only [] at hs3l
      omega
    step with (string_spec s3 (by omega)) as ⟨v2, hv2⟩
    have hv2v : bs v2.val = encStr (VF i1.val) := by rw [hv2, hs3v]
    have hv2l : v2.length ≤ data.length + 9 := by
      have h2 := length_encStr (VF i1.val) (by
        have := (VF i1.val).length
        have h5 : (bs s3.val).length = s3.length := by simp [bs]
        rw [hs3v] at h5
        omega)
      have h3 : (bs v2.val).length = v2.length := by simp [bs]
      rw [hv2v] at h3
      have h5 : (bs s3.val).length = s3.length := by simp [bs]
      rw [hs3v] at h5
      omega
    have hext : leaf.length + (alloc.vec.Vec.deref v2).length ≤ Std.Usize.max := by
      rw [deref_length]; omega
    step as ⟨leaf1, hleaf1⟩
    have hl1l : leaf1.length ≤ data.length + 49 := by
      have : leaf1.val.length = leaf.val.length + v2.val.length := by simp [hleaf1, deref_val]
      have h5 : leaf1.val.length = leaf1.length := rfl
      have h6 : leaf.val.length = leaf.length := rfl
      have h7 : v2.val.length = v2.length := rfl
      omega
    step with (list_of_spec (alloc.vec.Vec.deref leaf1) (by rw [deref_length]; omega)) as ⟨r, hr⟩
    obtain ⟨F', rfl⟩ : ∃ F', F = F' + 1 := ⟨F - 1, by have := hF _ hxL; omega⟩
    have hPb : bs (alloc.vec.Vec.deref leaf1).val =
        enc (.str (hexPrefix true ((KF i1.val).drop depth.val))) ++ enc (.str (VF i1.val)) := by
      rw [deref_val, hleaf1, bs_append, hleafv, deref_val, hv2v]
      rfl
    have hlen : (alloc.vec.Vec.deref leaf1).length = (enc (.str (hexPrefix true ((KF i1.val).drop depth.val))) ++ enc (.str (VF i1.val))).length := by
      rw [← hPb]; simp [bs]
    rw [hLi]
    show bs r.val = nodeF kc (F' + 1) depth.val [(KF i1.val, VF i1.val)]
    rw [nodeF_leaf, hr, hPb, hlen]
    rfl
  · -- not a leaf
    simp only [h1, if_false]
    sorry

end zk_rlp.Proof
