-- Needs no review: the theorems about OstiaRlp/Defs.lean that ZkRlp/Challenge.lean states are proved from these. `lake comparator` builds
-- this file only in its sandbox. Shared by the RLP proof and the MPT proof.
module
public import OstiaRlp.Defs
public import Aeneas
@[expose] public section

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
    · have := ih (n / 256) (Nat.div_lt_self (Nat.pos_of_ne_zero h) (by decide)) h2
      cases hL : be (n / 256) with
      | nil => exact absurd hL (by rw [be_pos h2]; simp)
      | cons a t => rw [hL] at this; simpa using this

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
      have hd0 : d ≠ 0 := by simpa using hh
      have hv : val [d] = d := by simp [val]
      rw [hv, be_pos hd0, Nat.div_eq_of_lt hd, be_zero, Nat.mod_eq_of_lt hd]
      simp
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
    simp <;> omega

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
    simp <;> omega

theorem lenHeader_length_pos (c n : Nat) : 0 < (lenHeader c n).length := by
  unfold lenHeader; split <;> simp

/-! ## Unfolding the decoder -/

theorem badSingle_iff {hl : Nat} {p : List Nat} : badSingle hl p = true ↔ hl ≠ 0 ∧ ∃ x, p = [x] ∧ x < 128 := by
  match p with
  | [] => simp [badSingle]
  | [x] => simp [badSingle]
  | a :: b :: t => simp [badSingle]

theorem decs_nil : decs [] = some [] := by rw [decs]; simp [hd]

theorem decs_hd_none {b : List Nat} (h : hd b = none) : decs b = if b = [] then some [] else none := by
  rw [decs]
  split
  · rfl
  · rename_i heq; rw [h] at heq; cases heq

theorem decs_hd_some {b : List Nat} {l : Bool} {hl n : Nat} (h : hd b = some (l, hl, n)) :
    decs b = (if b.length < hl + n then none else if l = true then
      (match decs ((b.drop hl).take n) with
        | none => none
        | some xs => (decs (b.drop (hl + n))).map (fun ys => Item.list xs :: ys))
      else if badSingle hl ((b.drop hl).take n) then none
      else (decs (b.drop (hl + n))).map (fun ys => Item.str ((b.drop hl).take n) :: ys)) := by
  conv_lhs => rw [decs]
  split
  · rename_i heq; rw [h] at heq; cases heq
  · rename_i l' hl' n' heq
    rw [h] at heq
    simp only [Option.some.injEq, Prod.mk.injEq] at heq
    obtain ⟨rfl, rfl, rfl⟩ := heq
    simp only [dite_eq_ite]
    rfl

/-! ## What a canonical header says -/

theorem hdLong_facts {isList : Bool} {k : Nat} {r : List Nat} (hr : Bytes r) {l : Bool} {hl n : Nat}
    (h : hd.hdLong isList k r = some (l, hl, n)) :
    l = isList ∧ hl = 1 + k ∧ k ≤ r.length ∧ n = val (r.take k) ∧ 56 ≤ n ∧ be n = r.take k := by
  unfold hd.hdLong at h
  split_ifs at h with h1 h2 h3
  simp only [Option.some.injEq, Prod.mk.injEq] at h
  obtain ⟨rfl, rfl, rfl⟩ := h
  refine ⟨rfl, rfl, by omega, rfl, by omega, ?_⟩
  exact be_val (fun d hd' => hr d (List.mem_of_mem_take hd')) (by simpa using h2)

theorem hd_cons (f : Nat) (r : List Nat) : hd (f :: r) =
    (if f < 128 then some (false, 0, 1) else if f ≤ 183 then some (false, 1, f - 128)
      else if f ≤ 191 then hd.hdLong false (f - 183) r else if f ≤ 247 then some (true, 1, f - 192)
      else hd.hdLong true (f - 247) r) := by
  rw [hd]

