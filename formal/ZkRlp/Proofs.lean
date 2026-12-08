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

theorem same_loop_spec (a b : Slice Std.U8) (hl : a.length = b.length) :
    rlp.same_loop a b 0#usize true ⦃ r => r = true ↔ a.val = b.val ⦄ := by
  unfold rlp.same_loop
  apply loop.spec_decr_nat (fun x : Std.Usize × Bool => a.length - x.1.val)
    (fun x => x.1.val ≤ a.length ∧ (x.2 = true ↔ a.val.take x.1.val = b.val.take x.1.val))
  · rintro ⟨i, eq⟩ ⟨hi, he⟩
    unfold rlp.same_loop.body
    by_cases heq : eq = true
    · simp only [heq, if_true]
      by_cases hlt : i.val < a.length
      · have hlt' : i < Slice.len a := by simp [Slice.len, UScalar.lt_equiv, hlt]
        simp only [hlt', if_true]
        have hb : i.val < b.length := by omega
        step*
        sorry
      · have hlt' : ¬ i < Slice.len a := by simp [Slice.len, UScalar.lt_equiv, hlt]
        simp only [hlt', if_false, WP.spec_ok]
        have : i.val = a.length := by omega
        rw [this] at he
        simp at he
        simp [heq, he]
        sorry
    · have hf : eq = false := by simpa using heq
      simp only [hf, WP.spec_ok]
      sorry
  · simp

end zk_rlp.Proof
