-- Needs no review: what is proven is stated in Challenge.lean, which is pinned. `lake comparator` (formal/comparator.json) builds this file
-- only in its sandbox, and accepts it only if each of the seventeen theorems named there has exactly the statement it has in Challenge.lean
-- (as a kernel term), rests on no axiom but propext, Classical.choice and Quot.sound, and passes the kernel (formal/README.md, "How the
-- statements are checked"). Nothing declared here changes how Challenge.lean reads.
import OstiaFold.Spec
open Aeneas Aeneas.Std Result ControlFlow
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace zk_fold_acc.Proof
open zk_fold_acc

/-! ## The field -/

theorem P_pos : 0 < Spec.P := by simp [Spec.P]

theorem canon_lt (x : Nat) : Spec.canon x < Spec.P := Nat.mod_lt _ P_pos

theorem canon_of_lt {x : Nat} (h : x < Spec.P) : Spec.canon x = x := Nat.mod_eq_of_lt h

theorem map_canon_of_lt {l : List Nat} (h : ∀ x ∈ l, x < Spec.P) : l.map Spec.canon = l := by
  induction l with
  | nil => rfl
  | cons a t ih =>
    simp only [List.map_cons, List.cons.injEq]
    exact ⟨canon_of_lt (h a (by simp)), ih (fun x hx => h x (by simp [hx]))⟩

theorem canon_canon (x : Nat) : Spec.canon (Spec.canon x) = Spec.canon x := canon_of_lt (canon_lt x)

/-! ## The accumulator, as a function of the window -/

theorem acc_append (H : Spec.Hash) (hs : List (List Nat)) (h : List Nat) :
    Spec.acc H (hs ++ [h]) = Spec.step H (Spec.acc H hs) (Spec.slots h) := by
  simp [Spec.acc, List.foldl_append]

theorem acc_length (H : Spec.Hash) (hs : List (List Nat)) : (Spec.acc H hs).length = 4 := by
  induction hs using List.reverseRecOn with
  | nil => rfl
  | append_singleton hs h ih => rw [acc_append]; exact H.four _

theorem inputsFrom_append (H : Spec.Hash) (hs : List (List Nat)) (h : List Nat) (a : List Nat) :
    Spec.inputsFrom H (hs ++ [h]) a =
      Spec.inputsFrom H hs a ++ [Spec.stepInput (hs.foldl (fun a h => Spec.step H a (Spec.slots h)) a) (Spec.slots h)] := by
  induction hs generalizing a with
  | nil => simp [Spec.inputsFrom]
  | cons x t ih => simp [Spec.inputsFrom, ih]

theorem stepInputs_append (H : Spec.Hash) (hs : List (List Nat)) (h : List Nat) :
    Spec.stepInputs H (hs ++ [h]) = Spec.stepInputs H hs ++ [Spec.stepInput (Spec.acc H hs) (Spec.slots h)] := by
  simp [Spec.stepInputs, inputsFrom_append, Spec.acc]

/-! ## The slots hold the hash -/

theorem getD_lt {l : List Nat} (hl : ∀ x ∈ l, x < 256) (i : Nat) : l.getD i 0 < 256 := by
  rw [List.getD_eq_getElem?_getD]
  rcases h : l[i]? with _ | a
  · simp
  · simp only [Option.getD_some]
    exact hl a (List.mem_of_getElem? h)

theorem leafBytes_lt {h : List Nat} (hb : ∀ x ∈ h, x < 256) : ∀ x ∈ Spec.leafBytes h, x < 256 := by
  intro x hx
  simp only [Spec.leafBytes, List.mem_cons, List.mem_append, List.mem_replicate] at hx
  rcases hx with rfl | hx | ⟨_, rfl⟩
  · omega
  · exact hb x hx
  · omega

theorem le4_lt {bs : List Nat} (hb : ∀ x ∈ bs, x < 256) (i : Nat) : Spec.le4 bs i < 2 ^ 32 := by
  have h0 := getD_lt hb i; have h1 := getD_lt hb (i + 1); have h2 := getD_lt hb (i + 2); have h3 := getD_lt hb (i + 3)
  simp only [Spec.le4]
  omega

theorem slots_lt {h : List Nat} (hb : ∀ x ∈ h, x < 256) : ∀ x ∈ Spec.slots h, x < 2 ^ 32 := by
  intro x hx
  simp only [Spec.slots, List.mem_map] at hx
  obtain ⟨k, _, rfl⟩ := hx
  exact le4_lt (leafBytes_lt hb) _

theorem slots_length (h : List Nat) : (Spec.slots h).length = 64 := by simp [Spec.slots]

theorem le4_inj {bs bs' : List Nat} (hb : ∀ x ∈ bs, x < 256) (hb' : ∀ x ∈ bs', x < 256) (i : Nat)
    (e : Spec.le4 bs i = Spec.le4 bs' i) : ∀ r, r < 4 → bs.getD (i + r) 0 = bs'.getD (i + r) 0 := by
  have h0 := getD_lt hb i; have h1 := getD_lt hb (i + 1); have h2 := getD_lt hb (i + 2); have h3 := getD_lt hb (i + 3)
  have g0 := getD_lt hb' i; have g1 := getD_lt hb' (i + 1); have g2 := getD_lt hb' (i + 2); have g3 := getD_lt hb' (i + 3)
  simp only [Spec.le4] at e
  intro r hr
  obtain rfl | rfl | rfl | rfl : r = 0 ∨ r = 1 ∨ r = 2 ∨ r = 3 := by omega
  all_goals (try simp only [Nat.add_zero]); omega

theorem leafBytes_getD_succ {h : List Nat} (hl : h.length = 32) {j : Nat} (hj : j < 32) :
    (Spec.leafBytes h).getD (j + 1) 0 = h.getD j 0 := by
  simp only [Spec.leafBytes, List.getD_eq_getElem?_getD, List.getElem?_cons_succ]
  rw [List.getElem?_append_left (by omega)]

theorem slots_inj {h h' : List Nat} (hl : h.length = 32) (hl' : h'.length = 32) (hb : ∀ x ∈ h, x < 256) (hb' : ∀ x ∈ h', x < 256)
    (e : Spec.slots h = Spec.slots h') : h = h' := by
  have key : ∀ j, j < 32 → h.getD j 0 = h'.getD j 0 := by
    intro j hj
    have hk : (j + 1) / 4 < 64 := by omega
    have e1 := congrArg (fun l => l[(j + 1) / 4]?) e
    simp only [Spec.slots, List.getElem?_map, List.getElem?_range hk, Option.map_some] at e1
    have e2 := le4_inj (leafBytes_lt hb) (leafBytes_lt hb') (4 * ((j + 1) / 4)) (Option.some.inj e1) ((j + 1) % 4) (Nat.mod_lt _ (by omega))
    have e3 : 4 * ((j + 1) / 4) + (j + 1) % 4 = j + 1 := by omega
    rw [e3] at e2
    have hj1 : (Spec.leafBytes h).getD (j + 1) 0 = h.getD j 0 := leafBytes_getD_succ hl hj
    have hj2 : (Spec.leafBytes h').getD (j + 1) 0 = h'.getD j 0 := leafBytes_getD_succ hl' hj
    rw [hj1, hj2] at e2
    exact e2
  apply List.ext_getElem (by omega)
  intro j h1 h2
  have := key j (by omega)
  simpa [List.getD_eq_getElem?_getD, h1, h2] using this

/-! ## F1a: the accumulator binds the window -/

theorem append_map_canon {A S A' S' : List Nat} (hA : A.length = A'.length) (e : (A ++ S).map Spec.canon = (A' ++ S').map Spec.canon) :
    A.map Spec.canon = A'.map Spec.canon ∧ S.map Spec.canon = S'.map Spec.canon := by
  simp only [List.map_append] at e
  exact List.append_inj e (by simpa using hA)

theorem acc_injective' (H : Spec.Hash) (hs1 hs2 : List (List Nat))
    (hb1 : ∀ h ∈ hs1, h.length = 32 ∧ ∀ x ∈ h, x < 256) (hb2 : ∀ h ∈ hs2, h.length = 32 ∧ ∀ x ∈ h, x < 256)
    (hcol : Spec.NoCollision H (Spec.stepInputs H hs1) (Spec.stepInputs H hs2))
    (hz : Spec.NoZeroPreimage H (Spec.stepInputs H hs1 ++ Spec.stepInputs H hs2))
    (heq : (Spec.acc H hs1).map Spec.canon = (Spec.acc H hs2).map Spec.canon) :
    hs1 = hs2 := by
  induction hs1 using List.reverseRecOn generalizing hs2 with
  | nil =>
    rcases List.eq_nil_or_concat hs2 with rfl | ⟨zs, z, rfl⟩
    · rfl
    · simp only [List.concat_eq_append] at hb2 hcol hz heq ⊢
      exfalso
      apply hz (Spec.stepInput (Spec.acc H zs) (Spec.slots z))
      · simp [stepInputs_append]
      · rw [acc_append] at heq
        simpa [Spec.step, Spec.acc0, Spec.acc, Spec.canon] using heq.symm
  | append_singleton ys y ih =>
    rcases List.eq_nil_or_concat hs2 with rfl | ⟨zs, z, rfl⟩
    · exfalso
      apply hz (Spec.stepInput (Spec.acc H ys) (Spec.slots y))
      · simp [stepInputs_append]
      · rw [acc_append] at heq
        simpa [Spec.step, Spec.acc0, Spec.acc, Spec.canon] using heq
    · simp only [List.concat_eq_append] at hb2 hcol hz heq ⊢
      rw [acc_append, acc_append] at heq
      have hin : Spec.stepInput (Spec.acc H ys) (Spec.slots y) = Spec.stepInput (Spec.acc H zs) (Spec.slots z) := by
        by_contra hne
        apply hcol (Spec.stepInput (Spec.acc H ys) (Spec.slots y)) (by simp [stepInputs_append])
          (Spec.stepInput (Spec.acc H zs) (Spec.slots z)) (by simp [stepInputs_append]) hne
        simpa [Spec.step] using heq
      simp only [Spec.stepInput] at hin
      obtain ⟨hA, hS⟩ := append_map_canon (by rw [acc_length, acc_length]) hin
      have hy := hb1 y (by simp)
      have hz' := hb2 z (by simp)
      have hsl : Spec.slots y = Spec.slots z := by
        have h1 := map_canon_of_lt (l := Spec.slots y) (fun x hx => lt_of_lt_of_le (slots_lt hy.2 x hx) (by simp [Spec.P]))
        have h2 := map_canon_of_lt (l := Spec.slots z) (fun x hx => lt_of_lt_of_le (slots_lt hz'.2 x hx) (by simp [Spec.P]))
        rw [← h1, ← h2]; exact hS
      have hyz := slots_inj hy.1 hz'.1 hy.2 hz'.2 hsl
      have hrest : ys = zs := by
        refine ih zs (fun h hh => hb1 h (by simp [hh])) (fun h hh => hb2 h (by simp [hh])) ?_ ?_ hA
        · intro x hx y' hy' hne
          exact hcol x (by simp [stepInputs_append, hx]) y' (by simp [stepInputs_append, hy']) hne
        · intro x hx
          apply hz x
          simp only [List.mem_append, stepInputs_append, List.mem_singleton] at hx ⊢
          tauto
      subst hrest; subst hyz; rfl


/-! ## The circuit's templates -/

theorem getD_lt_P {l : List Nat} (hl : ∀ x ∈ l, x < Spec.P) (i : Nat) : l.getD i 0 < Spec.P := by
  rw [List.getD_eq_getElem?_getD]
  rcases h : l[i]? with _ | a
  · simp [Spec.P]
  · simp only [Option.getD_some]
    exact hl a (List.mem_of_getElem? h)

theorem seg_canon {l : List Nat} (hl : ∀ x ∈ l, x < Spec.P) (i : Nat) : (Spec.seg l i).map Spec.canon = Spec.seg l i := by
  apply map_canon_of_lt
  intro x hx
  simp only [Spec.seg, List.mem_map] at hx
  obtain ⟨k, _, rfl⟩ := hx
  exact getD_lt_P hl _

theorem seg_eq_iff (a b : List Nat) (i j : Nat) :
    Spec.seg a i = Spec.seg b j ↔ ∀ k, k < 4 → a.getD (i + k) 0 = b.getD (j + k) 0 := by
  simp only [Spec.seg]
  rw [List.map_inj_left]
  simp

theorem circom_normalize (H : Spec.Hash) (publics free : List Nat) (hpc : ∀ x ∈ publics, x < Spec.P) (hfc : ∀ x ∈ free, x < Spec.P) :
    Spec.Circom.normalizePublics H publics free =
      Spec.normalize H publics free Spec.Circom.programVk Spec.Circom.rootC := by
  have h1 : free.map Spec.canon = free := map_canon_of_lt hfc
  have h2 : (free ++ publics).map Spec.canon = free ++ publics := by
    apply map_canon_of_lt; intro x hx; simp only [List.mem_append] at hx; rcases hx with hx | hx; exact hfc x hx; exact hpc x hx
  simp [Spec.Circom.normalizePublics, Spec.normalize, Spec.step, Spec.stepInput, Spec.outputs, h1, h2]

theorem circom_aggregate (a b : List Nat) (ha : a.length = 64) (hb : b.length = 64) (hac : ∀ x ∈ a, x < Spec.P) (hbc : ∀ x ∈ b, x < Spec.P) :
    (∀ o, Spec.Circom.aggregatePublics a b = some o ↔ Spec.aggregate a b = core.result.Result.Ok (o ++ List.replicate 47 0)) ∧
    (Spec.Circom.aggregatePublics a b = none ↔ ∃ e, Spec.aggregate a b = core.result.Result.Err e) := by
  have c1 := seg_canon hac; have c2 := seg_canon hbc
  have a8 : Spec.canon (a.getD 8 0) = a.getD 8 0 := canon_of_lt (getD_lt_P hac 8)
  have b8 : Spec.canon (b.getD 8 0) = b.getD 8 0 := canon_of_lt (getD_lt_P hbc 8)
  have e1 : (Spec.seg a 4 = Spec.seg b 0) ↔ ∀ i, i < 4 → a.getD (4 + i) 0 = b.getD i 0 := by
    rw [seg_eq_iff]; simp only [Nat.zero_add]
  have e2 : (Spec.seg a 9 = Spec.seg b 9) ↔ ∀ i, i < 4 → a.getD (9 + i) 0 = b.getD (9 + i) 0 := seg_eq_iff a b 9 9
  have e3 : (Spec.seg a 13 = Spec.seg b 13) ↔ ∀ i, i < 4 → a.getD (13 + i) 0 = b.getD (13 + i) 0 := seg_eq_iff a b 13 13
  have cond : (∀ i, i < 4 → a.getD (4 + i) 0 = b.getD i 0 ∧ a.getD (9 + i) 0 = b.getD (9 + i) 0 ∧ a.getD (13 + i) 0 = b.getD (13 + i) 0) ↔
      (Spec.seg a 4 = Spec.seg b 0 ∧ Spec.seg a 9 = Spec.seg b 9 ∧ Spec.seg a 13 = Spec.seg b 13) := by
    rw [e1, e2, e3]
    constructor
    · intro h; exact ⟨fun i hi => (h i hi).1, fun i hi => (h i hi).2.1, fun i hi => (h i hi).2.2⟩
    · rintro ⟨h1, h2, h3⟩ i hi; exact ⟨h1 i hi, h2 i hi, h3 i hi⟩
  by_cases hc : (Spec.seg a 4 = Spec.seg b 0 ∧ Spec.seg a 9 = Spec.seg b 9 ∧ Spec.seg a 13 = Spec.seg b 13)
  · have hc' := cond.mpr hc
    have hspec : Spec.aggregate a b = core.result.Result.Ok
        ((Spec.seg a 0) ++ (Spec.seg b 4) ++ [(a.getD 8 0 + b.getD 8 0) % Spec.P] ++ (Spec.seg a 9) ++ (Spec.seg a 13) ++ List.replicate 47 0) := by
      simp only [Spec.aggregate, c1, c2, a8, b8, hc.1, hc.2.1, hc.2.2, Spec.outputs]
      simp [hc.1, hc.2.1, hc.2.2]
    have hcirc : Spec.Circom.aggregatePublics a b =
        some ((Spec.seg a 0) ++ (Spec.seg b 4) ++ [(a.getD 8 0 + b.getD 8 0) % Spec.P] ++ (Spec.seg a 9) ++ (Spec.seg a 13)) := by
      unfold Spec.Circom.aggregatePublics
      rw [if_pos hc']
      simp only [Spec.seg, Nat.zero_add]
    have hX : ((Spec.seg a 0) ++ (Spec.seg b 4) ++ [(a.getD 8 0 + b.getD 8 0) % Spec.P] ++ (Spec.seg a 9) ++ (Spec.seg a 13) ++ List.replicate 47 0) =
        ((Spec.seg a 0) ++ (Spec.seg b 4) ++ [(a.getD 8 0 + b.getD 8 0) % Spec.P] ++ (Spec.seg a 9) ++ (Spec.seg a 13)) ++ List.replicate 47 0 := by
      simp only [List.append_assoc]
    rw [hspec, hcirc, hX]
    refine ⟨fun o => ?_, ?_⟩
    · simp only [Option.some.injEq, core.result.Result.Ok.injEq, List.append_cancel_right_eq]
    · simp
  · have hc' : ¬ (∀ i, i < 4 → a.getD (4 + i) 0 = b.getD i 0 ∧ a.getD (9 + i) 0 = b.getD (9 + i) 0 ∧ a.getD (13 + i) 0 = b.getD (13 + i) 0) :=
      fun h => hc (cond.mp h)
    have hcirc : Spec.Circom.aggregatePublics a b = none := by
      unfold Spec.Circom.aggregatePublics
      rw [if_neg hc']
    have hspec : ∃ e, Spec.aggregate a b = core.result.Result.Err e := by
      by_cases h1 : Spec.seg a 4 = Spec.seg b 0
      · have h23 : ¬ (Spec.seg a 9 = Spec.seg b 9 ∧ Spec.seg a 13 = Spec.seg b 13) := fun h => hc ⟨h1, h⟩
        refine ⟨.OtherKeys, ?_⟩
        simp only [Spec.aggregate, c1, c2, h1]
        simp [not_and_or.mp h23]
      · exact ⟨.NotConsecutive, by simp [Spec.aggregate, c1, c2, h1]⟩
    rw [hcirc]
    refine ⟨fun o => ?_, ?_⟩
    · simp
      intro h
      obtain ⟨e, he⟩ := hspec
      rw [he] at h
      cases h
    · exact ⟨fun _ => hspec, fun _ => rfl⟩


/-! ## Lists: a run filled in by position -/

theorem ext_range {l : List Nat} {n : Nat} (G : Nat → Nat) (hl : l.length = n) (h : ∀ j, j < n → l[j]? = some (G j)) :
    l = (List.range n).map G := by
  apply List.ext_getElem (by simp [hl])
  intro j h1 h2
  have := h j (by omega)
  rw [List.getElem?_eq_getElem h1] at this
  simp only [List.getElem_map, List.getElem_range]
  exact Option.some.inj this

theorem nums_length {n : Std.Usize} (a : Array Std.U64 n) : (Spec.nums a).length = n.val := by
  simp [Spec.nums]

theorem nums_getElem? {n : Std.Usize} (a : Array Std.U64 n) (j : Nat) (hj : j < n.val) :
    (Spec.nums a)[j]? = some (a.val[j]'(by have := a.property; omega)).val := by
  have := a.property
  simp [Spec.nums, List.getElem?_map, List.getElem?_eq_getElem (show j < a.val.length by omega)]

theorem nums_set {n : Std.Usize} (a : Array Std.U64 n) (i : Std.Usize) (x : Std.U64) :
    Spec.nums (a.set i x) = (Spec.nums a).set i.val x.val := by
  simp [Spec.nums, Array.set_val_eq, List.map_set]

theorem getD_nums {n : Std.Usize} (a : Array Std.U64 n) (j : Nat) (hj : j < n.val) :
    (Spec.nums a).getD j 0 = (a.val[j]'(by have := a.property; omega)).val := by
  rw [List.getD_eq_getElem?_getD, nums_getElem? a j hj]; rfl

theorem spec_ok_exists {α : Type} {m : Result α} {P : α → Prop} (h : WP.spec m P) : ∃ y, m = ok y ∧ P y := by
  cases m <;> first | exact ⟨_, rfl, by simpa using h⟩ | (exfalso; simp at h) | (exfalso; simpa using h)

theorem cast_val (x : Std.Usize) : (UScalar.cast .U64 x).val = x.val := by
  apply UScalar.cast_val_mod_pow_greater_numBits_eq
  cases System.Platform.numBits_eq <;> simp_all

theorem P_val : P.val = Spec.P := by simp [global_simps, Spec.P]

theorem u64_lt (x : Std.U64) : x.val < 18446744073709551616 := by scalar_tac

/-! ## The field -/

@[step] theorem canonical_spec (x : Std.U64) : canonical x ⦃ r => r.val = Spec.canon x.val ∧ r.val < Spec.P ⦄ := by
  have hP : P.val = Spec.P := P_val
  have hx := u64_lt x
  unfold canonical
  split
  · rename_i h
    have h' : Spec.P ≤ x.val := by rw [← hP]; scalar_tac
    step*
    simp only [Spec.canon, Spec.P] at *
    omega
  · rename_i h
    have h' : x.val < Spec.P := by rw [← hP]; scalar_tac
    simp only [WP.spec_ok]
    exact ⟨by simp [Spec.canon, Nat.mod_eq_of_lt h'], h'⟩

theorem cast128_val (x : Std.U128) (h : x.val < 18446744073709551616) : (UScalar.cast .U64 x).val = x.val := by
  first
    | exact UScalar.cast_val_mod_pow_of_inBounds_eq _ _ (by simpa using h)
    | (simp [UScalar.cast_val_eq]; omega)

@[step] theorem add_spec (a b : Std.U64) :
    add a b ⦃ r => r.val = (Spec.canon a.val + Spec.canon b.val) % Spec.P ⦄ := by
  have hP : P.val = Spec.P := P_val
  have hP' : (core.convert.num.FromU128U64.from P).val = Spec.P := by rw [core.convert.num.FromU128U64.from_val_eq, hP]
  unfold add
  simp only [lift]
  step*
  simp only [core.convert.num.FromU128U64.from_val_eq] at s_post
  have ca := canon_lt a.val
  have cb := canon_lt b.val
  split
  · rename_i hge
    have hge' : Spec.P ≤ s.val := by scalar_tac
    step*
    have hs1 : s1.val < 18446744073709551616 := by simp [Spec.P] at *; omega
    rw [cast128_val s1 hs1, s1_post, s_post, hP', i_post, i2_post]
    simp only [Spec.P] at *
    omega
  · rename_i hlt
    have hlt' : s.val < Spec.P := by scalar_tac
    have hs1 : s.val < 18446744073709551616 := by simp [Spec.P] at *; omega
    step*
    rw [cast128_val s hs1, s_post, i_post, i2_post]
    simp only [Spec.P] at *
    omega

/-! ## The slots -/

theorem leafBytes_getD {h : List Nat} (hl : h.length = 32) (j : Nat) :
    (Spec.leafBytes h).getD j 0 = if j = 0 then 32 else if j ≤ 32 then h.getD (j - 1) 0 else 0 := by
  rcases j with _ | j
  · rfl
  · by_cases h1 : j < 32
    · rw [leafBytes_getD_succ hl h1, if_neg (by omega), if_pos (by omega)]
      rfl
    · have h0 : (Spec.leafBytes h).getD (j + 1) 0 = 0 := by
        simp only [Spec.leafBytes, List.getD_eq_getElem?_getD, List.getElem?_cons_succ]
        rw [List.getElem?_append_right (by omega), List.getElem?_replicate]
        split <;> simp
      rw [h0, if_neg (by omega), if_neg (by omega)]

theorem getD_hashBytes (h : Array Std.U8 32#usize) (j : Nat) (hj : j < 32) :
    (Spec.hashBytes h).getD j 0 = (h.val[j]'(by have hl : h.val.length = 32 := h.property; omega)).val := by
  have hl : h.val.length = 32 := h.property
  rw [Spec.hashBytes, List.getD_eq_getElem?_getD, List.getElem?_map, List.getElem?_eq_getElem (show j < h.val.length by omega)]
  rfl

@[step] theorem leaf_byte_spec (h : Array Std.U8 32#usize) (j : Std.Usize) :
    leaf_byte h j ⦃ r => r.val = (Spec.leafBytes (Spec.hashBytes h)).getD j.val 0 ∧ r.val < 256 ⦄ := by
  have hl : (Spec.hashBytes h).length = 32 := by simp [Spec.hashBytes]
  unfold leaf_byte
  rw [leafBytes_getD hl]
  split
  · rename_i hj
    have : j.val = 0 := by scalar_tac
    simp [this]
  · rename_i hj
    split
    · rename_i hj2
      have hj' : ¬ j.val = 0 := by scalar_tac
      have hj2' : j.val ≤ 32 := by scalar_tac
      rw [if_neg hj', if_pos hj2']
      step*
      refine ⟨?_, ?_⟩
      · rw [core.convert.num.FromU64U8.from_val_eq, i1_post, ← i_post]
        exact (getD_hashBytes h i.val (by omega)).symm
      · rw [core.convert.num.FromU64U8.from_val_eq]; scalar_tac
    · rename_i hj2
      have : ¬ j.val ≤ 32 := by scalar_tac
      have : ¬ j.val = 0 := by scalar_tac
      simp [*]


theorem eq_of_getD {r l : List Nat} {n : Nat} (hl : l.length = n) (hr : r.length = n) (h : ∀ j, j < n → r[j]? = some (l.getD j 0)) : r = l := by
  apply List.ext_getElem?
  intro j
  by_cases hj : j < n
  · rw [h j hj, List.getElem?_eq_getElem (show j < l.length by omega)]
    simp [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem (show j < l.length by omega)]
  · rw [List.getElem?_eq_none (by omega), List.getElem?_eq_none (by omega)]

theorem getD_slots (h : List Nat) (j : Nat) (hj : j < 64) :
    (Spec.slots h).getD j 0 = Spec.le4 (Spec.leafBytes h) (4 * j) := by
  simp [Spec.slots, List.getD_eq_getElem?_getD, List.getElem?_map, List.getElem?_range hj]


theorem getD_map_canon (l : List Nat) (k : Nat) : (l.map Spec.canon).getD k 0 = Spec.canon (l.getD k 0) := by
  simp only [List.getD_eq_getElem?_getD, List.getElem?_map]
  rcases l[k]? with _ | a <;> simp [Spec.canon]

theorem cat_getD (l1 l2 : List Nat) (h1 : l1.length = 4) (h2 : l2.length = 64) (i : Nat) (hi : i < 68) :
    (l1 ++ l2).getD i 0 = if i < 4 then l1.getD i 0 else l2.getD (i - 4) 0 := by
  by_cases h : i < 4
  · simp [List.getD_eq_getElem?_getD, List.getElem?_append_left (show i < l1.length by omega), h]
  · simp [List.getD_eq_getElem?_getD, List.getElem?_append_right (show l1.length ≤ i by omega), h, h1]

theorem leaf_slots_loop_spec (h : Array Std.U8 32#usize) (out : Array Std.U64 64#usize) (k : Std.Usize)
    (hk : k.val ≤ 64)
    (hI : ∀ j, j < k.val → (Spec.nums out)[j]? = some ((Spec.slots (Spec.hashBytes h)).getD j 0)) :
    leaf_slots_loop h out k ⦃ r => ∀ j, j < 64 → (Spec.nums r)[j]? = some ((Spec.slots (Spec.hashBytes h)).getD j 0) ⦄ := by
  unfold leaf_slots_loop
  apply loop.spec_decr_nat (fun p => 64 - p.2.val)
    (fun p => p.2.val ≤ 64 ∧ ∀ j, j < p.2.val → (Spec.nums p.1)[j]? = some ((Spec.slots (Spec.hashBytes h)).getD j 0))
  · rintro ⟨out, k⟩ ⟨hk, hI⟩
    dsimp only at hk hI ⊢
    unfold leaf_slots_loop.body
    split
    · rename_i hlt
      have hlen := nums_length out
      step*
      have hv : i13.val = Spec.le4 (Spec.leafBytes (Spec.hashBytes h)) (4 * k.val) := by
        simp only [Spec.le4, i13_post, i12_post, i9_post, i8_post, i5_post, i4_post, i1_post, i3_post, i7_post, i11_post, i2_post, i6_post, i10_post, i_post]
      refine ⟨by scalar_tac, ?_, by scalar_tac⟩
      intro j hj
      have hlen' : (Spec.nums out).length = 64 := by rw [hlen]; rfl
      rw [a_post, nums_set, List.getElem?_set]
      by_cases hjk : k.val = j
      · subst hjk
        rw [if_pos rfl, if_pos (by rw [hlen']; scalar_tac), getD_slots _ _ (by scalar_tac), hv]
      · rw [if_neg hjk]
        exact hI j (by scalar_tac)
    · rename_i hlt
      simp only [WP.spec_ok]
      intro j hj
      apply hI
      scalar_tac
  · exact ⟨hk, hI⟩

@[step] theorem leaf_slots_spec' (h : Array Std.U8 32#usize) :
    leaf_slots h ⦃ r => Spec.nums r = Spec.slots (Spec.hashBytes h) ⦄ := by
  unfold leaf_slots
  have hs : (Spec.slots (Spec.hashBytes h)).length = 64 := slots_length _
  refine WP.spec_mono (leaf_slots_loop_spec h (Array.repeat 64#usize 0#u64) 0#usize (by simp) (by simp)) ?_
  intro r hr
  exact eq_of_getD hs (by simpa using nums_length r) hr

/-! ## The step -/

theorem getD_stepInput (acc sl : List Nat) (j : Nat) :
    (Spec.stepInput acc sl).getD j 0 = Spec.canon ((acc ++ sl).getD j 0) := getD_map_canon _ _

theorem pick_spec (acc : Array Std.U64 4#usize) (sl : Array Std.U64 64#usize) (i : Std.Usize) (hi : i.val < 68) :
    (if i < 4#usize then acc.index_usize i else do let i2 ← i - 4#usize; sl.index_usize i2) ⦃ x =>
      x.val = (Spec.nums acc ++ Spec.nums sl).getD i.val 0 ⦄ := by
  have ha : (Spec.nums acc).length = 4 := by simpa using nums_length acc
  have hs : (Spec.nums sl).length = 64 := by simpa using nums_length sl
  rw [cat_getD _ _ ha hs _ hi]
  split
  · rename_i h
    have h' : i.val < 4 := by scalar_tac
    rw [if_pos h']
    step*
    rw [getD_nums acc i.val (by simp; omega)]
    simp [*]
  · rename_i h
    have h' : ¬ i.val < 4 := by scalar_tac
    rw [if_neg h']
    step*
    rw [getD_nums sl (i.val - 4) (by simp; omega)]
    simp [*]

theorem step_loop_spec (acc : Array Std.U64 4#usize) (sl : Array Std.U64 64#usize) (input : Array Std.U64 68#usize) (i : Std.Usize)
    (hi : i.val ≤ 68)
    (hI : ∀ j, j < i.val → (Spec.nums input)[j]? = some ((Spec.stepInput (Spec.nums acc) (Spec.nums sl)).getD j 0)) :
    step_loop acc sl input i ⦃ r => ∀ j, j < 68 → (Spec.nums r)[j]? = some ((Spec.stepInput (Spec.nums acc) (Spec.nums sl)).getD j 0) ⦄ := by
  have ha := nums_length acc
  have hs := nums_length sl
  unfold step_loop
  apply loop.spec_decr_nat (fun p => 68 - p.2.val)
    (fun p => p.2.val ≤ 68 ∧ ∀ j, j < p.2.val → (Spec.nums p.1)[j]? = some ((Spec.stepInput (Spec.nums acc) (Spec.nums sl)).getD j 0))
  · rintro ⟨input, i⟩ ⟨hi, hI⟩
    dsimp only at hi hI ⊢
    unfold step_loop.body
    split
    · rename_i hlt
      have hlen : (Spec.nums input).length = 68 := by simpa using nums_length input
      refine WP.spec_bind (pick_spec acc sl i (by scalar_tac)) ?_
      intro x hx
      step*
      refine ⟨by scalar_tac, ?_, by scalar_tac⟩
      intro j hj
      rw [a_post, nums_set, List.getElem?_set]
      by_cases hjk : i.val = j
      · subst hjk
        rw [if_pos rfl, if_pos (by rw [hlen]; scalar_tac), getD_stepInput, i2_post, hx]
      · rw [if_neg hjk]
        exact hI j (by scalar_tac)
    · rename_i hlt
      simp only [WP.spec_ok]
      intro j hj
      apply hI
      scalar_tac
  · exact ⟨hi, hI⟩

theorem to_slice_val {n : Std.Usize} (a : Std.Array Std.U64 n) : (Array.to_slice a).val = a.val := by
  first | rfl | simp [Array.to_slice] | (unfold Array.to_slice; rfl)

theorem step_input_aux (acc : Array Std.U64 4#usize) (sl : Array Std.U64 64#usize) :
    ∃ input : Array Std.U64 68#usize, step_loop acc sl (Array.repeat 68#usize 0#u64) 0#usize = ok input ∧
      Spec.nums input = Spec.stepInput (Spec.nums acc) (Spec.nums sl) := by
  have h := step_loop_spec acc sl (Array.repeat 68#usize 0#u64) 0#usize (by simp) (by simp)
  obtain ⟨r, hr, hp⟩ := spec_ok_exists h
  refine ⟨r, hr, ?_⟩
  have ha := nums_length acc; have hs := nums_length sl
  have hl : (Spec.stepInput (Spec.nums acc) (Spec.nums sl)).length = 68 := by simp [Spec.stepInput, ha, hs]
  exact eq_of_getD hl (by simpa using nums_length r) hp


theorem step_eq {F : Type} (inst : zk_fold_acc.Family F) (fam : F) (H : Spec.Hash) (hc : Spec.Computes inst fam H)
    (acc : Array Std.U64 4#usize) (sl : Array Std.U64 64#usize) :
    ∃ w, zk_fold_acc.step inst fam acc sl = ok w ∧ Spec.nums w = Spec.step H (Spec.nums acc) (Spec.nums sl) := by
  obtain ⟨input, hr, hn⟩ := step_input_aux acc sl
  obtain ⟨w, hw1, hw2⟩ := hc (Array.to_slice input)
  refine ⟨w, ?_, ?_⟩
  · unfold zk_fold_acc.step
    simp only [lift]
    rw [hr]
    simpa using hw1
  · have : Spec.nums w = H.f (Spec.nums input) := by rw [to_slice_val] at hw2; exact hw2
    rw [this, hn]; rfl

theorem step_input {F : Type} (inst : zk_fold_acc.Family F) (fam : F) (acc : Array Std.U64 4#usize) (sl : Array Std.U64 64#usize) :
    ∃ input : Slice Std.U64, zk_fold_acc.step inst fam acc sl = inst.linear_hash fam input ∧
      input.val.length = 68 ∧ (∀ x ∈ input.val, x.val < Spec.P) ∧
      input.val.map (·.val) = Spec.stepInput (Spec.nums acc) (Spec.nums sl) := by
  obtain ⟨input, hr, hn⟩ := step_input_aux acc sl
  refine ⟨Array.to_slice input, ?_, ?_, ?_, ?_⟩
  · unfold zk_fold_acc.step
    simp only [lift]
    rw [hr]
    simp
  · have := input.property
    rw [to_slice_val]
    simpa using this
  · intro x hx
    rw [to_slice_val] at hx
    have h1 : x.val ∈ Spec.nums input := by
      simp only [Spec.nums, List.mem_map]
      exact ⟨x, hx, rfl⟩
    rw [hn] at h1
    simp only [Spec.stepInput, List.mem_map] at h1
    obtain ⟨y, _, hy⟩ := h1
    rw [← hy]
    exact canon_lt y
  · rw [to_slice_val]; exact hn

theorem step_spec {F : Type} (inst : zk_fold_acc.Family F) (fam : F) (H : Spec.Hash) (hc : Spec.Computes inst fam H)
    (acc : Array Std.U64 4#usize) (sl : Array Std.U64 64#usize) :
    zk_fold_acc.step inst fam acc sl ⦃ w => Spec.nums w = Spec.step H (Spec.nums acc) (Spec.nums sl) ⦄ := by
  obtain ⟨w, hw, hn⟩ := step_eq inst fam H hc acc sl
  rw [hw]
  exact (WP.spec_ok w).mpr hn

/-! ## The accumulator -/

theorem acc_take_succ (H : Spec.Hash) (hs : List (List Nat)) (i : Nat) (hi : i < hs.length) :
    Spec.acc H (hs.take (i + 1)) = Spec.step H (Spec.acc H (hs.take i)) (Spec.slots hs[i]) := by
  have : hs.take (i + 1) = hs.take i ++ [hs[i]] := by
    rw [List.take_succ, List.getElem?_eq_getElem hi]; rfl
  rw [this, acc_append]

theorem accumulator_loop_spec {F : Type} (inst : zk_fold_acc.Family F) (fam : F) (H : Spec.Hash) (hc : Spec.Computes inst fam H)
    (hs : Slice (Array Std.U8 32#usize)) (acc : Array Std.U64 4#usize) (i : Std.Usize)
    (hi : i.val ≤ hs.val.length) (hI : Spec.nums acc = Spec.acc H ((Spec.windowBytes hs).take i.val)) :
    accumulator_loop inst fam hs acc i ⦃ r => Spec.nums r = Spec.acc H (Spec.windowBytes hs) ⦄ := by
  unfold accumulator_loop
  apply loop.spec_decr_nat (fun p => hs.val.length - p.2.val)
    (fun p => p.2.val ≤ hs.val.length ∧ Spec.nums p.1 = Spec.acc H ((Spec.windowBytes hs).take p.2.val))
  · rintro ⟨acc, i⟩ ⟨hi, hI⟩
    dsimp only at hi hI ⊢
    unfold accumulator_loop.body
    have hlen := Slice.len_val hs
    dsimp only
    split
    · rename_i hlt
      have hlt' : i.val < hs.val.length := by simp [Slice.length] at hlen; scalar_tac
      step*
      obtain ⟨acc1, hacc, haccn⟩ := step_eq inst fam H hc acc a1
      rw [hacc]
      step*
      have hw : (Spec.windowBytes hs).length = hs.val.length := by simp [Spec.windowBytes]
      have hget : (Spec.windowBytes hs)[i.val]'(by omega) = Spec.hashBytes a := by
        simp [Spec.windowBytes, a_post]
      refine ⟨by omega, ?_, by omega⟩
      rw [haccn, hI, a1_post, i2_post, acc_take_succ H _ _ (by omega), hget]
    · rename_i hlt
      simp only [WP.spec_ok]
      have : i.val = hs.val.length := by simp [Slice.length] at hlen; scalar_tac
      have hwl : (Spec.windowBytes hs).length = hs.val.length := by simp [Spec.windowBytes]
      rw [hI, this, ← hwl, List.take_length]
  · exact ⟨hi, hI⟩

theorem accumulator_eq {F : Type} (inst : zk_fold_acc.Family F) (fam : F) (H : Spec.Hash) (hc : Spec.Computes inst fam H)
    (hs : Slice (Array Std.U8 32#usize)) :
    ∃ w, zk_fold_acc.accumulator inst fam hs = ok w ∧ Spec.nums w = Spec.acc H (Spec.windowBytes hs) := by
  have hz : Spec.nums ACC_0 = Spec.acc0 := by simp [ACC_0, Spec.nums, Spec.acc0, global_simps]
  have h := accumulator_loop_spec inst fam H hc hs ACC_0 0#usize (by simp) (by rw [hz]; simp [Spec.acc])
  exact spec_ok_exists h

theorem accumulator_spec {F : Type} (inst : zk_fold_acc.Family F) (fam : F) (H : Spec.Hash) (hc : Spec.Computes inst fam H)
    (hs : Slice (Array Std.U8 32#usize)) :
    zk_fold_acc.accumulator inst fam hs ⦃ w => Spec.nums w = Spec.acc H (Spec.windowBytes hs) ⦄ := by
  obtain ⟨w, hw, hn⟩ := accumulator_eq inst fam H hc hs
  rw [hw]
  exact (WP.spec_ok w).mpr hn

/-! ## The outputs -/

theorem outputs_getD {a b v r : List Nat} (c : Nat) (ha : a.length = 4) (hb : b.length = 4) (hv : v.length = 4) (hr : r.length = 4)
    (j : Nat) (hj : j < 64) :
    (Spec.outputs a b c v r).getD j 0 =
      if j < 4 then a.getD j 0 else if j < 8 then b.getD (j - 4) 0 else if j = 8 then c else if j < 13 then v.getD (j - 9) 0
      else if j < 17 then r.getD (j - 13) 0 else 0 := by
  simp only [Spec.outputs, List.getD_eq_getElem?_getD, List.getElem?_append, List.length_append, ha, hb, hv, hr, List.length_singleton,
    List.length_replicate, List.getElem?_replicate]
  split_ifs <;> first | omega | (simp_all; omega) | simp_all

theorem outputs_length {a b v r : List Nat} (c : Nat) (ha : a.length = 4) (hb : b.length = 4) (hv : v.length = 4) (hr : r.length = 4) :
    (Spec.outputs a b c v r).length = 64 := by
  simp [Spec.outputs, ha, hb, hv, hr]

theorem output_at_spec (i : Std.Usize) (ai ao : Array Std.U64 4#usize) (c : Std.U64) (vk root : Array Std.U64 4#usize)
    (hi : i.val < 64) :
    output_at i ai ao c vk root ⦃ x => x.val = (Spec.outputs (Spec.nums ai) (Spec.nums ao) c.val (Spec.nums vk) (Spec.nums root)).getD i.val 0 ⦄ := by
  have ha := nums_length ai; have hb := nums_length ao; have hv := nums_length vk; have hr := nums_length root
  simp only [show (4#usize).val = 4 from rfl] at ha hb hv hr
  unfold output_at
  rw [outputs_getD c.val ha hb hv hr i.val hi]
  split
  · rename_i h1
    have h1' : i.val < 4 := by scalar_tac
    rw [if_pos h1']
    step*
    rw [getD_nums ai i.val (by simp; omega)]
    simp [*]
  · rename_i h1
    have h1' : ¬ i.val < 4 := by scalar_tac
    rw [if_neg h1']
    split
    · rename_i h2
      have h2' : i.val < 8 := by scalar_tac
      rw [if_pos h2']
      step*
      rw [getD_nums ao (i.val - 4) (by simp; omega)]
      simp [*]
    · rename_i h2
      have h2' : ¬ i.val < 8 := by scalar_tac
      rw [if_neg h2']
      split
      · rename_i h3
        have h3' : i.val = 8 := by scalar_tac
        rw [if_pos h3']
        simp
      · rename_i h3
        have h3' : ¬ i.val = 8 := by scalar_tac
        rw [if_neg h3']
        split
        · rename_i h4
          have h4' : i.val < 13 := by scalar_tac
          rw [if_pos h4']
          step*
          rw [getD_nums vk (i.val - 9) (by simp; omega)]
          simp [*]
        · rename_i h4
          have h4' : ¬ i.val < 13 := by scalar_tac
          rw [if_neg h4']
          split
          · rename_i h5
            have h5' : i.val < 17 := by scalar_tac
            rw [if_pos h5']
            step*
            rw [getD_nums root (i.val - 13) (by simp; omega)]
            simp [*]
          · rename_i h5
            have h5' : ¬ i.val < 17 := by scalar_tac
            rw [if_neg h5']
            simp

theorem outputs_loop_spec (ai ao : Array Std.U64 4#usize) (c : Std.U64) (vk root : Array Std.U64 4#usize)
    (out : Array Std.U64 64#usize) (i : Std.Usize) (hi : i.val ≤ 64)
    (hI : ∀ j, j < i.val → (Spec.nums out)[j]? =
      some ((Spec.outputs (Spec.nums ai) (Spec.nums ao) c.val (Spec.nums vk) (Spec.nums root)).getD j 0)) :
    outputs_loop ai ao c vk root out i ⦃ r => ∀ j, j < 64 → (Spec.nums r)[j]? =
      some ((Spec.outputs (Spec.nums ai) (Spec.nums ao) c.val (Spec.nums vk) (Spec.nums root)).getD j 0) ⦄ := by
  unfold outputs_loop
  apply loop.spec_decr_nat (fun p => 64 - p.2.val)
    (fun p => p.2.val ≤ 64 ∧ ∀ j, j < p.2.val → (Spec.nums p.1)[j]? =
      some ((Spec.outputs (Spec.nums ai) (Spec.nums ao) c.val (Spec.nums vk) (Spec.nums root)).getD j 0))
  · rintro ⟨out, i⟩ ⟨hi, hI⟩
    dsimp only at hi hI ⊢
    unfold outputs_loop.body
    split
    · rename_i hlt
      have hlen := nums_length out
      have := output_at_spec i ai ao c vk root (by scalar_tac)
      step*
      have hlen' : (Spec.nums out).length = 64 := by rw [hlen]; rfl
      refine ⟨by scalar_tac, ?_, by scalar_tac⟩
      intro j hj
      rw [a_post, nums_set, List.getElem?_set]
      by_cases hjk : i.val = j
      · subst hjk
        rw [if_pos rfl, if_pos (by rw [hlen']; scalar_tac), i1_post]
      · rw [if_neg hjk]
        exact hI j (by scalar_tac)
    · rename_i hlt
      simp only [WP.spec_ok]
      intro j hj
      apply hI
      scalar_tac
  · exact ⟨hi, hI⟩

@[step] theorem outputs_spec (ai ao : Array Std.U64 4#usize) (c : Std.U64) (vk root : Array Std.U64 4#usize) :
    outputs ai ao c vk root ⦃ r => Spec.nums r = Spec.outputs (Spec.nums ai) (Spec.nums ao) c.val (Spec.nums vk) (Spec.nums root) ⦄ := by
  have ha := nums_length ai; have hb := nums_length ao; have hv := nums_length vk; have hr := nums_length root
  simp only [show (4#usize).val = 4 from rfl] at ha hb hv hr
  unfold outputs
  have hl := outputs_length c.val ha hb hv hr
  refine WP.spec_mono (outputs_loop_spec ai ao c vk root (Array.repeat 64#usize 0#u64) 0#usize (by simp) (by simp)) ?_
  intro r hr'
  exact eq_of_getD hl (by simpa using nums_length r) hr'

/-! ## The checks -/

theorem MIN_LEAVES_val : MIN_LEAVES.val = 2 := by simp [global_simps]

theorem list_eq_iff_getD {l l' : List Nat} {n : Nat} (hl : l.length = n) (hl' : l'.length = n) :
    l = l' ↔ ∀ k, k < n → l.getD k 0 = l'.getD k 0 := by
  constructor
  · rintro rfl k _; rfl
  · intro h
    apply List.ext_getElem (by omega)
    intro k h1 h2
    have := h k (by omega)
    simpa [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem h1, List.getElem?_eq_getElem h2] using this

theorem four_conj (P : Nat → Prop) : (∀ k, k < 4 → P k) ↔ P 0 ∧ P 1 ∧ P 2 ∧ P 3 := by
  constructor
  · intro h; exact ⟨h 0 (by omega), h 1 (by omega), h 2 (by omega), h 3 (by omega)⟩
  · rintro ⟨h0, h1, h2, h3⟩ k hk
    rcases (by omega : k = 0 ∨ k = 1 ∨ k = 2 ∨ k = 3) with rfl | rfl | rfl | rfl <;> assumption

theorem getD_seg (o : List Nat) (i k : Nat) (hk : k < 4) : (Spec.seg o i).getD k 0 = o.getD (i + k) 0 := by
  simp [Spec.seg, List.getD_eq_getElem?_getD, List.getElem?_map, List.getElem?_range hk]

theorem seg_length (o : List Nat) (i : Nat) : (Spec.seg o i).length = 4 := by simp [Spec.seg]

theorem seg_iff_words (o : List Nat) (i : Nat) (w : List Nat) (hw : w.length = 4) :
    (Spec.seg o i).map Spec.canon = w.map Spec.canon ↔
      Spec.canon (o.getD i 0) = Spec.canon (w.getD 0 0) ∧ Spec.canon (o.getD (i + 1) 0) = Spec.canon (w.getD 1 0) ∧
      Spec.canon (o.getD (i + 2) 0) = Spec.canon (w.getD 2 0) ∧ Spec.canon (o.getD (i + 3) 0) = Spec.canon (w.getD 3 0) := by
  rw [list_eq_iff_getD (n := 4) (by simp [seg_length]) (by simp [hw]), four_conj]
  simp only [Nat.add_zero, getD_map_canon, getD_seg _ _ _ (show 0 < 4 by omega), getD_seg _ _ _ (show 1 < 4 by omega),
    getD_seg _ _ _ (show 2 < 4 by omega), getD_seg _ _ _ (show 3 < 4 by omega)]

theorem nums_four (w : Array Std.U64 4#usize) : ∃ a b c d : Std.U64, w.val = [a, b, c, d] := by
  have h := w.property
  generalize w.val = l at h ⊢
  simp only [show (4#usize).val = 4 from rfl] at h
  rcases l with _ | ⟨a, _ | ⟨b, _ | ⟨c, _ | ⟨d, _ | ⟨e, l⟩⟩⟩⟩⟩ <;> simp at h
  exact ⟨a, b, c, d, rfl⟩

theorem seg_canon_eq_iff (o p : List Nat) (i j : Nat) :
    (Spec.seg o i).map Spec.canon = (Spec.seg p j).map Spec.canon ↔
      Spec.canon (o.getD i 0) = Spec.canon (p.getD j 0) ∧ Spec.canon (o.getD (i + 1) 0) = Spec.canon (p.getD (j + 1) 0) ∧
      Spec.canon (o.getD (i + 2) 0) = Spec.canon (p.getD (j + 2) 0) ∧ Spec.canon (o.getD (i + 3) 0) = Spec.canon (p.getD (j + 3) 0) := by
  rw [list_eq_iff_getD (n := 4) (by simp [seg_length]) (by simp [seg_length]), four_conj]
  simp only [Nat.add_zero, getD_map_canon, getD_seg _ _ _ (show 0 < 4 by omega), getD_seg _ _ _ (show 1 < 4 by omega),
    getD_seg _ _ _ (show 2 < 4 by omega), getD_seg _ _ _ (show 3 < 4 by omega)]

theorem seg_map_canon (o : List Nat) (i : Nat) :
    (Spec.seg o i).map Spec.canon =
      [Spec.canon (o.getD i 0), Spec.canon (o.getD (i + 1) 0), Spec.canon (o.getD (i + 2) 0), Spec.canon (o.getD (i + 3) 0)] := by
  simp [Spec.seg, List.range_succ]

@[step] theorem same_words_spec (a : Array Std.U64 64#usize) (i : Std.Usize) (w : Array Std.U64 4#usize) (hi : i.val + 3 < 64) :
    same_words a i w ⦃ r => (r = true ↔ (Spec.seg (Spec.nums a) i.val).map Spec.canon = (Spec.nums w).map Spec.canon) ⦄ := by
  have hw := nums_length w
  simp only [show (4#usize).val = 4 from rfl] at hw
  rw [seg_iff_words _ _ _ hw]
  have ga0 := getD_nums a i.val (by simp; omega)
  have ga1 := getD_nums a (i.val + 1) (by simp; omega)
  have ga2 := getD_nums a (i.val + 2) (by simp; omega)
  have ga3 := getD_nums a (i.val + 3) (by simp; omega)
  have gw0 := getD_nums w 0 (by simp)
  have gw1 := getD_nums w 1 (by simp)
  have gw2 := getD_nums w 2 (by simp)
  have gw3 := getD_nums w 3 (by simp)
  unfold same_words
  step*
  all_goals
    simp only [ga0, ga1, ga2, ga3, gw0, gw1, gw2, gw3]
    subst_vars
    simp_all [UScalar.eq_equiv]

@[step] theorem same_at_spec (a : Array Std.U64 64#usize) (i : Std.Usize) (b : Array Std.U64 64#usize) (j : Std.Usize)
    (hi : i.val + 3 < 64) (hj : j.val + 3 < 64) :
    same_at a i b j ⦃ r => (r = true ↔ (Spec.seg (Spec.nums a) i.val).map Spec.canon = (Spec.seg (Spec.nums b) j.val).map Spec.canon) ⦄ := by
  rw [seg_canon_eq_iff]
  have ga0 := getD_nums a i.val (by simp; omega)
  have ga1 := getD_nums a (i.val + 1) (by simp; omega)
  have ga2 := getD_nums a (i.val + 2) (by simp; omega)
  have ga3 := getD_nums a (i.val + 3) (by simp; omega)
  have gb0 := getD_nums b j.val (by simp; omega)
  have gb1 := getD_nums b (j.val + 1) (by simp; omega)
  have gb2 := getD_nums b (j.val + 2) (by simp; omega)
  have gb3 := getD_nums b (j.val + 3) (by simp; omega)
  unfold same_at
  step*
  all_goals
    simp only [ga0, ga1, ga2, ga3, gb0, gb1, gb2, gb3]
    subst_vars
    simp_all [UScalar.eq_equiv]

@[step] theorem words_spec (o : Array Std.U64 64#usize) («at» : Std.Usize) (hat : «at».val + 3 < 64) :
    words o «at» ⦃ r => Spec.nums r = (Spec.seg (Spec.nums o) «at».val).map Spec.canon ⦄ := by
  have ga0 := getD_nums o «at».val (by simp; omega)
  have ga1 := getD_nums o («at».val + 1) (by simp; omega)
  have ga2 := getD_nums o («at».val + 2) (by simp; omega)
  have ga3 := getD_nums o («at».val + 3) (by simp; omega)
  unfold words
  step*
  rw [seg_map_canon, ga0, ga1, ga2, ga3]
  subst_vars
  simp [Spec.nums, Array.from, i1_post, i4_post, i7_post, i10_post, i2_post, i5_post, i8_post]

theorem normalize_spec {F : Type} (inst : zk_fold_acc.Family F) (fam : F) (H : Spec.Hash) (hc : Spec.Computes inst fam H)
    (publics : Array Std.U64 64#usize) (acc_in vk root : Array Std.U64 4#usize) :
    zk_fold_acc.normalize inst fam publics acc_in vk root ⦃ o =>
      Spec.nums o = Spec.normalize H (Spec.nums publics) (Spec.nums acc_in) (Spec.nums vk) (Spec.nums root) ⦄ := by
  unfold zk_fold_acc.normalize
  step*
  obtain ⟨a, ha, han⟩ := step_eq inst fam H hc (Array.make 4#usize [i1, i3, i5, i7]) publics
  rw [ha]
  step*
  obtain ⟨a0, a1, a2, a3, hv⟩ := nums_four acc_in
  have hm : Spec.nums (Array.make 4#usize [i1, i3, i5, i7]) = (Spec.nums acc_in).map Spec.canon := by
    simp only [hv] at i_post i2_post i4_post i6_post
    simp [Spec.nums, hv, Array.make, i1_post, i3_post, i5_post, i7_post, i_post, i2_post, i4_post, i6_post]
  rw [o_post, han, hm]
  rfl

/-! ## Facts about the spec used by the theorems -/

theorem hashBytes_length (h : Array Std.U8 32#usize) : (Spec.hashBytes h).length = 32 := by
  rw [Spec.hashBytes, List.length_map]; exact h.property

theorem hashBytes_lt (h : Array Std.U8 32#usize) : ∀ x ∈ Spec.hashBytes h, x < 256 := by
  intro x hx
  simp only [Spec.hashBytes, List.mem_map] at hx
  obtain ⟨u, _, rfl⟩ := hx
  scalar_tac

theorem hashBytes_inj {a b : Array Std.U8 32#usize} (h : Spec.hashBytes a = Spec.hashBytes b) : a = b := by
  simp only [Spec.hashBytes] at h
  have hv : a.val = b.val := List.map_injective_iff.mpr (fun x y hxy => UScalar.eq_of_val_eq hxy) h
  exact Aeneas.Std.Array.ext _ _ hv

theorem windowBytes_ok (hs : Slice (Array Std.U8 32#usize)) :
    ∀ h ∈ Spec.windowBytes hs, h.length = 32 ∧ ∀ x ∈ h, x < 256 := by
  intro h hh
  simp only [Spec.windowBytes, List.mem_map] at hh
  obtain ⟨a, _, rfl⟩ := hh
  exact ⟨hashBytes_length a, hashBytes_lt a⟩

theorem windowBytes_inj {hs1 hs2 : Slice (Array Std.U8 32#usize)} (h : Spec.windowBytes hs1 = Spec.windowBytes hs2) : hs1.val = hs2.val := by
  simp only [Spec.windowBytes] at h
  exact List.map_injective_iff.mpr (fun x y hxy => hashBytes_inj hxy) h

theorem checkWindow_ok_iff (H : Spec.Hash) (o : List Nat) (hs : List (List Nat)) (vk root : List Nat) :
    Spec.checkWindow H o hs vk root = core.result.Result.Ok () ↔ Spec.Accepts H o hs vk root := by
  unfold Spec.checkWindow Spec.Accepts
  split_ifs <;> simp_all <;> first | omega | tauto

theorem slots_not_accepted (H : Spec.Hash) (h : List Nat) (hb : ∀ x ∈ h, x < 256) (hs : List (List Nat)) (vk root : List Nat) :
    ¬ Spec.Accepts H (Spec.slots h) hs vk root := by
  rintro ⟨_, _, _, _, _, hin, _⟩
  have h0 := congrArg (fun l => l.getD 0 0) hin
  simp only [getD_map_canon, getD_seg _ _ _ (show 0 < 4 by omega), Nat.add_zero] at h0
  have h1 : (Spec.slots h).getD 0 0 = Spec.le4 (Spec.leafBytes h) 0 := getD_slots h 0 (by omega)
  have h2 := le4_lt (leafBytes_lt hb) 0
  have h3 : (Spec.leafBytes h).getD 0 0 = 32 := rfl
  simp only [h1, Spec.acc0, List.getD_cons_zero] at h0
  simp only [Spec.le4, h3] at h0 h2
  simp only [Spec.canon, Spec.P] at h0
  omega

theorem windowOutputs_getD_zero (H : Spec.Hash) (hs : List (List Nat)) (vk root : List Nat) (o : List Nat)
    (h : Spec.windowOutputs H hs vk root = some o) : o.getD 0 0 = 0 := by
  unfold Spec.windowOutputs at h
  split at h
  · simp only [Option.some.injEq] at h
    subst h
    simp [Spec.outputs, Spec.acc0]
  · simp at h

/-! ## The theorems -/

theorem leaf_slots_spec (h : Array Std.U8 32#usize) :
    zk_fold_acc.leaf_slots h ⦃ r => Spec.nums r = Spec.slots (Spec.hashBytes h) ⦄ := leaf_slots_spec' h

theorem acc_injective (H : Spec.Hash) (hs1 hs2 : List (List Nat))
    (hb1 : ∀ h ∈ hs1, h.length = 32 ∧ ∀ x ∈ h, x < 256) (hb2 : ∀ h ∈ hs2, h.length = 32 ∧ ∀ x ∈ h, x < 256)
    (hcol : Spec.NoCollision H (Spec.stepInputs H hs1) (Spec.stepInputs H hs2))
    (hz : Spec.NoZeroPreimage H (Spec.stepInputs H hs1 ++ Spec.stepInputs H hs2))
    (heq : (Spec.acc H hs1).map Spec.canon = (Spec.acc H hs2).map Spec.canon) :
    hs1 = hs2 := acc_injective' H hs1 hs2 hb1 hb2 hcol hz heq

theorem accumulator_injective {F : Type} (inst : zk_fold_acc.Family F) (fam : F) (H : Spec.Hash) (hc : Spec.Computes inst fam H)
    (hs1 hs2 : Slice (Array Std.U8 32#usize))
    (hcol : Spec.NoCollision H (Spec.stepInputs H (Spec.windowBytes hs1)) (Spec.stepInputs H (Spec.windowBytes hs2)))
    (hz : Spec.NoZeroPreimage H (Spec.stepInputs H (Spec.windowBytes hs1) ++ Spec.stepInputs H (Spec.windowBytes hs2)))
    (heq : zk_fold_acc.accumulator inst fam hs1 = zk_fold_acc.accumulator inst fam hs2) :
    hs1.val = hs2.val := by
  obtain ⟨w1, h1, n1⟩ := accumulator_eq inst fam H hc hs1
  obtain ⟨w2, h2, n2⟩ := accumulator_eq inst fam H hc hs2
  rw [h1, h2] at heq
  have hw : w1 = w2 := by simpa using heq
  subst hw
  have heqn : (Spec.acc H (Spec.windowBytes hs1)).map Spec.canon = (Spec.acc H (Spec.windowBytes hs2)).map Spec.canon := by
    rw [← n1, ← n2]
  exact windowBytes_inj (acc_injective H _ _ (windowBytes_ok hs1) (windowBytes_ok hs2) hcol hz heqn)



/-! ## tail_is_zero, window_outputs, check_window -/

theorem drop_forall_iff (l : List Nat) (hl : l.length = 64) (f : Nat → Nat) :
    (∀ x ∈ l.drop 17, f x = 0) ↔ ∀ j, 17 ≤ j → j < 64 → f (l.getD j 0) = 0 := by
  constructor
  · intro h j hj1 hj2
    apply h
    rw [List.mem_iff_getElem?]
    exact ⟨j - 17, by simp [List.getElem?_drop, List.getD_eq_getElem?_getD, show 17 + (j - 17) = j by omega, List.getElem?_eq_getElem (show j < l.length by omega)]⟩
  · intro h x hx
    obtain ⟨k, hk⟩ := List.mem_iff_getElem?.mp hx
    simp only [List.getElem?_drop] at hk
    have hj : 17 + k < l.length := by
      by_contra hcon
      rw [List.getElem?_eq_none (by omega)] at hk
      exact absurd hk (by simp)
    have := h (17 + k) (by omega) (by omega)
    simpa [List.getD_eq_getElem?_getD, hk] using this

theorem tail_loop_spec (o : Array Std.U64 64#usize) (i : Std.Usize) (hi : 17 ≤ i.val ∧ i.val ≤ 64)
    (hI : ∀ j, 17 ≤ j → j < i.val → Spec.canon ((Spec.nums o).getD j 0) = 0) :
    tail_is_zero_loop o i ⦃ b => (b = true ↔ ∀ j, 17 ≤ j → j < 64 → Spec.canon ((Spec.nums o).getD j 0) = 0) ⦄ := by
  unfold tail_is_zero_loop
  apply loop.spec_decr_nat (fun i => 64 - i.val)
    (fun i => (17 ≤ i.val ∧ i.val ≤ 64) ∧ ∀ j, 17 ≤ j → j < i.val → Spec.canon ((Spec.nums o).getD j 0) = 0)
  · intro i ⟨⟨h1, h2⟩, hI⟩
    try dsimp only at h1 h2 hI ⊢
    unfold tail_is_zero_loop.body
    split
    · rename_i hlt
      have hlt' : i.val < 64 := by scalar_tac
      have go := getD_nums o i.val (by simp; omega)
      step*
      all_goals first
        | (simp only [WP.spec_ok, Bool.false_eq_true, false_iff]
           intro hall
           have := hall i.val h1 hlt'
           rw [go] at this
           simp_all [UScalar.eq_equiv])
        | (refine ⟨by scalar_tac, by scalar_tac, ?_, by scalar_tac⟩
           intro j hj1 hj2
           by_cases hji : j = i.val
           · subst hji
             rw [go]
             simp_all [UScalar.eq_equiv]
           · exact hI j hj1 (by scalar_tac))
        | scalar_tac
    · rename_i hlt
      simp only [WP.spec_ok, true_iff]
      intro j hj1 hj2
      exact hI j hj1 (by scalar_tac)
  · exact ⟨hi, hI⟩

@[step] theorem tail_is_zero_spec (o : Array Std.U64 64#usize) :
    tail_is_zero o ⦃ b => (b = true ↔ ∀ x ∈ (Spec.nums o).drop 17, Spec.canon x = 0) ⦄ := by
  unfold tail_is_zero
  have ho : (Spec.nums o).length = 64 := by simpa using nums_length o
  refine WP.spec_mono (tail_loop_spec o 17#usize (by simp) (by intro j h1 h2; simp at h2; omega)) ?_
  intro b hb
  exact hb.trans (drop_forall_iff _ ho _).symm

theorem nums_ACC_0 : Spec.nums ACC_0 = Spec.acc0 := by
  simp [ACC_0, Spec.nums, Spec.acc0, global_simps]

theorem window_outputs_spec {F : Type} (inst : zk_fold_acc.Family F) (fam : F) (H : Spec.Hash) (hc : Spec.Computes inst fam H)
    (hs : Slice (Array Std.U8 32#usize)) (vk root : Array Std.U64 4#usize) :
    zk_fold_acc.window_outputs inst fam hs vk root ⦃ r =>
      r.map Spec.nums = Spec.windowOutputs H (Spec.windowBytes hs) (Spec.nums vk) (Spec.nums root) ⦄ := by
  have hmin := MIN_LEAVES_val
  have hlen := Slice.len_val hs
  have hwl : (Spec.windowBytes hs).length = hs.val.length := by simp [Spec.windowBytes]
  obtain ⟨acc, hacc, haccn⟩ := accumulator_eq inst fam H hc hs
  unfold zk_fold_acc.window_outputs
  rw [hacc]
  simp only [lift]
  step*
  all_goals
    simp_all [Spec.windowOutputs, cast_val, nums_ACC_0, hwl, Slice.length]

theorem acc0_canon : Spec.acc0.map Spec.canon = Spec.acc0 := by simp [Spec.acc0, Spec.canon]

theorem check_window_spec {F : Type} (inst : zk_fold_acc.Family F) (fam : F) (H : Spec.Hash) (hc : Spec.Computes inst fam H)
    (o : Array Std.U64 64#usize) (hs : Slice (Array Std.U8 32#usize)) (vk root : Array Std.U64 4#usize) :
    zk_fold_acc.check_window inst fam o hs vk root ⦃ r =>
      r = Spec.checkWindow H (Spec.nums o) (Spec.windowBytes hs) (Spec.nums vk) (Spec.nums root) ⦄ := by
  have hmin := MIN_LEAVES_val
  have hlen := Slice.len_val hs
  have hwl : (Spec.windowBytes hs).length = hs.val.length := by simp [Spec.windowBytes]
  have g8 := getD_nums o 8 (by simp)
  have hvk := nums_length vk
  have hroot := nums_length root
  simp only [show (4#usize).val = 4 from rfl] at hvk hroot
  obtain ⟨acc, hacc, haccn⟩ := accumulator_eq inst fam H hc hs
  unfold zk_fold_acc.check_window
  rw [hacc]
  by_cases hn : 2 ≤ hs.val.length
  · have hn1 : ¬ hs.val.length ≤ 1 := by omega
    step*
    all_goals
      simp_all [Spec.checkWindow, cast_val, nums_ACC_0, hwl, Slice.length, UScalar.eq_equiv, acc0_canon]
  · have hn1 : hs.val.length ≤ 1 := by omega
    step*
    all_goals
      simp_all [Spec.checkWindow, cast_val, nums_ACC_0, hwl, Slice.length, UScalar.eq_equiv, acc0_canon]

theorem check_window_accepts {F : Type} (inst : zk_fold_acc.Family F) (fam : F) (H : Spec.Hash) (hc : Spec.Computes inst fam H)
    (o : Array Std.U64 64#usize) (hs : Slice (Array Std.U8 32#usize)) (vk root : Array Std.U64 4#usize) :
    zk_fold_acc.check_window inst fam o hs vk root ⦃ r =>
      (r = core.result.Result.Ok () ↔ Spec.Accepts H (Spec.nums o) (Spec.windowBytes hs) (Spec.nums vk) (Spec.nums root)) ⦄ := by
  refine WP.spec_mono (check_window_spec inst fam H hc o hs vk root) ?_
  intro r hr
  rw [hr]
  exact checkWindow_ok_iff _ _ _ _ _

/-! ## `aggregate` -/

theorem aggregate_spec (a b : Array Std.U64 64#usize) :
    zk_fold_acc.aggregate a b ⦃ r => Spec.mapNums r = Spec.aggregate (Spec.nums a) (Spec.nums b) ⦄ := by
  have g8a := getD_nums a 8 (by simp)
  have g8b := getD_nums b 8 (by simp)
  unfold zk_fold_acc.aggregate
  have h1 := same_at_spec a 4#usize b 0#usize (by simp) (by simp)
  have h2 := same_at_spec a 9#usize b 9#usize (by simp) (by simp)
  have h3 := same_at_spec a 13#usize b 13#usize (by simp) (by simp)
  step*
  all_goals
    simp_all [Spec.aggregate, Spec.mapNums]

theorem aggregate_ok_iff (a b : List Nat) : (∃ o, Spec.aggregate a b = core.result.Result.Ok o) ↔ Spec.Joins a b := by
  unfold Spec.aggregate Spec.Joins
  split_ifs with h1 h2 <;> simp_all <;> first | tauto | omega

theorem aggregate_accepts (a b : Array Std.U64 64#usize) :
    zk_fold_acc.aggregate a b ⦃ r => ((∃ o, r = core.result.Result.Ok o) ↔ Spec.Joins (Spec.nums a) (Spec.nums b)) ⦄ := by
  refine WP.spec_mono (aggregate_spec a b) ?_
  intro r hr
  rw [← aggregate_ok_iff]
  constructor
  · rintro ⟨o, rfl⟩
    exact ⟨_, hr.symm⟩
  · rintro ⟨o', ho⟩
    cases r with
    | Ok o => exact ⟨o, rfl⟩
    | Err e =>
      simp only [Spec.mapNums] at hr
      rw [← hr] at ho
      cases ho

theorem aggregate_count (a b : Array Std.U64 64#usize) :
    zk_fold_acc.aggregate a b ⦃ r => ∀ o, r = core.result.Result.Ok o →
      (Spec.nums o).getD 8 0 = (Spec.canon ((Spec.nums a).getD 8 0) + Spec.canon ((Spec.nums b).getD 8 0)) % Spec.P ∧
      (Spec.canon ((Spec.nums a).getD 8 0) + Spec.canon ((Spec.nums b).getD 8 0) < Spec.P →
        (Spec.nums o).getD 8 0 = Spec.canon ((Spec.nums a).getD 8 0) + Spec.canon ((Spec.nums b).getD 8 0)) ⦄ := by
  refine WP.spec_mono (aggregate_spec a b) ?_
  intro r hr o hro
  subst hro
  simp only [Spec.mapNums] at hr
  by_cases h1 : (Spec.seg (Spec.nums a) 4).map Spec.canon ≠ (Spec.seg (Spec.nums b) 0).map Spec.canon
  · rw [Spec.aggregate, if_pos h1] at hr
    simp at hr
  · by_cases h2 : (Spec.seg (Spec.nums a) 9).map Spec.canon ≠ (Spec.seg (Spec.nums b) 9).map Spec.canon ∨
        (Spec.seg (Spec.nums a) 13).map Spec.canon ≠ (Spec.seg (Spec.nums b) 13).map Spec.canon
    · rw [Spec.aggregate, if_neg h1, if_pos h2] at hr
      simp at hr
    · rw [Spec.aggregate, if_neg h1, if_neg h2] at hr
      simp only [core.result.Result.Ok.injEq] at hr
      have hlen : ∀ i, (((Spec.seg (Spec.nums a) i)).map Spec.canon).length = 4 := by intro i; simp [seg_length]
      have h8 : (Spec.nums o).getD 8 0 = (Spec.canon ((Spec.nums a).getD 8 0) + Spec.canon ((Spec.nums b).getD 8 0)) % Spec.P := by
        rw [hr, outputs_getD _ (by simp [seg_length]) (by simp [seg_length]) (by simp [seg_length]) (by simp [seg_length]) 8 (by omega)]
        simp
      refine ⟨h8, fun hlt => ?_⟩
      rw [h8]
      exact Nat.mod_eq_of_lt hlt

theorem leaf_not_fold {F : Type} (inst : zk_fold_acc.Family F) (fam : F) (H : Spec.Hash) (hc : Spec.Computes inst fam H)
    (h : Array Std.U8 32#usize) (s : Array Std.U64 64#usize) (hl : zk_fold_acc.leaf_slots h = ok s)
    (hs : Slice (Array Std.U8 32#usize)) (vk root : Array Std.U64 4#usize) :
    zk_fold_acc.check_window inst fam s hs vk root ⦃ r => r ≠ core.result.Result.Ok () ⦄ := by
  have h2 := leaf_slots_spec h
  rw [hl] at h2
  simp only [WP.spec_ok] at h2
  refine WP.spec_mono (check_window_accepts inst fam H hc s hs vk root) ?_
  intro r hr hok
  have := hr.mp hok
  rw [h2] at this
  exact slots_not_accepted H _ (hashBytes_lt h) _ _ _ this

theorem fold_not_leaf {F : Type} (inst : zk_fold_acc.Family F) (fam : F) (H : Spec.Hash) (hc : Spec.Computes inst fam H)
    (hs : Slice (Array Std.U8 32#usize)) (vk root : Array Std.U64 4#usize) (o : Array Std.U64 64#usize)
    (hw : zk_fold_acc.window_outputs inst fam hs vk root = ok (some o))
    (h : Array Std.U8 32#usize) (s : Array Std.U64 64#usize) (hl : zk_fold_acc.leaf_slots h = ok s) :
    o ≠ s := by
  intro heq
  subst heq
  have h1 := window_outputs_spec inst fam H hc hs vk root
  rw [hw] at h1
  simp only [WP.spec_ok, Option.map_some] at h1
  have h2 := leaf_slots_spec h
  rw [hl] at h2
  simp only [WP.spec_ok] at h2
  have z := windowOutputs_getD_zero H _ _ _ _ h1.symm
  have h3 := h2 ▸ z
  have h4 : (Spec.slots (Spec.hashBytes h)).getD 0 0 = Spec.le4 (Spec.leafBytes (Spec.hashBytes h)) 0 := getD_slots _ 0 (by omega)
  have h5 : (Spec.leafBytes (Spec.hashBytes h)).getD 0 0 = 32 := rfl
  rw [h4] at h3
  simp only [Spec.le4, h5] at h3
  omega

end zk_fold_acc.Proof
