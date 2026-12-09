-- Needs no review (see Proofs.lean). Facts about groups of keys that the proof of trie::node uses: keys that none of which starts another, and agree on their first nibbles.
import ZkRlp.TrieShared
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace OstiaRlp

/-- No key of the group is the start of another key of it. -/
def PF (K : Nat → List Nat) (idxs : List Nat) : Prop := ∀ a ∈ idxs, ∀ b ∈ idxs, K a <+: K b → a = b

/-- The keys of the group are all at least `d` nibbles long, and agree on the first `d`. -/
def Ag (K : Nat → List Nat) (idxs : List Nat) (d : Nat) : Prop :=
  (∀ a ∈ idxs, d ≤ (K a).length) ∧ ∀ a ∈ idxs, ∀ b ∈ idxs, (K a).take d = (K b).take d

theorem longer_of_two {K : Nat → List Nat} {idxs : List Nat} {d : Nat} (hpf : PF K idxs) (hag : Ag K idxs d)
    {a b : Nat} (ha : a ∈ idxs) (hb : b ∈ idxs) (hab : a ≠ b) : ∀ x ∈ idxs, d < (K x).length := by
  intro x hx
  have hxd := hag.1 x hx
  by_contra hlt
  have hlen : (K x).length = d := by omega
  obtain ⟨y, hy, hxy⟩ : ∃ y ∈ idxs, y ≠ x := by
    by_cases hax : a = x
    · exact ⟨b, hb, fun h => hab (hax.trans h.symm)⟩
    · exact ⟨a, ha, hax⟩
  have h1 : (K x).take d = (K y).take d := hag.2 x hx y hy
  have h2 : (K x).take d = K x := by rw [← hlen]; exact List.take_length
  have h3 : K x <+: K y := by rw [← h2, h1]; exact List.take_prefix _ _
  exact hxy (hpf x hx y hy h3).symm

theorem Ag_ext {K : Nat → List Nat} {idxs : List Nat} {d s e0 : Nat} (hag : Ag K idxs d) (he0 : e0 ∈ idxs)
    (hs : s + d ≤ (K e0).length) (hall : ∀ t < s, ∀ x ∈ idxs, (K x)[d + t]? = (K e0)[d + t]?) : Ag K idxs (d + s) := by
  have hge : ∀ a ∈ idxs, d + s ≤ (K a).length := by
    intro a ha
    rcases Nat.eq_zero_or_pos s with rfl | hpos
    · simpa using hag.1 a ha
    · have h1 := hall (s - 1) (by omega) a ha
      have h2 : (K e0)[d + (s - 1)]? = some ((K e0)[d + (s - 1)]'(by omega)) := List.getElem?_eq_getElem (by omega)
      rw [h2] at h1
      have := (List.getElem?_eq_some_iff.mp h1).1
      omega
  refine ⟨hge, ?_⟩
  intro a ha b hb
  have hsplit : ∀ c ∈ idxs, (K c).take (d + s) = (K c).take d ++ ((K c).drop d).take s := by
    intro c hc
    rw [List.take_add]
  have hs' : ∀ c ∈ idxs, ((K c).drop d).take s = ((K e0).drop d).take s := by
    intro c hc
    apply List.ext_getElem?
    intro t
    simp only [List.getElem?_take, List.getElem?_drop]
    by_cases hts : t < s
    · simp only [hts, if_true]
      exact hall t hts c hc
    · simp [hts]
  rw [hsplit a ha, hsplit b hb, hs' a ha, hs' b hb, hag.2 a ha b hb]

theorem Ag_branch {K : Nat → List Nat} {idxs : List Nat} {d j : Nat} (hag : Ag K idxs d) (hlong : ∀ x ∈ idxs, d < (K x).length) :
    Ag K (idxs.filter (fun x => (K x)[d]? == some j)) (d + 1) := by
  have hmem : ∀ x ∈ idxs.filter (fun x => (K x)[d]? == some j), x ∈ idxs ∧ (K x)[d]? = some j := by
    intro x hx
    simp only [List.mem_filter, beq_iff_eq] at hx
    exact hx
  refine ⟨fun a ha => ?_, fun a ha b hb => ?_⟩
  · exact hlong a (hmem a ha).1
  · obtain ⟨ha1, ha2⟩ := hmem a ha
    obtain ⟨hb1, hb2⟩ := hmem b hb
    rw [List.take_succ, List.take_succ, hag.2 a ha1 b hb1, ha2, hb2]

theorem valueAt_nil {m : List Entry} {d : Nat} (h : ∀ e ∈ m, d < e.1.length) : valueAt d m = [] := by
  have : m.find? (fun e => e.1.length == d) = none := by
    rw [List.find?_eq_none]
    intro e he
    have := h e he
    simp; omega
  simp [valueAt, this]

theorem sharedLen_eq_run {i : Nat} {e : Entry} {es : List Entry} :
    sharedLen i (e :: es) = run (fun j => (e :: es).all fun x => x.1[i + j]? == e.1[i + j]?) (e.1.length - i) 0 := by
  simp only [sharedLen, List.length_drop, List.getElem?_drop]

end OstiaRlp
