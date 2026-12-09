-- Needs no review (see Proofs.lean). The keys of the ordered trie: the RLP of the indexes, as nibbles, and that none is the start of another.
import OstiaRlp.Lemmas
import OstiaRlp.Trie
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace OstiaRlp

theorem nibbles_append (a b : List Nat) : nibbles (a ++ b) = nibbles a ++ nibbles b := by
  simp [nibbles, List.flatMap_append]

theorem nibbles_length (b : List Nat) : (nibbles b).length = 2 * b.length := by
  induction b with
  | nil => simp [nibbles]
  | cons x t ih => simp [nibbles, List.length_flatMap] at *; omega

theorem nibbles_cons (x : Nat) (t : List Nat) : nibbles (x :: t) = (x / 16) :: (x % 16) :: nibbles t := by
  simp [nibbles]

theorem nibbles_lt {b : List Nat} (hb : Bytes b) : ∀ x ∈ nibbles b, x < 16 := by
  induction b with
  | nil => simp [nibbles]
  | cons y t ih =>
    intro x hx
    rw [nibbles_cons] at hx
    simp only [List.mem_cons] at hx
    have hy : y < 256 := hb y (by simp)
    rcases hx with rfl | rfl | hx
    · omega
    · omega
    · exact ih (fun d hd => hb d (by simp [hd])) x hx

theorem nibbles_prefix : ∀ (a b : List Nat), nibbles a <+: nibbles b → a <+: b
  | [], b, _ => List.nil_prefix
  | x :: a, [], h => by
    rw [nibbles_cons] at h
    simp [nibbles] at h
  | x :: a, y :: b, h => by
    rw [nibbles_cons, nibbles_cons] at h
    simp only [List.cons_prefix_cons] at h
    obtain ⟨h1, h2, h3⟩ := h
    have : x = y := by omega
    subst this
    exact (List.cons_prefix_cons).mpr ⟨rfl, nibbles_prefix a b h3⟩

theorem encStr_bytes_small (s : List Nat) (hs : Bytes s) (hl : s.length < 56) : Bytes (encStr s) := by
  match s, hs, hl with
  | [], _, _ => intro d hd; simp [encStr, lenHeader] at hd; omega
  | [x], hs, _ =>
    have hx : x < 256 := hs x (by simp)
    by_cases h : x < 128
    · intro d hd; simp [encStr, h] at hd; omega
    · intro d hd; simp [encStr, h, lenHeader] at hd; omega
  | a :: b :: t, hs, hl =>
    intro d hd
    simp only [encStr, lenHeader, if_pos hl, List.singleton_append, List.mem_cons] at hd
    rcases hd with rfl | hd
    · simp only [List.length_cons] at hl ⊢; omega
    · exact hs d (by simpa using hd)

theorem keyEnc_bytes (i : Nat) (hi : i < 2 ^ 64) : Bytes (enc (.str (be i))) := by
  have h8 := be_length_le hi
  exact encStr_bytes_small (be i) (fun d hd => be_lt d hd) (by omega)

theorem keyEnc_fits (i : Nat) (hi : i < 2 ^ 64) : Fits (.str (be i)) := by
  have h8 := be_length_le hi
  show (be i).length < 2 ^ 64
  omega

theorem enc_prefix_free {x y : Item} (hx : Fits x) (hy : Fits y) (hb : Bytes (enc y)) (h : enc x <+: enc y) : x = y := by
  obtain ⟨t, ht⟩ := h
  by_cases hnil : t = []
  · subst hnil
    simp at ht
    exact enc_inj hx hy ht
  · exfalso
    have hbt : Bytes t := fun d hd => hb d (by rw [← ht]; simp [hd])
    have hdec := dec_enc hy
    rw [← ht] at hdec
    have := dec_rejects_trailing hx hbt hnil
    rw [hdec] at this
    cases this

/-- The key of the item `i` of an ordered trie: the RLP of `i`, as nibbles. -/
def keyOf (i : Nat) : List Nat := nibbles (enc (.str (be i)))

theorem keyOf_lt16 (i : Nat) (hi : i < 2 ^ 64) : ∀ x ∈ keyOf i, x < 16 := nibbles_lt (keyEnc_bytes i hi)

theorem keyOf_length_le (i : Nat) (hi : i < 2 ^ 64) : (keyOf i).length ≤ 18 := by
  have h8 := be_length_le hi
  rw [keyOf, nibbles_length]
  rcases (show (be i).length = 0 ∨ (be i).length = 1 ∨ 2 ≤ (be i).length by omega) with h | h | h
  · have : be i = [] := List.length_eq_zero_iff.mp h
    rw [this]; simp [enc, encStr, lenHeader]
  · obtain ⟨x, hx⟩ := List.length_eq_one_iff.mp h
    rw [hx]
    by_cases hx' : x < 128 <;> simp [enc, encStr, hx', lenHeader]
  · have : encStr (be i) = lenHeader 128 (be i).length ++ be i := encStr_eq (by
      intro x hx; rw [hx] at h; simp at h)
    rw [show enc (.str (be i)) = encStr (be i) from rfl, this, lenHeader_short (by omega)]
    simp; omega

theorem keyOf_prefix_free (i j : Nat) (hi : i < 2 ^ 64) (hj : j < 2 ^ 64) (h : keyOf i <+: keyOf j) : i = j := by
  have h1 := nibbles_prefix _ _ h
  have h2 := enc_prefix_free (keyEnc_fits i hi) (keyEnc_fits j hj) (keyEnc_bytes j hj) h1
  have h3 : be i = be j := by simpa using h2
  rw [← val_be i, ← val_be j, h3]

end OstiaRlp
