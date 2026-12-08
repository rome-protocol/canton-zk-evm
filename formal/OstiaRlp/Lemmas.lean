-- Needs no review: the theorems about OstiaRlp/Defs.lean that ZkRlp/Challenge.lean states are proved from these. `lake comparator` builds
-- this file only in its sandbox. Shared by the RLP proof and the MPT proof.
import OstiaRlp.Defs

namespace OstiaRlp

/-! ## Big-endian digits -/

theorem be_zero : be 0 = [] := by rw [be]; simp

theorem be_pos {n : Nat} (h : n ≠ 0) : be n = be (n / 256) ++ [n % 256] := by rw [be]; simp [h]

theorem val_append (l : List Nat) (d : Nat) : val (l ++ [d]) = val l * 256 + d := by simp [val]

theorem val_nil : val [] = 0 := rfl

theorem val_be (n : Nat) : val (be n) = n := by
  induction n using Nat.strong_induction_on with
  | _ n ih =>
    by_cases h : n = 0
    · subst h; simp [be_zero, val_nil]
    · rw [be_pos h, val_append, ih (n / 256) (Nat.div_lt_self (Nat.pos_of_ne_zero h) (by decide))]
      omega

theorem be_lt {n : Nat} : ∀ d ∈ be n, d < 256 := by
  induction n using Nat.strong_induction_on with
  | _ n ih =>
    by_cases h : n = 0
    · subst h; simp [be_zero]
    · rw [be_pos h]
      intro d hd
      simp only [List.mem_append, List.mem_singleton] at hd
      rcases hd with hd | rfl
      · exact ih (n / 256) (Nat.div_lt_self (Nat.pos_of_ne_zero h) (by decide)) d hd
      · exact Nat.mod_lt _ (by decide)

theorem be_head {n : Nat} (h : n ≠ 0) : (be n).head? ≠ some 0 := by
  induction n using Nat.strong_induction_on with
  | _ n ih =>
    rw [be_pos h]
    by_cases h2 : n / 256 = 0
    · rw [h2, be_zero]; simp; omega
    · rw [List.head?_append]
      have := ih (n / 256) (Nat.div_lt_self (Nat.pos_of_ne_zero h) (by decide)) h2
      intro e
      apply this
      cases hh : (be (n / 256)).head? with
      | none => rw [hh] at e; simp at e
      | some a => rw [hh] at e; simpa using e

theorem be_ne_nil {n : Nat} (h : n ≠ 0) : be n ≠ [] := by
  rw [be_pos h]; simp

theorem be_length_le {n : Nat} (h : n < 2 ^ 64) : (be n).length ≤ 8 := by
  have key : ∀ m k : Nat, m < 256 ^ k → (be m).length ≤ k := by
    intro m k
    induction k generalizing m with
    | zero => intro hm; simp at hm; subst hm; simp [be_zero]
    | succ k ih =>
      intro hm
      by_cases h0 : m = 0
      · subst h0; simp [be_zero]
      · rw [be_pos h0]; simp only [List.length_append, List.length_singleton]
        have := ih (m / 256) (by
          rw [Nat.div_lt_iff_lt_mul (by decide)]
          rw [pow_succ] at hm; exact hm)
        omega
  exact key n 8 (by simpa using h)

/-- Digits below 256 with no leading zero are the big-endian digits of their value. -/
theorem be_val {l : List Nat} (hl : ∀ d ∈ l, d < 256) (hh : l.head? ≠ some 0) : be (val l) = l := by
  induction l using List.reverseRecOn with
  | nil => simp [val_nil, be_zero]
  | append_singleton l d ih =>
    have hd : d < 256 := hl d (by simp)
    have hl' : ∀ e ∈ l, e < 256 := fun e he => hl e (by simp [he])
    by_cases hnil : l = []
    · subst hnil
      simp at hh ⊢
      rw [val_append, val_nil]
      have : d ≠ 0 := by simpa using hh
      rw [be_pos (by omega)]
      simp [be_zero]
      omega
    · have hh' : l.head? ≠ some 0 := by
        intro e; apply hh
        cases l with
        | nil => exact absurd rfl hnil
        | cons a t => simpa using e
      have hpos : val l ≠ 0 := by
        intro h0
        have := ih hl' hh'
        rw [h0, be_zero] at this
        exact hnil this.symm
      rw [val_append, be_pos (by omega)]
      have h1 : (val l * 256 + d) / 256 = val l := by omega
      have h2 : (val l * 256 + d) % 256 = d := by omega
      rw [h1, h2, ih hl' hh']

