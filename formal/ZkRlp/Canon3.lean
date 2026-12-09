-- Needs no review (see Proofs.lean). The strict check of an item, and what a segment of a buffer is, read item by item.
import ZkRlp.Canon2
open Aeneas Aeneas.Std Result ControlFlow
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace zk_rlp.Proof
open zk_rlp OstiaRlp
open zk_rlp.Spec (bs isList payload hdrLen IsView)

/-- What `rlp::strict` computes, over lists of numbers: the item of a buffer `B`, a list or not, that starts at `st`, whose payload starts at `hd` and which ends at `en`,
    is written in its shortest form. -/
def strictL (B : List Nat) (l : Bool) (st hd en : Nat) : Bool :=
  if hd - st = 0 then true
  else if hd - st = 1 then (l || (en - hd != 1) || decide (128 ≤ B.getD hd 0))
  else (decide (56 ≤ en - hd) && (B.getD (st + 1) 0 != 0))

theorem not_Sg_of_hd_none {d : Nat} {s : List Nat} (h : hd s = none) (hs : s ≠ []) : ¬ Sg d s := by
  rintro ⟨xs, hx, _⟩
  rw [decs_hd_none h, if_neg hs] at hx
  cases hx

theorem seg_getElem? {B : List Nat} {p e i : Nat} (hi : i < e - p) : (seg B p e)[i]? = B[p + i]? := by
  simp [seg, List.getElem?_take, List.getElem?_drop, hi]

theorem seg_one {B : List Nat} {q : Nat} (hq : q < B.length) : seg B q (q + 1) = [B.getD q 0] := by
  have hg : B.getD q 0 = B[q] := by simp [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hq]
  rw [hg]
  simp only [seg, Nat.add_sub_cancel_left]
  rw [List.drop_eq_getElem_cons hq]
  rfl

theorem badSingle_false_of_len {hl : Nat} {p : List Nat} (h : p.length ≠ 1) : badSingle hl p = false := by
  match p with
  | [] => simp [badSingle]
  | [x] => simp at h
  | a :: b :: t => simp [badSingle]

theorem badSingle_zero (p : List Nat) : badSingle 0 p = false := by
  cases p with
  | nil => rfl
  | cons a t => cases t <;> simp [badSingle]

