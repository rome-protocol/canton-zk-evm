-- Needs no review (see Proofs.lean). Lemmas about the decoder on segments of a buffer, for is_canonical and list.
import ZkRlp.ReadL
open Aeneas Aeneas.Std Result ControlFlow
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace zk_rlp.Proof
open zk_rlp OstiaRlp
open zk_rlp.Spec (bs isList payload hdrLen IsView)

/-- `s` is a sequence of canonical items that lie within `d` levels of lists. -/
def Sg (d : Nat) (s : List Nat) : Prop := ∃ xs, decs s = some xs ∧ allDepthOk d xs = true

theorem Sg_nil (d : Nat) : Sg d [] := ⟨[], decs_nil, by simp [allDepthOk]⟩

theorem opt_map_ex {α β : Type} (f : α → β) (o : Option α) (P : β → Prop) :
    (∃ x', o.map f = some x' ∧ P x') ↔ ∃ y, o = some y ∧ P (f y) := by
  cases o <;> simp

theorem allDepthOk_cons (d : Nat) (x : Item) (xs : List Item) :
    allDepthOk d (x :: xs) = true ↔ depthOk d x = true ∧ allDepthOk d xs = true := by
  simp [allDepthOk]

theorem depthOk_list (d : Nat) (xs : List Item) :
    depthOk d (Item.list xs) = true ↔ (xs.isEmpty = true ∨ (d ≠ 0 ∧ allDepthOk (d - 1) xs = true)) := by
  simp [depthOk]

theorem depthOk_str (d : Nat) (s : List Nat) : depthOk d (Item.str s) = true := by
  simp [depthOk]

theorem Sg_step {d : Nat} {s : List Nat} (hB : Bytes s) {l : Bool} {hl n : Nat} (h : hd s = some (l, hl, n)) :
    Sg d s ↔ hl + n ≤ s.length ∧ (l = false → badSingle hl ((s.drop hl).take n) = false) ∧
      (l = true → (n = 0 ∨ (d ≠ 0 ∧ Sg (d - 1) ((s.drop hl).take n)))) ∧ Sg d (s.drop (hl + n)) := by
  unfold Sg
  rw [decs_hd_some h]
  by_cases hlt : s.length < hl + n
  · rw [if_pos hlt]
    constructor
    · rintro ⟨xs, hx, _⟩
      cases hx
    · rintro ⟨h1, _⟩
      omega
  · rw [if_neg hlt]
    have hlen : ((s.drop hl).take n).length = n := by simp; omega
    have hBp : Bytes ((s.drop hl).take n) := fun x hx => hB x (List.mem_of_mem_drop (List.mem_of_mem_take hx))
    by_cases hL : l = true
    · rw [if_pos hL]
      subst hL
      cases hp : decs ((s.drop hl).take n) with
      | none =>
        have hn0 : n ≠ 0 := by
          intro h0
          have : (s.drop hl).take n = [] := by rw [h0]; simp
          rw [this, decs_nil] at hp
          cases hp
        constructor
        · rintro ⟨xs, hx, _⟩
          cases hx
        · rintro ⟨_, _, hlist, _⟩
          rcases hlist rfl with h0 | ⟨_, ys, hys, _⟩
          · exact absurd h0 hn0
          · cases hys
      | some xs =>
        have hxs : xs.isEmpty = true ↔ n = 0 := by
          constructor
          · intro he
            have hx0 : xs = [] := by simpa using he
            have := encs_of_decs _ _ le_rfl hBp xs hp
            rw [hx0] at this
            have h2 : ((s.drop hl).take n).length = 0 := by rw [← this]; rfl
            omega
          · intro h0
            have : (s.drop hl).take n = [] := by rw [h0]; simp
            rw [this, decs_nil] at hp
            have : xs = [] := by simpa using hp.symm
            simp [this]
        rw [opt_map_ex]
        constructor
        · rintro ⟨zs, hz, hall⟩
          rw [allDepthOk_cons, depthOk_list] at hall
          refine ⟨by omega, by simp, ?_, zs, hz, hall.2⟩
          intro _
          rcases hall.1 with he | ⟨hd0, hxall⟩
          · exact Or.inl (hxs.mp he)
          · exact Or.inr ⟨hd0, xs, rfl, hxall⟩
        · rintro ⟨_, _, hlist, zs, hz, hrest⟩
          refine ⟨zs, hz, ?_⟩
          rw [allDepthOk_cons, depthOk_list]
          refine ⟨?_, hrest⟩
          rcases hlist rfl with h0 | ⟨hd0, ys, hys, hyall⟩
          · exact Or.inl (hxs.mpr h0)
          · cases hys
            exact Or.inr ⟨hd0, hyall⟩
    · have hLf : l = false := by simpa using hL
      subst hLf
      rw [if_neg (by simp)]
      by_cases hbs : badSingle hl ((s.drop hl).take n) = true
      · rw [if_pos hbs]
        constructor
        · rintro ⟨xs, hx, _⟩
          cases hx
        · rintro ⟨_, hb, _⟩
          rw [hb rfl] at hbs
          cases hbs
      · have hbs' : badSingle hl ((s.drop hl).take n) = false := by simpa using hbs
        rw [if_neg hbs, opt_map_ex]
        constructor
        · rintro ⟨zs, hz, hall⟩
          rw [allDepthOk_cons] at hall
          exact ⟨by omega, fun _ => hbs', by simp, zs, hz, hall.2⟩
        · rintro ⟨_, _, _, zs, hz, hrest⟩
          refine ⟨zs, hz, ?_⟩
          rw [allDepthOk_cons]
          exact ⟨depthOk_str _ _, hrest⟩

end zk_rlp.Proof
