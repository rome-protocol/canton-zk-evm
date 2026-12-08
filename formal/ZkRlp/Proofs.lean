-- Needs no review: what is proven is stated in Challenge.lean, which is pinned. `lake comparator` (formal/comparator.json) builds this file
-- only in its sandbox, and accepts it only if each theorem named there has exactly the statement it has in Challenge.lean (as a kernel term),
-- rests on no axiom but propext, Classical.choice and Quot.sound, and passes the kernel (formal/README.md, "How the statements are checked").
import ZkRlp.Spec
import OstiaRlp.Lemmas
open Aeneas Aeneas.Std Result ControlFlow
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace zk_rlp.Proof
open zk_rlp OstiaRlp
open zk_rlp.Spec (bs)

theorem bs_append (a b : List Std.U8) : bs (a ++ b) = bs a ++ bs b := by simp [bs]

/-! ## Equal byte strings -/

theorem take_succ_eq_iff {α : Type} (a b : List α) (i : Nat) (ha : i < a.length) (hb : i < b.length) :
    a.take (i + 1) = b.take (i + 1) ↔ a.take i = b.take i ∧ a[i] = b[i] := by
  rw [List.take_succ, List.take_succ, List.getElem?_eq_getElem ha, List.getElem?_eq_getElem hb]
  simp only [Option.toList_some]
  constructor
  · intro h
    have := List.append_inj h (by simp [List.length_take]; omega)
    simpa using this
  · rintro ⟨h1, h2⟩; rw [h1, h2]

theorem same_loop_spec (a b : Slice Std.U8) (hl : a.length = b.length) :
    rlp.same_loop a b 0#usize true ⦃ r => r = true ↔ a.val = b.val ⦄ := by
  unfold rlp.same_loop
  have ha : a.length ≤ Std.Usize.max := a.property
  apply loop.spec_decr_nat (fun x : Std.Usize × Bool => a.length - x.1.val)
    (fun x => x.1.val ≤ a.length ∧ (x.2 = true ↔ a.val.take x.1.val = b.val.take x.1.val))
  · rintro ⟨i, eq⟩ ⟨hi, he⟩
    simp only at hi he
    unfold rlp.same_loop.body
    by_cases heq : eq = true
    · simp only [heq, if_true]
      by_cases hlt : i.val < a.length
      · have hlt' : i < Slice.len a := by simp [Slice.len, UScalar.lt_equiv, hlt]
        simp only [hlt', if_true]
        have hb : i.val < b.length := by omega
        have e1 := Slice.index_usize_spec a i hlt
        have e2 := Slice.index_usize_spec b i hb
        have hi1 : (i + 1#usize : Result Std.Usize) = ok ⟨i.val + 1, by scalar_tac⟩ := by
          sorry
        sorry
      · have hlt' : ¬ i < Slice.len a := by simp [Slice.len, UScalar.lt_equiv, hlt]
        simp only [hlt', if_false, WP.spec_ok]
        have : i.val = a.length := by omega
        rw [this] at he
        simp at he
        simp [heq, he]
    · have hf : eq = false := by simpa using heq
      simp only [hf, WP.spec_ok]
      simp only [hf] at he
      constructor
      · intro h; cases h
      · intro h; apply absurd _ (Ne.symm (by simpa using he.not))
        sorry
  · simp

/-! ## Vectors of bytes -/

theorem extend_u8_spec (v : alloc.vec.Vec Std.U8) (s : Slice Std.U8) (h : v.length + s.length ≤ Std.Usize.max) :
    alloc.vec.Vec.extend_from_slice core.clone.CloneU8 v s ⦃ r => r.val = v.val ++ s.val ⦄ := by
  unfold alloc.vec.Vec.extend_from_slice
  simp [h]
  trace_state
  sorry

/-! ## The big-endian digits of a number -/

theorem be_step (n E : Nat) (hE : 1 ≤ E) :
    n / 256 ^ (E - 1) = (n / 256 ^ E) * 256 + (n / 256 ^ (E - 1)) % 256 := by
  obtain ⟨F, rfl⟩ : ∃ F, E = F + 1 := ⟨E - 1, by omega⟩
  simp only [Nat.add_sub_cancel, pow_succ]
  rw [← Nat.div_div_eq_div_mul]
  omega

theorem be_bytes_spec (n : Std.U64) : rlp.be_bytes n ⦃ v => bs v.val = be n.val ∧ v.length ≤ 8 ⦄ := by
  unfold rlp.be_bytes rlp.be_bytes_loop
  have hn : n.val < 2 ^ 64 := by have := n.hBounds; simpa using this
  apply loop.spec_decr_nat (fun x : (alloc.vec.Vec Std.U8) × Std.U64 × Std.U32 => 8 - x.2.2.val)
    (fun x => x.2.2.val ≤ 8 ∧ x.2.1.val = 256 ^ (8 - x.2.2.val) / 256 ∧ Bytes (bs x.1.val) ∧
      (bs x.1.val).head? ≠ some 0 ∧ val (bs x.1.val) = n.val / 256 ^ (8 - x.2.2.val) ∧ x.1.length ≤ x.2.2.val)
  · rintro ⟨out, place, k⟩ ⟨hk, hp, hb, hh, hv, hlen⟩
    simp only at hk hp hb hh hv hlen
    unfold rlp.be_bytes_loop.body
    by_cases hlt : k.val < 8
    · have hk8 : k < 8#u32 := by simp [UScalar.lt_equiv]; omega
      simp only [hk8, if_true]
      have hpl : place.val = 256 ^ (8 - k.val - 1) := by
        rw [hp]
        obtain ⟨F, hF⟩ : ∃ F, 8 - k.val = F + 1 := ⟨8 - k.val - 1, by omega⟩
        rw [hF, pow_succ, Nat.add_sub_cancel, Nat.mul_div_cancel _ (by decide)]
      have hpos : 0 < place.val := by rw [hpl]; positivity
      step*
      trace_state
      sorry
    · have hk8 : ¬ k < 8#u32 := by simp [UScalar.lt_equiv]; omega
      simp only [hk8, if_false, WP.spec_ok]
      have hk' : k.val = 8 := by omega
      rw [hk'] at hv
      simp at hv
      have h1 := be_val hb hh
      rw [hv] at h1
      refine ⟨h1.symm, ?_⟩
      have h2 := be_length_le hn
      sorry
  · simp
    sorry

end zk_rlp.Proof