theorem strictL_iff {B : List Nat} (hB : Bytes B) {p e hl n : Nat} {l : Bool} (hpe : p < e) (he : e ≤ B.length)
    (hh : hdl (seg B p e) (seg B p e).length = some (l, hl, n)) (hn : n ≤ e - p - hl) :
    strictL B l p (p + hl) (p + hl + n) = true ↔
      ((hl ≤ 1 ∨ ((seg B p e)[1]? ≠ some 0 ∧ 56 ≤ n)) ∧ (l = false → badSingle hl (((seg B p e).drop hl).take n) = false)) := by
  have hsl : (seg B p e).length = e - p := seg_length he
  rw [hsl] at hh
  have hle := hdl_le hh
  have hpos := hdl_pos hh
  have hpl' : ((seg B p e).drop hl).take n = seg B (p + hl) (p + hl + n) := seg_take B p e hl n (by omega)
  have hplen : (seg B (p + hl) (p + hl + n)).length = n := by rw [seg_length (by omega)]; omega
  rw [hpl']
  by_cases h0 : hl = 0
  · subst h0
    simp [strictL, badSingle_zero]
  · by_cases h1 : hl = 1
    · subst h1
      by_cases hn1 : n = 1
      · subst hn1
        have hq : p + 1 < B.length := by omega
        rw [seg_one hq]
        cases l <;> simp [strictL, badSingle, Nat.not_lt]
      · have hlen : (seg B (p + 1) (p + 1 + n)).length ≠ 1 := by rw [hplen]; exact hn1
        simp [strictL, badSingle_false_of_len hlen, hn1]
    · have h2 : 2 ≤ hl := by omega
      have hs1 : (seg B p e)[1]? = some (B.getD (p + 1) 0) := by
        rw [seg_getElem? (by omega)]
        simp [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem (show p + 1 < B.length by omega)]
      rw [hs1]
      by_cases h56 : 56 ≤ n
      · have hlen : (seg B (p + hl) (p + hl + n)).length ≠ 1 := by rw [hplen]; omega
        simp [strictL, h0, h1, h56, badSingle_false_of_len hlen, show ¬ hl ≤ 1 by omega]
      · simp [strictL, h0, h1, h56, show ¬ hl ≤ 1 by omega]

/-- A segment of a buffer is a sequence of canonical items, within `d` levels, exactly when its first item is read, is in its shortest form, and so are the items in it
    (a list's within `d - 1`) and the rest. -/
theorem Sg_read {B : List Nat} (hB : Bytes B) {p e : Nat} (hpe : p < e) (he : e ≤ B.length) (d : Nat) :
    Sg d (seg B p e) ↔ ∃ l hl n, readL (B.drop p) p e = some (l, p, p + hl, p + hl + n) ∧ strictL B l p (p + hl) (p + hl + n) = true ∧
      (l = true → (n = 0 ∨ (d ≠ 0 ∧ Sg (d - 1) (seg B (p + hl) (p + hl + n))))) ∧ Sg d (seg B (p + hl + n) e) := by
  have hsl : (seg B p e).length = e - p := seg_length he
  have hsB := seg_bytes hB p e
  have hne : seg B p e ≠ [] := by
    intro h; have := congrArg List.length h; rw [hsl] at this; simp at this; omega
  have hhdl : hdl (seg B p e) (seg B p e).length = hdl (B.drop p) (e - p) := by
    rw [hsl]; exact hdl_take _ _
  have hhd := hd_eq (seg B p e) hsB
  rw [hhdl] at hhd
  cases hh : hdl (B.drop p) (e - p) with
  | none =>
    rw [hh] at hhd
    simp only at hhd
    have hr : readL (B.drop p) p e = none := by unfold readL; rw [hh]
    constructor
    · intro hs; exact absurd hs (not_Sg_of_hd_none hhd hne)
    · rintro ⟨l, hl, n, hr', _⟩
      rw [hr] at hr'; cases hr'
  | some t =>
    obtain ⟨l, hl, n⟩ := t
    rw [hh] at hhd
    simp only at hhd
    by_cases hn : n ≤ e - p - hl
    · have hr := readL_of hh hn
      have hhh : hdl (seg B p e) (seg B p e).length = some (l, hl, n) := by rw [hhdl, hh]
      have hsi := strictL_iff hB hpe he hhh hn
      by_cases hc : (hl ≤ 1 ∨ ((seg B p e)[1]? ≠ some 0 ∧ 56 ≤ n))
      · rw [if_pos hc] at hhd
        have hstep := Sg_step (d := d) hsB hhd
        have e1 : (seg B p e).drop (hl + n) = seg B (p + hl + n) e := by rw [seg_drop, ← Nat.add_assoc]
        have e2 : ((seg B p e).drop hl).take n = seg B (p + hl) (p + hl + n) := seg_take B p e hl n (by omega)
        rw [e2] at hsi
        rw [hstep, e2, e1, hsl]
        constructor
        · rintro ⟨_, hbs, hlist, hrest⟩
          refine ⟨l, hl, n, hr, ?_, hlist, hrest⟩
          rw [hsi]
          exact ⟨hc, hbs⟩
        · rintro ⟨l', hl', n', hr', hst, hlist, hrest⟩
          rw [hr] at hr'
          simp only [Option.some.injEq, Prod.mk.injEq, true_and] at hr'
          obtain ⟨rfl, h1, h2⟩ := hr'
          have hl'' : hl' = hl := by omega
          have hn'' : n' = n := by omega
          subst hl'' hn''
          rw [hsi] at hst
          exact ⟨by omega, hst.2, hlist, hrest⟩
      · rw [if_neg hc] at hhd
        constructor
        · intro hs; exact absurd hs (not_Sg_of_hd_none hhd hne)
        · rintro ⟨l', hl', n', hr', hst, _⟩
          rw [hr] at hr'
          simp only [Option.some.injEq, Prod.mk.injEq, true_and] at hr'
          obtain ⟨rfl, h1, h2⟩ := hr'
          have hl'' : hl' = hl := by omega
          have hn'' : n' = n := by omega
          subst hl'' hn''
          rw [hsi] at hst
          exact absurd hst.1 hc
    · have hr : readL (B.drop p) p e = none := by unfold readL; rw [hh]; simp only; rw [if_neg hn]
      constructor
      · intro hs
        exfalso
        by_cases hc : (hl ≤ 1 ∨ ((seg B p e)[1]? ≠ some 0 ∧ 56 ≤ n))
        · rw [if_pos hc] at hhd
          have hstep := Sg_step (d := d) hsB hhd
          rw [hstep, hsl] at hs
          omega
        · rw [if_neg hc] at hhd
          exact not_Sg_of_hd_none hhd hne hs
      · rintro ⟨l', hl', n', hr', _⟩
        rw [hr] at hr'
        cases hr'

/-- The same, when the first item of the segment is known to be read as `(l, hl, n)`. -/
theorem Sg_read_some {B : List Nat} (hB : Bytes B) {p e : Nat} (hpe : p < e) (he : e ≤ B.length) (d : Nat) {l : Bool} {hl n : Nat}
    (hr : readL (B.drop p) p e = some (l, p, p + hl, p + hl + n)) :
    Sg d (seg B p e) ↔ strictL B l p (p + hl) (p + hl + n) = true ∧
      (l = true → (n = 0 ∨ (d ≠ 0 ∧ Sg (d - 1) (seg B (p + hl) (p + hl + n))))) ∧ Sg d (seg B (p + hl + n) e) := by
  rw [Sg_read hB hpe he d]
  constructor
  · rintro ⟨l', hl', n', hr', hst, hlist, hrest⟩
    rw [hr] at hr'
    simp only [Option.some.injEq, Prod.mk.injEq, true_and] at hr'
    obtain ⟨rfl, h1, h2⟩ := hr'
    have hl'' : hl' = hl := by omega
    have hn'' : n' = n := by omega
    subst hl'' hn''
    exact ⟨hst, hlist, hrest⟩
  · rintro ⟨hst, hlist, hrest⟩
    exact ⟨l, hl, n, hr, hst, hlist, hrest⟩

end zk_rlp.Proof