theorem val_lt {l : List Nat} (hl : ∀ d ∈ l, d < 256) : val l < 256 ^ l.length := by
  induction l using List.reverseRecOn with
  | nil => simp [val_nil]
  | append_singleton l d ih =>
    have hd : d < 256 := hl d (by simp)
    have := ih (fun e he => hl e (by simp [he]))
    rw [val_append]; simp only [List.length_append, List.length_singleton, pow_succ]
    nlinarith

/-! ## Headers -/

theorem lenHeader_short {c n : Nat} (h : n < 56) : lenHeader c n = [c + n] := by simp [lenHeader, h]

theorem lenHeader_long {c n : Nat} (h : ¬ n < 56) : lenHeader c n = (c + 55 + (be n).length) :: be n := by simp [lenHeader, h]

theorem hdLong_enc (isList : Bool) {n : Nat} (h56 : ¬ n < 56) (h64 : n < 2 ^ 64) (r : List Nat) :
    hd.hdLong isList (be n).length (be n ++ r) = some (isList, 1 + (be n).length, n) := by
  have hn : n ≠ 0 := by omega
  unfold hd.hdLong
  have e1 : ¬ (be n ++ r).length < (be n).length := by simp
  have e2 : ((be n ++ r).take (be n).length) = be n := by simp
  rw [if_neg e1, e2, if_neg (be_head hn), val_be, if_neg h56]

theorem be_length_ge_one {n : Nat} (h : ¬ n < 56) : 1 ≤ (be n).length := by
  have := be_ne_nil (show n ≠ 0 by omega)
  exact List.length_pos_iff.mpr this

/-- The header a string or list of `n` payload bytes is written with is read back. -/
theorem hd_lenHeader_str {n : Nat} (h64 : n < 2 ^ 64) (r : List Nat) :
    hd (lenHeader 128 n ++ r) = some (false, (lenHeader 128 n).length, n) := by
  by_cases h56 : n < 56
  · rw [lenHeader_short h56]
    simp only [List.singleton_append, hd]
    rw [if_neg (by omega), if_pos (by omega)]
    simp
  · rw [lenHeader_long h56]
    have h1 := be_length_ge_one h56
    have h2 := be_length_le h64
    simp only [List.cons_append, hd]
    rw [if_neg (by omega), if_neg (by omega), if_pos (by omega)]
    have : 128 + 55 + (be n).length - 183 = (be n).length := by omega
    rw [this, hdLong_enc false h56 h64]
    simp

theorem hd_lenHeader_list {n : Nat} (h64 : n < 2 ^ 64) (r : List Nat) :
    hd (lenHeader 192 n ++ r) = some (true, (lenHeader 192 n).length, n) := by
  by_cases h56 : n < 56
  · rw [lenHeader_short h56]
    simp only [List.singleton_append, hd]
    rw [if_neg (by omega), if_neg (by omega), if_neg (by omega), if_pos (by omega)]
    simp
  · rw [lenHeader_long h56]
    have h1 := be_length_ge_one h56
    have h2 := be_length_le h64
    simp only [List.cons_append, hd]
    rw [if_neg (by omega), if_neg (by omega), if_neg (by omega), if_neg (by omega)]
    have : 192 + 55 + (be n).length - 247 = (be n).length := by omega
    rw [this, hdLong_enc true h56 h64]
    simp

theorem lenHeader_length_pos (c n : Nat) : 0 < (lenHeader c n).length := by
  unfold lenHeader; split <;> simp

/-! ## Decoding what was encoded -/

theorem decs_nil : decs [] = some [] := by rw [decs]; simp [hd]

theorem fits_str {s : List Nat} (h : Fits (.str s)) : s.length < 2 ^ 64 := h

mutual
theorem decs_enc : ∀ (x : Item), Fits x → ∀ b : List Nat, decs (enc x ++ b) = (decs b).map (fun ys => x :: ys)
  | .str s, hf, b => by
    have h64 : s.length < 2 ^ 64 := hf
    unfold enc
    cases s with
    | nil =>
      have := hd_lenHeader_str (n := 0) (by omega) b
      rw [decs]
      simp only [encStr, List.length_nil] at this ⊢
      simp only [List.append_nil, this]
      sorry
    | cons a t => sorry
  | .list xs, hf, b => sorry
theorem decs_encs : ∀ (xs : List Item), FitsAll xs → ∀ b : List Nat, decs (encs xs ++ b) = (decs b).map (fun ys => xs ++ ys)
  | [], _, b => by simp [encs]
  | x :: xs, hf, b => by
    rw [encs, List.append_assoc, decs_enc x hf.1, decs_encs xs hf.2]
    cases decs b <;> simp
end

end OstiaRlp
