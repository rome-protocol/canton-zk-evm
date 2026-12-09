-- Needs no review (see Proofs.lean). `is_canonical`: its stack machine against the decoder.
import ZkRlp.Canon3
open Aeneas Aeneas.Std Result ControlFlow
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace zk_rlp.Proof
open zk_rlp OstiaRlp
open zk_rlp.Spec (bs isList payload hdrLen IsView)

theorem bs_bytes (l : List Std.U8) : Bytes (bs l) := by
  intro d hd
  simp only [bs, List.mem_map] at hd
  obtain ⟨x, _, rfl⟩ := hd
  have := UScalar.hBounds x
  simpa using this

theorem max_depth_val : rlp.MAX_DEPTH.val = 8 := by
  unfold rlp.MAX_DEPTH; simp

/-! ## `first_of` -/

theorem first_of_loop_spec (v : alloc.vec.Vec Std.Usize) (n : Std.Usize) (hn : n.val ≤ v.length)
    (out : alloc.vec.Vec Std.Usize) (i : Std.Usize) (hi : i.val ≤ n.val)
    (ho : out.val.map (·.val) = (v.val.map (·.val)).take i.val) :
    rlp.first_of_loop v n out i ⦃ r => r.val.map (·.val) = (v.val.map (·.val)).take n.val ⦄ := by
  unfold rlp.first_of_loop
  apply loop.spec_decr_nat (fun x : (alloc.vec.Vec Std.Usize) × Std.Usize => n.val - x.2.val)
    (fun x => x.2.val ≤ n.val ∧ x.1.val.map (·.val) = (v.val.map (·.val)).take x.2.val)
  · rintro ⟨o, j⟩ ⟨hj, hoj⟩
    simp only at hj hoj
    unfold rlp.first_of_loop.body
    by_cases hlt : j < n
    · simp only [hlt, if_true]
      have hj' : j.val < n.val := by simpa [UScalar.lt_equiv] using hlt
      have hjv : j.val < v.length := by omega
      step as ⟨x, hx⟩
      have hvv : v.val.length = v.length := rfl
      have hoo : o.val.length = o.length := rfl
      have hol : o.length = j.val := by
        have h := congrArg List.length hoj
        rw [List.length_map, List.length_take, List.length_map] at h
        omega
      have hvl : v.length ≤ Std.Usize.max := v.property
      have hpush : o.length < Std.Usize.max := by omega
      step as ⟨out1, hout1⟩
      have hj1 : j.val + 1 ≤ Std.Usize.max := by omega
      step as ⟨i2, hi2⟩
      trace_state
      refine ⟨⟨by omega, ?_⟩, by omega⟩
      have hget : (v.val.map (·.val))[j.val]? = some x.val := by
        simp [List.getElem?_map, hx, List.getElem?_eq_getElem hjv]
      rw [hi2, List.take_succ, hget, ← hoj]
      simp [hout1]
    · have hjn : j.val = n.val := by
        have : ¬ j.val < n.val := by simpa [UScalar.lt_equiv] using hlt
        omega
      simp only [hlt, if_false, WP.spec_ok]
      rw [hoj, hjn]
  · exact ⟨hi, ho⟩


theorem u8_ne_zero (y : Std.U8) : (y != 0#u8) = (y.val != 0) := by
  rw [Bool.eq_iff_iff]; simp [UScalar.eq_equiv]

/-! ## `strict` -/

theorem strict_spec (b : Slice Std.U8) (item : rlp.Item) (h1 : item.start.val ≤ item.head.val) (h2 : item.head.val ≤ item.«end».val)
    (h3 : item.«end».val ≤ b.length) :
    rlp.strict b item ⦃ r => r = strictL (bs b.val) item.is_list item.start.val item.head.val item.«end».val ⦄ := by
  unfold rlp.strict
  step as ⟨head, hhead⟩
  step as ⟨len, hlen⟩
  have hSL : strictL (bs b.val) item.is_list item.start.val item.head.val item.«end».val =
      if head.val = 0 then true else if head.val = 1 then (item.is_list || (len.val != 1) || decide (128 ≤ (bs b.val).getD item.head.val 0))
      else (decide (56 ≤ len.val) && ((bs b.val).getD (item.start.val + 1) 0 != 0)) := by
    unfold strictL
    rw [← hhead, ← hlen]
  by_cases hz : head.val = 0
  · have e : head = 0#usize := by simp [UScalar.eq_equiv, hz]
    simp only [e, if_true, WP.spec_ok]
    rw [hSL, if_pos hz]
  · have e : ¬ head = 0#usize := by simp [UScalar.eq_equiv, hz]
    simp only [e, if_false]
    by_cases ho : head.val = 1
    · have e1 : head = 1#usize := by simp [UScalar.eq_equiv, ho]
      simp only [e1, if_true]
      rw [hSL, if_neg hz, if_pos ho]
      cases hil : item.is_list
      · simp only [Bool.false_eq_true, if_false, Bool.false_or]
        by_cases hn : len.val = 1
        · have e2 : ¬ (len != 1#usize) = true := by simp [UScalar.eq_equiv, hn]
          simp only [e2, if_false]
          have hidx : item.head.val < b.length := by omega
          step as ⟨x, hx⟩
          simp [hn, UScalar.le_equiv, bs, hx, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hidx]
        · have e2 : (len != 1#usize) = true := by simp [UScalar.eq_equiv, hn]
          simp only [e2, if_true, WP.spec_ok]
          simp [hn]
      · simp only [if_true, WP.spec_ok]
        simp
    · have e1 : ¬ head = 1#usize := by simp [UScalar.eq_equiv, ho]
      simp only [e1, if_false]
      rw [hSL, if_neg hz, if_neg ho]
      by_cases h56 : 56 ≤ len.val
      · have e2 : len ≥ 56#usize := by simp [UScalar.le_equiv, h56]
        simp only [e2, if_true]
        have hq : item.start.val + 1 < b.length := by omega
        step as ⟨i, hi⟩
        have hq' : i.val < b.length := by omega
        step as ⟨x, hx⟩
        simp [h56, bs, hx, hi, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hq, u8_ne_zero]
      · have e2 : ¬ len ≥ 56#usize := by simp [UScalar.le_equiv, h56]
        simp only [e2, if_false, WP.spec_ok]
        simp [h56]

end zk_rlp.Proof
