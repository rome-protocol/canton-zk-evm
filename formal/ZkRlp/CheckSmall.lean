-- Needs no review (see Proofs.lean). The small functions of header.rs: the 32 bytes of a string item, and the number a string item holds.
import ZkRlp.ReadL
open Aeneas Aeneas.Std Result ControlFlow
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace zk_rlp.Proof
open zk_rlp OstiaRlp
open zk_rlp.Spec (bs isList payload hdrLen IsView IsViews)

theorem word_spec (b : Slice Std.U8) (item : rlp.Item) (h1 : item.start.val ≤ item.head.val) (h2 : item.head.val ≤ item.«end».val)
    (h3 : item.«end».val ≤ b.length) :
    header.word b item ⦃ r => r.map (fun a => bs a.val) =
      (if item.is_list = false ∧ item.«end».val - item.head.val = 32 then some (((bs b.val).drop item.head.val).take 32) else none) ⦄ := by
  unfold header.word
  by_cases hl : item.is_list = true
  · simp [hl]
  · simp only [hl, Bool.false_eq_true, if_false]
    step*
    trace_state
    all_goals sorry

theorem number_spec (b : Slice Std.U8) (item : rlp.Item) (h1 : item.start.val ≤ item.head.val) (h2 : item.head.val ≤ item.«end».val)
    (h3 : item.«end».val ≤ b.length) :
    header.number b item ⦃ r => r.map (·.val) =
      (if item.is_list = false ∧ item.«end».val - item.head.val ≤ 8 ∧ ((bs b.val).drop item.head.val).head? ≠ some 0 ∨
          item.is_list = false ∧ item.«end».val - item.head.val = 0
        then some (val (((bs b.val).drop item.head.val).take (item.«end».val - item.head.val))) else none) ⦄ := by
  unfold header.number
  trace_state
  sorry

end zk_rlp.Proof
