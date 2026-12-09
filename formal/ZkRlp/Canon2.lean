-- Needs no review (see Proofs.lean). The header of an item read leniently and read strictly, and a segment of a buffer.
import ZkRlp.Canon1
open Aeneas Aeneas.Std Result ControlFlow
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace zk_rlp.Proof
open zk_rlp OstiaRlp
open zk_rlp.Spec (bs isList payload hdrLen IsView)

theorem head_take {r : List Nat} {k : Nat} (hk : 1 ≤ k) : (r.take k).head? = r.head? := by
  cases r with
  | nil => simp
  | cons a t =>
    cases k with
    | zero => omega
    | succ k => simp

theorem hdLong_eq (isList : Bool) {k : Nat} (hk1 : 1 ≤ k) (r : List Nat) :
    hd.hdLong isList k r = (if r.length < k then none else
      if r.head? = some 0 ∨ val (r.take k) < 56 then none else some (isList, 1 + k, val (r.take k))) := by
  unfold hd.hdLong
  rw [head_take hk1]
  by_cases h1 : r.length < k
  · simp [h1]
  · by_cases h2 : r.head? = some 0
    · simp [h1, h2]
    · by_cases h3 : val (r.take k) < 56 <;> simp [h1, h2, h3]

theorem hdl_take (q : List Nat) (a : Nat) : hdl (q.take a) a = hdl q a := by
  cases q with
  | nil => simp [hdl]
  | cons f r =>
    cases a with
    | zero => simp [hdl]
    | succ a =>
      by_cases hA : f < 128
      · simp [hdl, hA]
      by_cases hB : f ≤ 183
      · simp [hdl, hA, hB]
      by_cases hC : f ≤ 191 ∨ 248 ≤ f
      · simp only [List.take_succ_cons, hdl, hA, hB, hC, if_true, if_false, Nat.add_one_ne_zero]
        generalize (if f ≤ 191 then f - 183 else f - 247) = k
        by_cases hk : 8 < k ∨ a + 1 < 1 + k
        · simp [hk]
        · have hka : k ≤ a := by omega
          simp only [hk, if_false, List.take_take, min_eq_left hka]
      · simp [hdl, hA, hB, hC]

theorem cons_one (f : Nat) (r : List Nat) : (f :: r)[1]? = r.head? := by
  cases r <;> simp

