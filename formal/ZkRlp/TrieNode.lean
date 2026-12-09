-- Needs no review (see Proofs.lean). The loops of trie::node that find how many nibbles the keys of a group share.
import ZkRlp.TrieCode2
open Aeneas Aeneas.Std Result ControlFlow
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace zk_rlp.Proof
open zk_rlp OstiaRlp
open zk_rlp.Spec (bs)

/-- Whether every key of `idxs` has, at the nibble `depth + j`, what the key `e0` has. -/
def agreeAt (keys : alloc.vec.Vec (alloc.vec.Vec Std.U8)) (idxs : List Nat) (e0 depth j : Nat) : Bool :=
  idxs.all (fun x => (kk keys x)[depth + j]? == (kk keys e0)[depth + j]?)

theorem shared_inner_spec (keys : alloc.vec.Vec (alloc.vec.Vec Std.U8)) (idxs : alloc.vec.Vec Std.Usize) (depth shared : Std.Usize)
    (want : Std.U8) (agree : Bool)
    (hs : ∀ x ∈ idxs.val, x.val < keys.length ∧ depth.val + shared.val < (kk keys x.val).length)
    (h18 : ∀ x ∈ idxs.val, (kk keys x.val).length ≤ 18) :
    trie.node_loop0_loop0 keys idxs depth shared agree want 0#usize ⦃ r =>
      (r = true ↔ agree = true ∧ ∀ x ∈ idxs.val, (kk keys x.val)[depth.val + shared.val]? = some want.val) ⦄ := by
  unfold trie.node_loop0_loop0
  apply loop.spec_decr_nat (fun x : Bool × Std.Usize => idxs.length - x.2.val)
    (fun x => x.2.val ≤ idxs.length ∧
      ((x.1 = true ↔ agree = true ∧ ∀ y ∈ idxs.val.take x.2.val, (kk keys y.val)[depth.val + shared.val]? = some want.val)))
  · rintro ⟨ag, jj⟩ ⟨hjj, hag⟩
    simp only at hjj hag
    unfold trie.node_loop0_loop0.body
    have hvl : idxs.length ≤ Std.Usize.max := idxs.property
    have hbig := usize_max_big
    by_cases hA : ag = true
    · simp only [hA, if_true]
      by_cases hlt : jj < alloc.vec.Vec.len idxs
      · simp only [hlt, if_true]
        have hj' : jj.val < idxs.length := by simpa [UScalar.lt_equiv] using hlt
        step as ⟨i1, hi1⟩
        have hxm : i1 ∈ idxs.val := by rw [hi1]; exact List.getElem_mem _
        obtain ⟨hxk, hxd⟩ := hs i1 hxm
        have h18' := h18 i1 hxm
        step as ⟨i2, hi2⟩
        refine WP.spec_bind (nibble_of_spec keys i1 i2 hxk (by rw [hi2]; exact hxd)) ?_
        intro i3 hi3
        rw [hi2] at hi3
        have htake : idxs.val.take (jj.val + 1) = idxs.val.take jj.val ++ [i1] := by
          rw [List.take_succ, show idxs.val[jj.val]? = some i1 by simp [hi1, List.getElem?_eq_getElem hj']]
          rfl
        by_cases hw : i3 = want
        · have h' : (i3 != want) = false := by simp [hw]
          simp only [h', Bool.false_eq_true, if_false]
          step as ⟨j1, hj1⟩
          try simp only [WP.spec_ok]
          refine ⟨by omega, ?_, by omega⟩
          have hP : (kk keys i1.val)[depth.val + shared.val]? = some want.val := by rw [hi3, hw]
          rw [hj1, htake]
          simp [List.forall_mem_append, hP, hA] at hag ⊢
          exact hag
        · have h' : (i3 != want) = true := by simp [hw]
          simp only [h', if_true]
          step as ⟨j1, hj1⟩
          try simp only [WP.spec_ok]
          refine ⟨by omega, ?_, by omega⟩
          have hP : (kk keys i1.val)[depth.val + shared.val]? ≠ some want.val := by
            rw [hi3]
            intro h
            apply hw
            exact UScalar.eq_of_val_eq (Option.some.inj h)
          rw [hj1, htake]
          simp only [Bool.false_eq_true, false_iff, List.forall_mem_append, List.mem_singleton, forall_eq]
          rintro ⟨_, _, hh⟩
          exact hP hh
      · simp only [hlt, if_false, WP.spec_ok]
        have hjn : jj.val = idxs.length := by
          have : ¬ jj.val < idxs.length := by simpa [UScalar.lt_equiv] using hlt
          omega
        have : idxs.length = idxs.val.length := rfl
        rw [hjn, this, List.take_length] at hag
        exact hag
    · have hf : ag = false := by simpa using hA
      simp only [hf, Bool.false_eq_true, if_false, WP.spec_ok] at hag ⊢
      constructor
      · intro h; cases h
      · rintro ⟨h1, h2⟩
        have := hag.mpr ⟨h1, fun y hy => h2 y (List.mem_of_mem_take hy)⟩
        cases this
  · simp

theorem hsafe_of_pf {K : Nat → List Nat} {L : List Nat} {d : Nat} (hpf : PF K L) (hag : Ag K L d) {e0 : Nat} (he0 : e0 ∈ L) (s : Nat)
    (hall : ∀ t < s, ∀ x ∈ L, (K x)[d + t]? = (K e0)[d + t]?) (hlt : d + s < (K e0).length) :
    ∀ x ∈ L, d + s < (K x).length := by
  intro x hx
  by_contra hcon
  have hxl : (K x).length ≤ d + s := by omega
  have hdx := hag.1 x hx
  have hpre : K x <+: K e0 := by
    rw [List.prefix_iff_eq_take]
    apply List.ext_getElem?
    intro i
    rw [List.getElem?_take]
    by_cases hi : i < (K x).length
    · simp only [hi, if_true]
      by_cases hid : i < d
      · have h1 := hag.2 x hx e0 he0
        have := congrArg (fun l => l[i]?) h1
        simpa [List.getElem?_take, hid] using this
      · have := hall (i - d) (by omega) x hx
        rw [show d + (i - d) = i by omega] at this
        exact this
    · simp only [hi, if_false]
      exact List.getElem?_eq_none (by omega)
  have := hpf x hx e0 he0 hpre
  subst this
  omega

/-- The loop that counts the nibbles the keys of a group share. -/
theorem shared_outer_spec (keys : alloc.vec.Vec (alloc.vec.Vec Std.U8)) (idxs : alloc.vec.Vec Std.Usize) (depth : Std.Usize)
    (i0 : Std.Usize) (hi0 : idxs.val[0]? = some i0) (hidx : ∀ x ∈ idxs.val, x.val < keys.length)
    (hdepth : depth.val ≤ 18) (h18 : ∀ x ∈ idxs.val, (kk keys x.val).length ≤ 18)
    (hsafe : ∀ s, (∀ t < s, agreeAt keys (idxs.val.map (·.val)) i0.val depth.val t = true) →
      depth.val + s < (kk keys i0.val).length → ∀ x ∈ idxs.val, depth.val + s < (kk keys x.val).length) :
    trie.node_loop0 keys idxs depth 0#usize true ⦃ r =>
      r.val = run (agreeAt keys (idxs.val.map (·.val)) i0.val depth.val) ((kk keys i0.val).length - depth.val) 0 ⦄ := by
  unfold trie.node_loop0
  have hi0m : i0 ∈ idxs.val := List.mem_of_getElem? hi0
  have hn18 : (kk keys i0.val).length ≤ 18 := h18 i0 hi0m
  have hbig := usize_max_big
  apply loop.spec_decr_nat (fun x : Std.Usize × Bool => (kk keys i0.val).length - depth.val - x.1.val + (if x.2 = true then 1 else 0))
    (fun x => x.1.val ≤ (kk keys i0.val).length - depth.val ∧
      (∀ t < x.1.val, agreeAt keys (idxs.val.map (·.val)) i0.val depth.val t = true) ∧
      (x.2 = false → x.1.val < (kk keys i0.val).length - depth.val ∧
        agreeAt keys (idxs.val.map (·.val)) i0.val depth.val x.1.val = false))
  · rintro ⟨sh, ag⟩ ⟨hsh, hag, hfalse⟩
    simp only at hsh hag hfalse
    unfold trie.node_loop0.body
    by_cases hA : ag = true
    · simp only [hA, if_true]
      step as ⟨i, hi⟩
      step as ⟨i1, hi1⟩
      have hi1e : i1 = i0 := by
        rw [hi1] at hi0
        have : (idxs.val)[0]? = some (idxs.val)[0] := List.getElem?_eq_getElem (by simpa using List.length_pos_of_mem hi0m)
        sorry
      subst hi1e
      step as ⟨v, hv⟩
      trace_state
      sorry
    · sorry
  · simp

end zk_rlp.Proof
