-- Needs no review (see Proofs.lean). `is_canonical`: the loop.
import ZkRlp.Canon4
open Aeneas Aeneas.Std Result ControlFlow
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace zk_rlp.Proof
open zk_rlp OstiaRlp
open zk_rlp.Spec (bs isList payload hdrLen IsView)

/-- What is left to read: the stretches `[p, e0)`, `[e0, e1)`, ... of the stack of ends `e0 :: e1 :: ...` (the innermost first), each a sequence of canonical items within
    the depth that its place in the stack leaves. -/
def GoodT (B : List Nat) : List Nat → Nat → Prop
  | [], _ => True
  | e :: T, p => Sg (8 - T.length) (seg B p e) ∧ GoodT B T e

/-- The ends are in order, none past the end of the buffer, and the place is not past the first. -/
def ValidT (n : Nat) : List Nat → Nat → Prop
  | [], _ => True
  | e :: T, p => p ≤ e ∧ e ≤ n ∧ ValidT n T e

/-- What the loop of `is_canonical` keeps true of its state (the ends, the place, whether all is well so far), for the claim `P` about the input. -/
def CanInv (B : List Nat) (P : Prop) (st : (alloc.vec.Vec Std.Usize) × Std.Usize × Bool) : Prop :=
  (st.2.2 = false → ¬ P) ∧
  (st.2.2 = true → ∃ T, st.1.val.map (·.val) = T.reverse ∧ ValidT B.length T st.2.1.val ∧ T.length ≤ 9 ∧ (P ↔ GoodT B T st.2.1.val))

theorem first_of_spec (v : alloc.vec.Vec Std.Usize) (n : Std.Usize) (hn : n.val ≤ v.length) :
    rlp.first_of v n ⦃ r => r.val.map (·.val) = (v.val.map (·.val)).take n.val ⦄ := by
  unfold rlp.first_of
  exact first_of_loop_spec v n hn _ 0#usize (by simp) (by simp)

theorem GoodT_pop {B : List Nat} {e : Nat} {T : List Nat} {p : Nat} (h : p = e) : GoodT B (e :: T) p ↔ GoodT B T e := by
  subst h
  simp only [GoodT, seg, Nat.sub_self, List.take_zero]
  exact ⟨fun h => h.2, fun h => ⟨Sg_nil _, h⟩⟩

theorem canInv_fail {B : List Nat} {P : Prop} (ends : alloc.vec.Vec Std.Usize) (p : Std.Usize) (h : ¬ P) : CanInv B P (ends, p, false) :=
  ⟨fun _ => h, fun h => by simp at h⟩

theorem canInv_true {B : List Nat} {P : Prop} (ends : alloc.vec.Vec Std.Usize) (p : Std.Usize) (T : List Nat)
    (h1 : ends.val.map (·.val) = T.reverse) (h2 : ValidT B.length T p.val) (h3 : T.length ≤ 9) (h4 : P ↔ GoodT B T p.val) :
    CanInv B P (ends, p, true) :=
  ⟨fun h => by simp at h, fun _ => ⟨T, h1, h2, h3, h4⟩⟩

theorem last_val {v : List Std.Usize} {E : List Nat} {e : Nat} (h : v.map (·.val) = E ++ [e]) {i : Nat} (hi : i = E.length) (hv : i < v.length) :
    v[i].val = e := by
  have h1 := congrArg (fun l => l[i]?) h
  simp only [List.getElem?_map, List.getElem?_eq_getElem hv, Option.map_some, hi] at h1
  simp at h1
  exact h1

theorem is_canonical_loop_spec (b : Slice Std.U8) (P : Prop) (ends : alloc.vec.Vec Std.Usize) (p : Std.Usize)
    (h0 : CanInv (bs b.val) P (ends, p, true)) :
    rlp.is_canonical_loop b ends p true ⦃ r => (r = true ↔ P) ⦄ := by
  have hBy := bs_bytes b.val
  have hn : (bs b.val).length = b.length := by simp [bs]
  have hbb : b.val.length = b.length := rfl
  unfold rlp.is_canonical_loop
  apply loop.spec_decr_nat
    (fun x : (alloc.vec.Vec Std.Usize) × Std.Usize × Bool =>
      if x.2.2 = true then (b.length - x.2.1.val) * 10 + x.1.length + 1 else 0)
    (CanInv (bs b.val) P)
  · rintro ⟨ends, p, ok1⟩ ⟨hnok, hok⟩
    simp only at hnok hok
    unfold rlp.is_canonical_loop.body
    cases ok1 with
    | false =>
      simp only [Bool.false_eq_true, if_false, WP.spec_ok]
      exact ⟨fun h => by simp at h, fun hp => absurd hp (hnok rfl)⟩
    | true =>
      obtain ⟨T, hT, hV, hlen9, hP⟩ := hok rfl
      simp only [if_true]
      step as ⟨b1, hb1⟩
      by_cases hemp : ends.length = 0
      · have hb1' : b1 = true := by rw [hb1]; simpa using hemp
        simp only [hb1', if_true, WP.spec_ok]
        have hT0 : T = [] := by
          have := congrArg List.length hT
          simp at this
          exact List.length_eq_zero_iff.mp (by omega)
        subst hT0
        simp only [GoodT, iff_true] at hP
        exact ⟨fun _ => hP, fun _ => rfl⟩
      · have hb1' : b1 = false := by rw [hb1]; simpa using hemp
        simp only [hb1', Bool.false_eq_true, if_false]
        obtain ⟨e0, T', rfl⟩ : ∃ e0 T', T = e0 :: T' := by
          cases T with
          | nil => exfalso; apply hemp; have := congrArg List.length hT; simpa using this
          | cons a t => exact ⟨a, t, rfl⟩
        have hlenE : ends.length = T'.length + 1 := by have := congrArg List.length hT; simpa using this
        have hends : ends.val.map (·.val) = T'.reverse ++ [e0] := by rw [hT]; simp
        obtain ⟨hpe0, he0n, hVT'⟩ := hV
        have hee : ends.val.length = ends.length := rfl
        have hlen9' : T'.length + 1 ≤ 9 := by simpa using hlen9
        have hbl : b.length ≤ Std.Usize.max := b.property
        step as ⟨i1, hi1⟩
        step as ⟨e, he⟩
        trace "C: after the index"
        trace_state
        sorry
  · exact h0

end zk_rlp.Proof