theorem hdLong_form (isList : Bool) {k : Nat} (hk1 : 1 ≤ k) (r : List Nat) :
    hd.hdLong isList k r = (if r.length + 1 < 1 + k then none else
      if (1 + k ≤ 1 ∨ (r.head? ≠ some 0 ∧ 56 ≤ val (r.take k))) then some (isList, 1 + k, val (r.take k)) else none) := by
  rw [hdLong_eq isList hk1]
  by_cases h1 : r.length < k
  · have : r.length + 1 < 1 + k := by omega
    simp [h1, this]
  · have h1' : ¬ (r.length + 1 < 1 + k) := by omega
    rw [if_neg h1, if_neg h1']
    by_cases h2 : r.head? = some 0 ∨ val (r.take k) < 56
    · have : ¬ (1 + k ≤ 1 ∨ (r.head? ≠ some 0 ∧ 56 ≤ val (r.take k))) := by
        rintro (h | ⟨h3, h4⟩)
        · omega
        · rcases h2 with h2 | h2
          · exact h3 h2
          · omega
      rw [if_pos h2, if_neg this]
    · have : (1 + k ≤ 1 ∨ (r.head? ≠ some 0 ∧ 56 ≤ val (r.take k))) := by
        right
        push_neg at h2
        exact ⟨h2.1, h2.2⟩
      rw [if_neg h2, if_pos this]

theorem hdl_A {f : Nat} (r : List Nat) (hA : f < 128) : hdl (f :: r) (r.length + 1) = some (false, 0, 1) := by
  simp [hdl, hA]

theorem hdl_B {f : Nat} (r : List Nat) (hA : ¬ f < 128) (hB : f ≤ 183) : hdl (f :: r) (r.length + 1) = some (false, 1, f - 128) := by
  simp [hdl, hA, hB]

theorem hdl_C {f : Nat} (r : List Nat) (hA : ¬ f < 128) (hB : ¬ f ≤ 183) (hC : f ≤ 191) :
    hdl (f :: r) (r.length + 1) = if r.length + 1 < 1 + (f - 183) then none else some (false, 1 + (f - 183), val (r.take (f - 183))) := by
  have h8 : ¬ 8 < f - 183 := by omega
  have h191 : ¬ 191 < f := by omega
  by_cases hl : r.length + 1 < 1 + (f - 183)
  · simp [hdl, hA, hB, hC, hl]
  · simp [hdl, hA, hB, hC, hl, h8, h191]

theorem hdl_D {f : Nat} (r : List Nat) (hA : ¬ f < 128) (hB : ¬ f ≤ 183) (hC : ¬ f ≤ 191) (hD : f ≤ 247) :
    hdl (f :: r) (r.length + 1) = some (true, 1, f - 192) := by
  have : ¬ 248 ≤ f := by omega
  simp [hdl, hA, hB, hC, this]

theorem hdl_E {f : Nat} (r : List Nat) (hE : 248 ≤ f) (hf : f < 256) :
    hdl (f :: r) (r.length + 1) = if r.length + 1 < 1 + (f - 247) then none else some (true, 1 + (f - 247), val (r.take (f - 247))) := by
  have hA : ¬ f < 128 := by omega
  have hB : ¬ f ≤ 183 := by omega
  have hC : ¬ f ≤ 191 := by omega
  have h8 : ¬ 8 < f - 247 := by omega
  have h191 : 191 < f := by omega
  by_cases hl : r.length + 1 < 1 + (f - 247)
  · simp [hdl, hA, hB, hC, hE, hl]
  · simp [hdl, hA, hB, hC, hE, hl, h8, h191]

/-- The strict reading of a header is the lenient one, kept only when the length is in its shortest form. -/
theorem hd_eq (s : List Nat) (hs : Bytes s) :
    hd s = match hdl s s.length with
      | none => none
      | some (l, hl, n) => if hl ≤ 1 ∨ (s[1]? ≠ some 0 ∧ 56 ≤ n) then some (l, hl, n) else none := by
  cases s with
  | nil => simp [hd, hdl]
  | cons f r =>
    have hf : f < 256 := hs f (by simp)
    rw [hd_cons, List.length_cons, cons_one]
    by_cases hA : f < 128
    · rw [if_pos hA, hdl_A r hA]; simp
    by_cases hB : f ≤ 183
    · rw [if_neg hA, if_pos hB, hdl_B r hA hB]; simp
    by_cases hC : f ≤ 191
    · rw [if_neg hA, if_neg hB, if_pos hC, hdLong_form false (by omega) r, hdl_C r hA hB hC]
      by_cases hl : r.length + 1 < 1 + (f - 183)
      · simp [hl]
      · simp [hl]
    by_cases hD : f ≤ 247
    · rw [if_neg hA, if_neg hB, if_neg hC, if_pos hD, hdl_D r hA hB hC hD]; simp
    · have hE : 248 ≤ f := by omega
      rw [if_neg hA, if_neg hB, if_neg hC, if_neg hD, hdLong_form true (by omega) r, hdl_E r hE hf]
      by_cases hl : r.length + 1 < 1 + (f - 247)
      · simp [hl]
      · simp [hl]

/-- The part `b[p..e)` of a buffer. -/
def seg (B : List Nat) (p e : Nat) : List Nat := (B.drop p).take (e - p)

theorem seg_length {B : List Nat} {p e : Nat} (he : e ≤ B.length) : (seg B p e).length = e - p := by
  simp [seg]; omega

theorem seg_drop (B : List Nat) (p e k : Nat) : (seg B p e).drop k = seg B (p + k) e := by
  simp only [seg, List.drop_take, List.drop_drop, Nat.sub_sub]

theorem seg_take (B : List Nat) (p e a n : Nat) (h : a + n ≤ e - p) :
    ((seg B p e).drop a).take n = seg B (p + a) (p + a + n) := by
  rw [seg_drop]
  simp only [seg, List.take_take]
  congr 1
  omega

theorem seg_bytes {B : List Nat} (hB : Bytes B) (p e : Nat) : Bytes (seg B p e) :=
  fun x hx => hB x (List.mem_of_mem_drop (List.mem_of_mem_take hx))

end zk_rlp.Proof