theorem hd_header {b : List Nat} (hb : Bytes b) {l : Bool} {hl n : Nat} (h : hd b = some (l, hl, n)) :
    (hl = 0 ∧ l = false ∧ n = 1 ∧ ∃ x, b.head? = some x ∧ x < 128) ∨
    (1 ≤ hl ∧ b.take hl = lenHeader (if l then 192 else 128) n) := by
  cases b with
  | nil => simp [hd] at h
  | cons f r =>
    have hr : Bytes r := fun d hd' => hb d (by simp [hd'])
    rw [hd_cons] at h
    split_ifs at h with h1 h2 h3 h4
    · simp only [Option.some.injEq, Prod.mk.injEq] at h
      obtain ⟨rfl, rfl, rfl⟩ := h
      left; exact ⟨rfl, rfl, rfl, f, rfl, h1⟩
    · simp only [Option.some.injEq, Prod.mk.injEq] at h
      obtain ⟨rfl, rfl, rfl⟩ := h
      right
      refine ⟨le_refl _, ?_⟩
      have : f - 128 < 56 := by omega
      simp [lenHeader_short this]; omega
    · obtain ⟨hl1, hl2, hk, hn, h56, hbe⟩ := hdLong_facts hr h
      right
      rw [hl1, hl2]
      refine ⟨by omega, ?_⟩
      have h56' : ¬ n < 56 := by omega
      simp only [Bool.false_eq_true, if_false]
      rw [lenHeader_long h56', hbe]
      rw [Nat.add_comm 1 (f - 183), List.take_succ_cons, List.length_take]
      have : min (f - 183) r.length = f - 183 := by omega
      rw [this]
      have : 128 + 55 + (f - 183) = f := by omega
      rw [this]
    · simp only [Option.some.injEq, Prod.mk.injEq] at h
      obtain ⟨rfl, rfl, rfl⟩ := h
      right
      refine ⟨le_refl _, ?_⟩
      have : f - 192 < 56 := by omega
      simp [lenHeader_short this]; omega
    · obtain ⟨hl1, hl2, hk, hn, h56, hbe⟩ := hdLong_facts hr h
      right
      rw [hl1, hl2]
      refine ⟨by omega, ?_⟩
      have h56' : ¬ n < 56 := by omega
      simp only [if_true]
      rw [lenHeader_long h56', hbe]
      rw [Nat.add_comm 1 (f - 247), List.take_succ_cons, List.length_take]
      have : min (f - 247) r.length = f - 247 := by omega
      rw [this]
      have : 192 + 55 + (f - 247) = f := by omega
      rw [this]

/-! ## Decoding what was encoded -/

theorem encStr_eq {s : List Nat} (h : ∀ x, s = [x] → 128 ≤ x) : encStr s = lenHeader 128 s.length ++ s := by
  match s, h with
  | [], _ => simp [encStr]
  | [x], h => simp [encStr, Nat.not_lt.mpr (h x rfl)]
  | a :: b :: t, _ => simp [encStr]

mutual
theorem decs_enc : ∀ (x : Item), Fits x → ∀ b : List Nat, decs (enc x ++ b) = (decs b).map (fun ys => x :: ys)
  | .str s, hf, b => by
    have h64 : s.length < 2 ^ 64 := hf
    by_cases hs : ∃ x, s = [x] ∧ x < 128
    · obtain ⟨x, rfl, hx⟩ := hs
      have e : enc (.str [x]) = [x] := by simp [enc, encStr, hx]
      rw [e]
      have hh : hd ([x] ++ b) = some (false, 0, 1) := by simp [hd, hx]
      rw [decs_hd_some hh]
      have hbs : badSingle 0 [x] = false := by simp [badSingle]
      simp [hbs]
    · have hs' : ∀ x, s = [x] → 128 ≤ x := by
        intro x hx; by_contra hc; exact hs ⟨x, hx, by omega⟩
      have e : enc (.str s) = lenHeader 128 s.length ++ s := by simp [enc, encStr_eq hs']
      rw [e, List.append_assoc]
      have hh := hd_lenHeader_str h64 (s ++ b)
      rw [decs_hd_some hh]
      have hl := lenHeader_length_pos 128 s.length
      have hlt : ¬ ((lenHeader 128 s.length ++ (s ++ b)).length < (lenHeader 128 s.length).length + s.length) := by
        simp
      rw [if_neg hlt, if_neg (by simp)]
      have h1 : ((lenHeader 128 s.length ++ (s ++ b)).drop (lenHeader 128 s.length).length) = s ++ b := by
        simp
      rw [h1]
      have h2 : (s ++ b).take s.length = s := by simp
      have h3 : (s ++ b).drop s.length = b := by simp
      have h4 : (lenHeader 128 s.length ++ (s ++ b)).drop ((lenHeader 128 s.length).length + s.length) = b := by
        rw [← List.drop_drop, h1]; simp
      rw [h4, h2]
      have hbs : badSingle (lenHeader 128 s.length).length s = false := by
        by_contra hc
        have hc' : badSingle (lenHeader 128 s.length).length s = true := by simpa using hc
        obtain ⟨_, x, hx, hx2⟩ := badSingle_iff.mp hc'
        exact hs ⟨x, hx, hx2⟩
      simp [hbs]
  | .list xs, hf, b => by
    have h64 : (encs xs).length < 2 ^ 64 := hf.1
    have hfa : FitsAll xs := hf.2
    have e : enc (.list xs) = lenHeader 192 (encs xs).length ++ encs xs := by simp [enc]
    rw [e, List.append_assoc]
    have hh := hd_lenHeader_list h64 (encs xs ++ b)
    rw [decs_hd_some hh]
    have hl := lenHeader_length_pos 192 (encs xs).length
    have hlt : ¬ ((lenHeader 192 (encs xs).length ++ (encs xs ++ b)).length < (lenHeader 192 (encs xs).length).length + (encs xs).length) := by
      simp
    rw [if_neg hlt, if_pos rfl]
    have h1 : ((lenHeader 192 (encs xs).length ++ (encs xs ++ b)).drop (lenHeader 192 (encs xs).length).length) = encs xs ++ b := by
      simp
    have h4 : (lenHeader 192 (encs xs).length ++ (encs xs ++ b)).drop ((lenHeader 192 (encs xs).length).length + (encs xs).length) = b := by
      rw [← List.drop_drop, h1]; simp
    rw [h1, h4]
    have h2 : (encs xs ++ b).take (encs xs).length = encs xs := by simp
    rw [h2]
    have := decs_encs xs hfa []
    rw [List.append_nil, decs_nil] at this
    simp only [Option.map_some, List.append_nil] at this
    rw [this]
theorem decs_encs : ∀ (xs : List Item), FitsAll xs → ∀ b : List Nat, decs (encs xs ++ b) = (decs b).map (fun ys => xs ++ ys)
  | [], _, b => by simp [encs]
  | x :: xs, hf, b => by
    rw [encs, List.append_assoc, decs_enc x hf.1, decs_encs xs hf.2]
    cases decs b <;> simp
end

theorem dec_enc {x : Item} (hf : Fits x) : dec (enc x) = some x := by
  have := decs_enc x hf []
  rw [List.append_nil, decs_nil] at this
  simp [dec, this]


/-! ## What decodes is what was encoded -/

theorem encs_of_decs : ∀ (m : Nat) (b : List Nat), b.length ≤ m → Bytes b → ∀ xs, decs b = some xs → encs xs = b := by
  intro m
  induction m using Nat.strong_induction_on with
  | _ m ih =>
    intro b hbm hb xs hx
    cases hhd : hd b with
    | none =>
      rw [decs_hd_none hhd] at hx
      by_cases hnil : b = []
      · rw [if_pos hnil] at hx
        simp only [Option.some.injEq] at hx; subst hx; subst hnil; simp [encs]
      · rw [if_neg hnil] at hx; simp at hx
    | some t =>
      obtain ⟨l, hl, n⟩ := t
      have hpos := hd_pos hhd
      have hhead := hd_header hb hhd
      have hb0 : 0 < b.length := List.length_pos_iff.mpr (by rintro rfl; simp [hd] at hhd)
      rw [decs_hd_some hhd] at hx
      by_cases htr : b.length < hl + n
      · rw [if_pos htr] at hx; simp at hx
      · rw [if_neg htr] at hx
        have key : b = b.take hl ++ ((b.drop hl).take n ++ b.drop (hl + n)) := by
          conv_lhs => rw [← List.take_append_drop hl b, ← List.take_append_drop n (b.drop hl)]
          rw [List.drop_drop]
          try simp [List.append_assoc]
        have hpl : ((b.drop hl).take n).length = n := by simp; omega
        have hbP : Bytes ((b.drop hl).take n) := fun d hd' => hb d (List.mem_of_mem_drop (List.mem_of_mem_take hd'))
        have hbR : Bytes (b.drop (hl + n)) := fun d hd' => hb d (List.mem_of_mem_drop hd')
        by_cases hL : l = true
        · rw [if_pos hL] at hx
          have hl1 : 0 < hl := hpos.2 hL
          cases hp : decs ((b.drop hl).take n) with
          | none => rw [hp] at hx; simp at hx
          | some ys =>
            rw [hp] at hx
            cases hr' : decs (b.drop (hl + n)) with
            | none => rw [hr'] at hx; simp at hx
            | some zs =>
              rw [hr'] at hx
              simp only [Option.map_some, Option.some.injEq] at hx
              subst hx
              have ih1 := ih ((b.drop hl).take n).length (by simp; omega) ((b.drop hl).take n) le_rfl hbP ys hp
              have ih2 := ih (b.drop (hl + n)).length (by simp; omega) (b.drop (hl + n)) le_rfl hbR zs hr'
              have hh : b.take hl = lenHeader 192 n := by
                rcases hhead with ⟨_, h2, _⟩ | ⟨_, h2⟩
                · exfalso; simp [hL] at h2
                · simpa [hL] using h2
              rw [encs, enc, ih1, ih2, hpl, ← hh, List.append_assoc]
              exact key.symm
        · have hF : l = false := by simpa using hL
          rw [if_neg hL] at hx
          by_cases hbad : badSingle hl ((b.drop hl).take n) = true
          · rw [if_pos hbad] at hx; simp at hx
          · rw [if_neg hbad] at hx
            cases hr' : decs (b.drop (hl + n)) with
            | none => rw [hr'] at hx; simp at hx
            | some zs =>
              rw [hr'] at hx
              simp only [Option.map_some, Option.some.injEq] at hx
              subst hx
              have ih2 := ih (b.drop (hl + n)).length (by simp; omega) (b.drop (hl + n)) le_rfl hbR zs hr'
              rw [encs, enc, ih2]
              rcases hhead with ⟨h0, _, h1, x, hx1, hx2⟩ | ⟨h1, h2⟩
              · subst h0; subst h1
                cases b with
                | nil => simp at hx1
                | cons y t =>
                  simp at hx1; subst hx1
                  simp [encStr, hx2]
              · have hs' : ∀ x, (b.drop hl).take n = [x] → 128 ≤ x := by
                  intro x hx'
                  by_contra hc
                  apply hbad
                  rw [badSingle_iff]
                  exact ⟨by omega, x, hx', by omega⟩
                rw [encStr_eq hs', hpl, ← (by simpa [hF] using h2 : b.take hl = lenHeader 128 n), List.append_assoc]
                exact key.symm

theorem enc_of_dec {b : List Nat} (hb : Bytes b) {x : Item} (h : dec b = some x) : enc x = b := by
  unfold dec at h
  split at h
  · rename_i y hy
    simp only [Option.some.injEq] at h; subst h
    have := encs_of_decs b.length b le_rfl hb _ hy
    simpa [encs] using this
  · simp at h

theorem dec_some_iff {b : List Nat} (hb : Bytes b) {x : Item} (hf : Fits x) : dec b = some x ↔ enc x = b := by
  constructor
  · exact enc_of_dec hb
  · rintro rfl; exact dec_enc hf

theorem enc_inj {x y : Item} (hx : Fits x) (hy : Fits y) (h : enc x = enc y) : x = y := by
  have := dec_enc hx
  rw [h, dec_enc hy] at this
  exact (Option.some.inj this).symm


/-! ## What is refused -/

theorem dec_none_of_decs_none {b : List Nat} (h : decs b = none) : dec b = none := by simp [dec, h]

theorem decs_none_of_hd_none {b : List Nat} (h : hd b = none) (hne : b ≠ []) : decs b = none := by
  rw [decs_hd_none h, if_neg hne]

theorem hd_long_none {c k : Nat} (hc : c = 183 ∨ c = 247) (hk : 1 ≤ k) (hk8 : k ≤ 8) (r : List Nat)
    (hbad : r.length < k ∨ (r.take k).head? = some 0 ∨ val (r.take k) < 56) :
    hd ((c + k) :: r) = none := by
  rw [hd_cons]
  rcases hc with rfl | rfl
  · rw [if_neg (by omega), if_neg (by omega), if_pos (by omega)]
    have : 183 + k - 183 = k := by omega
    rw [this]
    unfold hd.hdLong
    rcases hbad with h | h | h
    · rw [if_pos h]
    · by_cases h1 : r.length < k
      · rw [if_pos h1]
      · rw [if_neg h1, if_pos h]
    · by_cases h1 : r.length < k
      · rw [if_pos h1]
      · by_cases h2 : (r.take k).head? = some 0
        · rw [if_neg h1, if_pos h2]
        · rw [if_neg h1, if_neg h2, if_pos h]
  · rw [if_neg (by omega), if_neg (by omega), if_neg (by omega), if_neg (by omega)]
    have : 247 + k - 247 = k := by omega
    rw [this]
    unfold hd.hdLong
    rcases hbad with h | h | h
    · rw [if_pos h]
    · by_cases h1 : r.length < k
      · rw [if_pos h1]
      · rw [if_neg h1, if_pos h]
    · by_cases h1 : r.length < k
      · rw [if_pos h1]
      · by_cases h2 : (r.take k).head? = some 0
        · rw [if_neg h1, if_pos h2]
        · rw [if_neg h1, if_neg h2, if_pos h]

theorem dec_rejects_leading_zero {c k : Nat} (hc : c = 183 ∨ c = 247) (hk : 1 ≤ k) (hk8 : k ≤ 8) (r : List Nat) :
    dec ((c + k) :: 0 :: r) = none := by
  apply dec_none_of_decs_none
  apply decs_none_of_hd_none _ (by simp)
  apply hd_long_none hc hk hk8
  by_cases h : (0 :: r).length < k
  · exact Or.inl h
  · right; left
    obtain ⟨j, rfl⟩ : ∃ j, k = j + 1 := ⟨k - 1, by omega⟩
    simp

theorem dec_rejects_nonminimal {c k : Nat} (hc : c = 183 ∨ c = 247) (hk : 1 ≤ k) (hk8 : k ≤ 8) (lb r : List Nat)
    (hlb : lb.length = k) (h56 : val lb < 56) : dec ((c + k) :: (lb ++ r)) = none := by
  apply dec_none_of_decs_none
  apply decs_none_of_hd_none _ (by simp)
  apply hd_long_none hc hk hk8
  right; right
  rw [← hlb]; simpa using h56

theorem dec_rejects_single_byte_header {x : Nat} (hx : x < 128) (r : List Nat) : dec (129 :: x :: r) = none := by
  apply dec_none_of_decs_none
  have hh : hd (129 :: x :: r) = some (false, 1, 1) := by simp [hd]
  rw [decs_hd_some hh]
  have hlt : ¬ (129 :: x :: r).length < 1 + 1 := by simp
  rw [if_neg hlt, if_neg (by simp)]
  have : badSingle 1 (((129 :: x :: r).drop 1).take 1) = true := by simp [badSingle, hx]
  rw [if_pos this]

theorem encStr_length_ge (s : List Nat) : s.length ≤ (encStr s).length := by
  match s with
  | [] => simp
  | [x] => by_cases hx : x < 128 <;> simp [encStr, hx]
  | a :: b :: t => simp [encStr]

mutual
theorem fits_of_enc_length : ∀ (x : Item), (enc x).length < 2 ^ 64 → Fits x
  | .str s, h => by
    show s.length < 2 ^ 64
    have : s.length ≤ (enc (.str s)).length := encStr_length_ge s
    omega
  | .list xs, h => by
    have h1 : (encs xs).length < 2 ^ 64 := by
      have : (encs xs).length ≤ (enc (.list xs)).length := by simp [enc]
      omega
    exact ⟨h1, fitsAll_of_encs_length xs h1⟩
theorem fitsAll_of_encs_length : ∀ (xs : List Item), (encs xs).length < 2 ^ 64 → FitsAll xs
  | [], _ => trivial
  | x :: xs, h => by
    rw [encs, List.length_append] at h
    exact ⟨fits_of_enc_length x (by omega), fitsAll_of_encs_length xs (by omega)⟩
end

theorem dec_rejects_truncated {x : Item} (hl : (enc x).length < limit64) (hb : Bytes (enc x)) {k : Nat} (hk : k < (enc x).length) :
    dec ((enc x).take k) = none := by
  have hl' : (enc x).length < 2 ^ 64 := by unfold limit64 at hl; exact hl
  have hf : Fits x := fits_of_enc_length x hl'
  cases hd' : dec ((enc x).take k) with
  | none => rfl
  | some y =>
    exfalso
    have hbp : Bytes ((enc x).take k) := fun d hd'' => hb d (List.mem_of_mem_take hd'')
    have hy := enc_of_dec hbp hd'
    have hfy : Fits y := fits_of_enc_length y (by rw [hy]; simp; omega)
    have h1 := decs_enc y hfy ((enc x).drop k)
    rw [hy, List.take_append_drop] at h1
    have h2 := decs_enc x hf []
    rw [List.append_nil, decs_nil] at h2
    rw [h2] at h1
    cases hq : decs ((enc x).drop k) with
    | none => rw [hq] at h1; simp at h1
    | some zs =>
      rw [hq] at h1
      simp only [Option.map_some, Option.some.injEq, Option.map_some] at h1
      have hbq : Bytes ((enc x).drop k) := fun d hd'' => hb d (List.mem_of_mem_drop hd'')
      have h3 := encs_of_decs _ _ le_rfl hbq zs hq
      have : zs = [] := by
        injection h1 with _ h4
        exact h4.symm
      rw [this] at h3
      have : ((enc x).drop k).length = 0 := by rw [← h3]; simp [encs]
      simp at this; omega

theorem dec_rejects_trailing {x : Item} (hf : Fits x) {b : List Nat} (hb : Bytes b) (hne : b ≠ []) :
    dec (enc x ++ b) = none := by
  cases hd' : decs b with
  | none =>
    have h1 := decs_enc x hf b
    rw [hd'] at h1
    simp [dec, h1]
  | some zs =>
    have h1 := decs_enc x hf b
    rw [hd'] at h1
    have h3 := encs_of_decs _ _ le_rfl hb zs hd'
    cases zs with
    | nil => exact absurd (by simpa [encs] using h3.symm) hne
    | cons z zt => simp [dec, h1]

end OstiaRlp
