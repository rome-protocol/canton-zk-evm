-- Needs no review: what is proven is stated in Challenge.lean, which is pinned. `lake comparator` (formal/comparator.json) builds this file
-- only in its sandbox, and accepts it only if each of the thirteen theorems named there has exactly the statement it has in Challenge.lean
-- (as a kernel term), rests on no axiom but propext, Classical.choice and Quot.sound, and passes the kernel, and `mapNat` below is the one
-- defined there (formal/README.md, "How the statements are checked"). Nothing declared here changes how Challenge.lean reads.
import OstiaSelect.Spec
open Aeneas Aeneas.Std Result ControlFlow
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace ostia_select.Proof
open ostia_select

/-! ## The small functions: each returns, and returns what the spec says -/

theorem has_range_eq (k : select.Key) : select.Key.has_range k = ok (Spec.hasRange k) := by
  unfold select.Key.has_range Spec.hasRange
  by_cases h : k.first_block.val = 0
  · have h' : k.first_block = 0#u64 := by apply UScalar.eq_of_val_eq; simpa using h
    simp [h', core.option.Option.is_some]
  · have h' : ¬ k.first_block = 0#u64 := fun e => h (by simp [e])
    simp [h, h']

theorem is_leaf_eq (k : select.Key) : select.Key.is_leaf k = ok (Spec.isLeaf k) := by
  unfold select.Key.is_leaf Spec.isLeaf Spec.isFold
  cases k.kind <;> simp

theorem covers_eq (k : select.Key) (n : Std.U64) : select.Key.covers k n = ok (Spec.covers k n.val) := by
  unfold select.Key.covers Spec.covers
  rcases k.until_block with _ | u <;> simp [UScalar.le_equiv, UScalar.lt_equiv] <;> grind

theorem in_class_eq (k : select.Key) (c : select.Class) : select.in_class k c = ok (Spec.inClass k c) := by
  unfold select.in_class Spec.inClass
  cases k.kind <;> cases c <;> simp

theorem before_end_eq (f : Std.U64) (u : Option Std.U64) : select.before_end f u = ok (Spec.beforeEnd f.val u) := by
  unfold select.before_end Spec.beforeEnd
  cases u <;> simp [UScalar.lt_equiv]

theorem ends_within_eq (f s : Option Std.U64) : select.ends_within f s = ok (Spec.endsWithin f s) := by
  unfold select.ends_within Spec.endsWithin
  cases s <;> cases f <;> simp [UScalar.le_equiv]

@[step] theorem has_range_spec (k : select.Key) : select.Key.has_range k ⦃ b => b = Spec.hasRange k ⦄ := by
  rw [has_range_eq]; simp [WP.spec_ok]
@[step] theorem is_leaf_spec (k : select.Key) : select.Key.is_leaf k ⦃ b => b = Spec.isLeaf k ⦄ := by
  rw [is_leaf_eq]; simp [WP.spec_ok]
@[step] theorem covers_spec (k : select.Key) (n : Std.U64) : select.Key.covers k n ⦃ b => b = Spec.covers k n.val ⦄ := by
  rw [covers_eq]; simp [WP.spec_ok]
@[step] theorem in_class_spec (k : select.Key) (c : select.Class) : select.in_class k c ⦃ b => b = Spec.inClass k c ⦄ := by
  rw [in_class_eq]; simp [WP.spec_ok]
@[step] theorem before_end_spec (f : Std.U64) (u : Option Std.U64) :
    select.before_end f u ⦃ b => b = Spec.beforeEnd f.val u ⦄ := by
  rw [before_end_eq]; simp [WP.spec_ok]
@[step] theorem ends_within_spec (f s : Option Std.U64) : select.ends_within f s ⦃ b => b = Spec.endsWithin f s ⦄ := by
  rw [ends_within_eq]; simp [WP.spec_ok]

/-! ## A loop that counts up to the first place that fits -/

/-- A loop whose body stops at index `i` when `i` is the end of the list or the element at `i` fits `P`, and goes on to `i + 1`
    when it does not, ends at the first place that fits: `List.findIdx`. -/
theorem loop_findIdx {α : Type} (l : List α) (P : α → Bool)
    (body : Std.Usize → Result (ControlFlow Std.Usize Std.Usize))
    (hb : ∀ i : Std.Usize, i.val ≤ l.length →
      body i ⦃ r => match r with
        | .done y => y = i ∧ (l.length ≤ i.val ∨ ∃ x, l[i.val]? = some x ∧ P x = true)
        | .cont i' => i.val < l.length ∧ (∃ x, l[i.val]? = some x ∧ P x = false) ∧ i'.val = i.val + 1 ⦄) :
    loop body 0#usize ⦃ r => r.val = l.findIdx P ⦄ := by
  apply loop.spec_decr_nat (fun x => l.length - x.val) (fun x => x.val ≤ l.findIdx P)
  · intro x hx
    have hle : x.val ≤ l.length := le_trans hx List.findIdx_le_length
    refine WP.spec_mono (hb x hle) ?_
    intro r hr
    cases r with
    | done y =>
      obtain ⟨rfl, h⟩ := hr
      rcases h with h | ⟨a, ha, hP⟩
      · have := List.findIdx_le_length (p := P) (xs := l)
        simp only
        omega
      · obtain ⟨hlt, rfl⟩ := List.getElem?_eq_some_iff.mp ha
        simp only
        symm
        rw [List.findIdx_eq hlt]
        refine ⟨hP, fun j hj => List.not_of_lt_findIdx (by omega)⟩
    | cont y =>
      obtain ⟨hlt, ⟨a, ha, hP⟩, hy⟩ := hr
      obtain ⟨hlt', rfl⟩ := List.getElem?_eq_some_iff.mp ha
      simp only
      refine ⟨?_, by omega⟩
      by_contra hcon
      have heq : l.findIdx P = x.val := by omega
      rw [List.findIdx_eq hlt'] at heq
      simp [hP] at heq
  · simp

/-! ## Equal arrays and kinds -/

theorem zip_findIdx_iff {α : Type} [DecidableEq α] (a b : List α) (h : a.length = b.length) :
    (a.zip b).findIdx (fun p => decide (p.1 ≠ p.2)) = (a.zip b).length ↔ a = b := by
  rw [List.findIdx_eq_length]
  constructor
  · intro H
    apply List.ext_getElem h
    intro i h1 h2
    have := H (a[i], b[i]) (by
      rw [List.mem_iff_getElem]
      exact ⟨i, by simp [List.length_zip]; omega, by simp⟩)
    simpa using this
  · rintro rfl x hx
    obtain ⟨j, hj, rfl⟩ := List.mem_iff_getElem.mp hx
    simp

@[step] theorem same32_spec (a b : Array Std.U8 32#usize) :
    select.same32 a b ⦃ r => r = decide (a.val = b.val) ⦄ := by
  have hla : a.val.length = 32 := by simp
  have hlb : b.val.length = 32 := by simp
  have hl : (a.val.zip b.val).length = 32 := by simp [List.length_zip, hla, hlb]
  unfold select.same32 select.same32_loop
  have h := loop_findIdx (a.val.zip b.val) (fun p => decide (p.1 ≠ p.2))
      (fun i1 => select.same32_loop.body a b i1) ?_
  · refine WP.spec_bind h ?_
    intro i hi
    have := zip_findIdx_iff a.val b.val (by omega)
    simp only [WP.spec_ok]
    rw [hl] at this
    have e : i = 32#usize ↔ a.val = b.val := by
      rw [UScalar.eq_equiv, hi, show (32#usize).val = 32 by simp]
      exact this
    exact decide_eq_decide.mpr e
  · intro i hi
    unfold select.same32_loop.body
    by_cases hlt : i.val < 32
    · simp [UScalar.lt_equiv, hlt]
      step*
    · simp [UScalar.lt_equiv, hlt]
      omega

@[step] theorem same_kind_spec (a b : select.Key) :
    select.same_kind a.kind b.kind ⦃ r => r = Spec.sameKind a b ⦄ := by
  unfold select.same_kind Spec.sameKind Spec.isPlonk Spec.isStark Spec.isFold Spec.foldRoot
  cases ha : a.kind <;> cases hb : b.kind <;> simp
  exact same32_spec _ _

@[step] theorem carries_spec (k : select.Key) (c : select.Class) (vk root : Array Std.U8 32#usize) :
    select.carries k c vk root ⦃ r => r = (Spec.inClass k c && Spec.carries k vk.val root.val) ⦄ := by
  unfold select.carries
  step*
  all_goals simp_all [Spec.carries]

@[step] theorem takes_fold_spec (k : select.Key) (fr vk root : Array Std.U8 32#usize) :
    select.takes_fold k fr vk root ⦃ r => r = Spec.takesFold k fr.val vk.val root.val ⦄ := by
  unfold select.takes_fold Spec.takesFold Spec.isFold Spec.foldRoot Spec.carries
  cases hk : k.kind <;> simp
  step*
  all_goals simp_all

/-! ## Which key a proof is accepted under -/

@[step] theorem covered_by_spec (keys : Slice select.Key) (c : select.Class) (n : Std.U64) :
    select.covered_by keys c n ⦃ b => b = Spec.coveredBy keys.val c n.val ⦄ := by
  unfold select.covered_by select.covered_by_loop
  have h := loop_findIdx keys.val (fun k => Spec.inClass k c && Spec.covers k n.val)
      (fun i1 => select.covered_by_loop.body keys c n i1) ?_
  · refine WP.spec_bind h ?_
    intro r hr
    simp only [WP.spec_ok]
    simp [Slice.len, hr, Spec.coveredBy]
    rw [Bool.eq_iff_iff]
    simp [List.any_eq_true]
  · intro i hi
    unfold select.covered_by_loop.body
    by_cases hlt : i.val < keys.val.length
    · simp [Slice.len, hlt]
      step*
      done
    · simp [Slice.len, hlt]
      omega

@[step] theorem pinned_spec (keys : Slice select.Key) (c : select.Class) (vk root : Array Std.U8 32#usize) :
    select.pinned keys c vk root ⦃ r => r.map (·.val) = Spec.pinned keys.val c vk.val root.val ⦄ := by
  unfold select.pinned select.pinned_loop
  have h := loop_findIdx keys.val (fun k => Spec.inClass k c && Spec.carries k vk.val root.val)
      (fun i1 => select.pinned_loop.body keys c vk root i1) ?_
  · refine WP.spec_bind h ?_
    intro r hr
    simp [Slice.len, hr, Spec.pinned]
    split
    · rename_i hex
      have := List.findIdx?_eq_some_of_exists (xs := keys.val)
        (p := fun k => Spec.inClass k c && Spec.carries k vk.val root.val)
        (by obtain ⟨x, hx, h1, h2⟩ := hex; exact ⟨x, hx, by simp [h1, h2]⟩)
      simp [WP.spec_ok, this, hr]
    · rename_i hex
      have : keys.val.findIdx? (fun k => Spec.inClass k c && Spec.carries k vk.val root.val) = none :=
        List.findIdx?_eq_none_iff.mpr (by intro x hx; simp; intro h1; by_contra h2; exact hex ⟨x, hx, h1, by simpa using h2⟩)
      simp [WP.spec_ok, this]
  · intro i hi
    unfold select.pinned_loop.body
    by_cases hlt : i.val < keys.val.length
    · simp [Slice.len, hlt]
      step*
      done
    · simp [Slice.len, hlt]
      omega

/-- The code's `Result<usize, _>` with the place as a natural number. -/
def mapNat : core.result.Result Std.Usize select.FoldRefusal → core.result.Result Nat select.FoldRefusal
  | .Ok i => .Ok i.val
  | .Err e => .Err e

theorem select_fold_spec (keys : Slice select.Key) (fr vk root : Array Std.U8 32#usize) (first last : Std.U64) :
    select.select_fold keys fr vk root first last ⦃ r =>
      mapNat r = Spec.selectFold keys.val fr.val vk.val root.val first.val last.val ⦄ := by
  unfold select.select_fold select.select_fold_loop
  have h := loop_findIdx keys.val (fun k => Spec.takesFold k fr.val vk.val root.val && Spec.covers k first.val)
      (fun i1 => select.select_fold_loop.body keys fr vk root first i1) ?_
  · refine WP.spec_bind h ?_
    intro i hi
    unfold Spec.selectFold
    by_cases hlt : i.val < keys.val.length
    · have hsome : keys.val.findIdx? (fun k => Spec.takesFold k fr.val vk.val root.val && Spec.covers k first.val) = some i.val := by
        rw [List.findIdx?_eq_some_iff_findIdx_eq]
        exact ⟨hlt, hi.symm⟩
      simp [Slice.len, hlt]
      step*
      all_goals (clear h hi; simp_all [mapNat, List.getElem?_eq_getElem hlt])
    · have hnone : keys.val.findIdx? (fun k => Spec.takesFold k fr.val vk.val root.val && Spec.covers k first.val) = none := by
        rw [List.findIdx?_eq_none_iff_findIdx_eq]
        have := List.findIdx_le_length (p := fun k => Spec.takesFold k fr.val vk.val root.val && Spec.covers k first.val) (xs := keys.val)
        omega
      have hge : keys.val.length ≤ i.val := by omega
      simp [Slice.len, hge, hnone, mapNat]
  · intro i hi
    unfold select.select_fold_loop.body
    by_cases hlt : i.val < keys.val.length
    · simp [Slice.len, hlt]
      step*
      done
    · simp [Slice.len, hlt]
      omega

theorem range_check_spec (keys : Slice select.Key) (key : select.Key) (other : select.Class) (n : Std.U64) :
    select.range_check keys key other n ⦃ r => r = Spec.rangeCheck keys.val key other n.val ⦄ := by
  unfold select.range_check Spec.rangeCheck
  step*
  all_goals simp_all

/-! ## What a proof's first public value makes of it -/

@[step] theorem first_is_spec (first : Option Std.U64) (v : Std.U64) :
    select.first_is first v ⦃ b => b = Spec.firstIs first v.val ⦄ := by
  unfold select.first_is Spec.firstIs
  cases first with
  | none => simp
  | some f => by_cases h : f.val = v.val <;> simp [UScalar.eq_equiv, h]

theorem leaf_gate_spec (compressed familyOk : Bool) (first : Option Std.U64) (flag : Std.U64) :
    select.leaf_gate compressed familyOk first flag ⦃ r => r = Spec.leafGate compressed familyOk first flag.val ⦄ := by
  unfold select.leaf_gate Spec.leafGate
  cases compressed <;> cases familyOk <;> simp
  all_goals step*
  all_goals simp_all

theorem fold_gate_spec (compressed familyOk : Bool) (first : Option Std.U64) (flag : Std.U64) :
    select.fold_gate compressed familyOk first flag ⦃ r => r = Spec.foldGate compressed familyOk first flag.val ⦄ := by
  unfold select.fold_gate Spec.foldGate
  cases compressed <;> cases familyOk <;> simp
  all_goals step*
  all_goals simp_all

/-! ## The key list -/

/-- The places of a list, to loop over. -/
theorem range_getElem? (n i : Nat) (h : i < n) : (List.range n)[i]? = some i := by simp [h]

/-- Entry `j` is wrong by itself or against an earlier entry (first part of `check_keys`). -/
def entryBad (ks : List select.Key) (j : Nat) : Bool :=
  match ks[j]? with
  | none => false
  | some k => (!Spec.isPlonk k && !Spec.isV140 k) || (ks.take j).any fun o => Spec.sameEntry o k

@[step] theorem has_earlier_twin_spec (keys : Slice select.Key) (i : Std.Usize) (hi : i.val < keys.val.length) :
    select.has_earlier_twin keys i ⦃ b => b = (keys.val.take i.val).any fun o => Spec.sameEntry o keys.val[i.val] ⦄ := by
  unfold select.has_earlier_twin select.has_earlier_twin_loop
  have hl : (keys.val.take i.val).length = i.val := by simp; omega
  have h := loop_findIdx (keys.val.take i.val) (fun o => Spec.sameEntry o keys.val[i.val])
      (fun i1 => select.has_earlier_twin_loop.body keys i i1) ?_
  · refine WP.spec_bind h ?_
    intro r hr
    simp only [WP.spec_ok]
    rw [Bool.eq_iff_iff]
    have := List.findIdx_lt_length (p := fun o => Spec.sameEntry o keys.val[i.val]) (xs := keys.val.take i.val)
    rw [hl] at this
    simp only [decide_eq_true_eq, UScalar.lt_equiv, hr, List.any_eq_true]
    simpa using this
  · intro j hj
    unfold select.has_earlier_twin_loop.body
    by_cases hlt : j.val < i.val
    · simp [hlt, UScalar.lt_equiv]
      step*
      all_goals (have hjl : j.val < keys.val.length := by omega
                 simp_all [Spec.sameEntry, List.getElem?_eq_getElem hjl])
    · simp [hlt, UScalar.lt_equiv]
      omega

@[step] theorem entry_error_spec (keys : Slice select.Key) (i : Std.Usize) (hi : i.val < keys.val.length) :
    select.entry_error keys i ⦃ o => o.isSome = entryBad keys.val i.val ⦄ := by
  unfold select.entry_error entryBad
  step*
  cases hkind : (keys.val[i.val]).kind <;> cases hrel : (keys.val[i.val]).release <;>
    simp [k_post, hkind, hrel, Spec.isPlonk, Spec.isV140, List.getElem?_eq_getElem hi]
  all_goals (try step with has_earlier_twin_spec)
  all_goals first
    | (split <;> simp_all [List.any_eq_true])
    | simp_all [Spec.isPlonk, Spec.isV140, List.getElem?_eq_getElem hi]

@[step] theorem check_entries_spec (keys : Slice select.Key) :
    select.check_entries keys ⦃ r => r = core.result.Result.Ok () ↔ ∀ j, j < keys.val.length → entryBad keys.val j = false ⦄ := by
  unfold select.check_entries select.check_entries_loop
  have h := loop_findIdx (List.range keys.val.length) (fun j => entryBad keys.val j)
      (fun i1 => select.check_entries_loop.body keys i1) ?_
  · refine WP.spec_bind h ?_
    intro i hi
    have hle := List.findIdx_le_length (p := fun j => entryBad keys.val j) (xs := List.range keys.val.length)
    simp only [List.length_range] at hle
    by_cases hlt : i.val < keys.val.length
    · have hw : List.findIdx (fun j => entryBad keys.val j) (List.range keys.val.length) < (List.range keys.val.length).length := by
        simp; omega
      have hb := List.findIdx_getElem (w := hw)
      simp [List.getElem_range, ← hi] at hb
      simp [Slice.len, hlt]
      step with entry_error_spec as ⟨o, ho⟩
      cases o with
      | none => simp [hb] at ho
      | some e =>
        simp only [WP.spec_ok]
        simp
        exact ⟨i.val, hlt, hb⟩
    · have hge : keys.val.length ≤ i.val := by omega
      have heq : List.findIdx (fun j => entryBad keys.val j) (List.range keys.val.length) = (List.range keys.val.length).length := by
        simp; omega
      have hall := List.findIdx_eq_length.mp heq
      simp [Slice.len, hlt, WP.spec_ok]
      intro j hj
      exact hall j (by simpa using hj)
  · intro i hi
    unfold select.check_entries_loop.body
    by_cases hlt : i.val < keys.val.length
    · simp [Slice.len, hlt]
      step with entry_error_spec as ⟨o, ho⟩
      cases o with
      | none =>
        simp [range_getElem? _ _ hlt, ← ho]
        step*
      | some e => simp [range_getElem? _ _ hlt, ← ho]
    · simp [Slice.len, hlt]
      omega

theorem in_class_plonk (k : select.Key) : Spec.inClass k .Plonk = Spec.isPlonk k := by
  unfold Spec.inClass Spec.isPlonk; cases k.kind <;> simp
theorem in_class_stark (k : select.Key) : Spec.inClass k .Stark = Spec.isStark k := by
  unfold Spec.inClass Spec.isStark; cases k.kind <;> simp
theorem in_class_fold (k : select.Key) : Spec.inClass k .Fold = Spec.isFold k := by
  unfold Spec.inClass Spec.isFold; cases k.kind <;> simp

@[step] theorem any_in_class_spec (keys : Slice select.Key) (c : select.Class) :
    select.any_in_class keys c ⦃ b => b = keys.val.any fun k => Spec.inClass k c ⦄ := by
  unfold select.any_in_class select.any_in_class_loop
  have h := loop_findIdx keys.val (fun k => Spec.inClass k c)
      (fun i1 => select.any_in_class_loop.body keys c i1) ?_
  · refine WP.spec_bind h ?_
    intro r hr
    simp only [WP.spec_ok]
    simp [Slice.len, hr]
    rw [Bool.eq_iff_iff]
    simp [List.any_eq_true]
  · intro i hi
    unfold select.any_in_class_loop.body
    by_cases hlt : i.val < keys.val.length
    · simp [Slice.len, hlt]
      step*
    · simp [Slice.len, hlt]
      omega

@[step] theorem first_unranged_spec (keys : Slice select.Key) :
    select.first_unranged keys ⦃ r => r.val = keys.val.findIdx fun k => !Spec.hasRange k ⦄ := by
  unfold select.first_unranged select.first_unranged_loop
  apply loop_findIdx keys.val (fun k => !Spec.hasRange k)
      (fun i1 => select.first_unranged_loop.body keys i1)
  intro i hi
  unfold select.first_unranged_loop.body
  by_cases hlt : i.val < keys.val.length
  · simp [Slice.len, hlt]
    step*
  · simp [Slice.len, hlt]
    omega

@[step] theorem check_ranges_spec (keys : Slice select.Key) :
    select.check_ranges keys ⦃ r => r = core.result.Result.Ok () ↔ Spec.RangesOk keys.val ⦄ := by
  unfold select.check_ranges Spec.RangesOk Spec.Mixed
  have hfi : ∀ (i : Std.Usize), i.val = keys.val.findIdx (fun k => !Spec.hasRange k) →
      (i.val < keys.val.length ↔ ∃ k ∈ keys.val, Spec.hasRange k = false) := by
    intro i hi; rw [hi, List.findIdx_lt_length]; simp
  step*
  all_goals simp_all [in_class_fold, in_class_plonk, in_class_stark, List.any_eq_true, Slice.len, UScalar.lt_equiv]
  rename_i hnm
  intro hmix
  exfalso
  rcases hmix with ⟨k, hk, hf⟩ | ⟨⟨p, hp, hpp⟩, ⟨q, hq, hqq⟩⟩
  · have := hnm.1 k hk; simp_all
  · have := hnm.2 p hp hpp q hq; simp_all

@[step] theorem overlap_spec (a b : select.Key) : select.overlap a b ⦃ r => r = Spec.overlap a b ⦄ := by
  unfold select.overlap Spec.overlap
  step*

@[step] theorem any_ranged_in_group_spec (keys : Slice select.Key) (leaf : Bool) :
    select.any_ranged_in_group keys leaf ⦃ b => b = keys.val.any fun k => Spec.isLeaf k == leaf && Spec.hasRange k ⦄ := by
  unfold select.any_ranged_in_group select.any_ranged_in_group_loop
  have h := loop_findIdx keys.val (fun k => Spec.isLeaf k == leaf && Spec.hasRange k)
      (fun i1 => select.any_ranged_in_group_loop.body keys leaf i1) ?_
  · refine WP.spec_bind h ?_
    intro r hr
    simp only [WP.spec_ok]
    simp [Slice.len, hr]
    rw [Bool.eq_iff_iff]
    simp [List.any_eq_true]
  · intro i hi
    unfold select.any_ranged_in_group_loop.body
    by_cases hlt : i.val < keys.val.length
    · simp [Slice.len, hlt]
      step*
    · simp [Slice.len, hlt]
      omega

theorem pairwise_iff_take {α : Type} (R : α → α → Prop) (l : List α) :
    l.Pairwise R ↔ ∀ j (h : j < l.length), ∀ o ∈ l.take j, R o l[j] := by
  rw [List.pairwise_iff_getElem]
  constructor
  · intro H j hj o ho
    obtain ⟨i, hi, rfl⟩ := List.getElem_of_mem ho
    have hij : i < j := by simp [List.length_take] at hi; omega
    simpa using H i j (by omega) hj hij
  · intro H i j hi hj hij
    exact H j hj l[i] (by rw [List.mem_iff_getElem]; exact ⟨i, by simp [List.length_take]; omega, by simp⟩)

/-- Entry `j` is in the group and overlaps an earlier entry of the group. -/
def overlapBad (ks : List select.Key) (leaf : Bool) (j : Nat) : Bool :=
  match ks[j]? with
  | none => false
  | some k => Spec.isLeaf k == leaf && (ks.take j).any fun o => Spec.isLeaf o == Spec.isLeaf k && Spec.overlap o k

@[step] theorem first_overlap_before_spec (keys : Slice select.Key) (j : Std.Usize) (hj : j.val < keys.val.length) :
    select.first_overlap_before keys j ⦃ r => r.val = (keys.val.take j.val).findIdx
      fun o => Spec.isLeaf o == Spec.isLeaf keys.val[j.val] && Spec.overlap o keys.val[j.val] ⦄ := by
  unfold select.first_overlap_before select.first_overlap_before_loop
  have hl : (keys.val.take j.val).length = j.val := by simp; omega
  apply loop_findIdx (keys.val.take j.val) (fun o => Spec.isLeaf o == Spec.isLeaf keys.val[j.val] && Spec.overlap o keys.val[j.val])
      (fun i1 => select.first_overlap_before_loop.body keys j i1)
  intro i hi
  unfold select.first_overlap_before_loop.body
  by_cases hlt : i.val < j.val
  · simp [hlt, UScalar.lt_equiv]
    step*
    all_goals (have hil : i.val < keys.val.length := by omega
               simp_all [List.getElem?_eq_getElem hil])
  · simp [hlt, UScalar.lt_equiv]
    omega

theorem overlapBad_iff (ks : List select.Key) (leaf : Bool) (j : Nat) (hj : j < ks.length) :
    overlapBad ks leaf j = false ↔
      ∀ o ∈ ks.take j, (Spec.isLeaf o = leaf → Spec.isLeaf ks[j] = leaf → Spec.overlap o ks[j] = false) := by
  unfold overlapBad
  rw [List.getElem?_eq_getElem hj]
  by_cases hk : Spec.isLeaf ks[j] = leaf
  · simp [hk, List.any_eq_true]
  · simp [hk]

theorem overlapBad_eq (ks : List select.Key) (leaf : Bool) (j : Nat) (hj : j < ks.length) :
    overlapBad ks leaf j = (Spec.isLeaf ks[j] == leaf &&
      decide ((ks.take j).findIdx (fun o => Spec.isLeaf o == Spec.isLeaf ks[j] && Spec.overlap o ks[j]) < j)) := by
  unfold overlapBad
  rw [List.getElem?_eq_getElem hj]
  have hl : (ks.take j).length = j := by simp; omega
  have := List.findIdx_lt_length (p := fun o => Spec.isLeaf o == Spec.isLeaf ks[j] && Spec.overlap o ks[j]) (xs := ks.take j)
  rw [hl] at this
  have hany : ((ks.take j).any fun o => Spec.isLeaf o == Spec.isLeaf ks[j] && Spec.overlap o ks[j]) =
      decide ((ks.take j).findIdx (fun o => Spec.isLeaf o == Spec.isLeaf ks[j] && Spec.overlap o ks[j]) < j) := by
    rw [Bool.eq_iff_iff, List.any_eq_true, decide_eq_true_iff, this]
  dsimp only
  rw [hany]

/-- Where `List.findIdx` over the places `0 .. n` stops. -/
theorem findIdx_range (n : Nat) (P : Nat → Bool) (j : Nat) (hj : j = (List.range n).findIdx P) :
    (j < n → P j = true) ∧ (n ≤ j → ∀ x, x < n → P x = false) ∧ j ≤ n := by
  have hle := List.findIdx_le_length (p := P) (xs := List.range n)
  simp only [List.length_range] at hle
  refine ⟨fun hlt => ?_, fun hge x hx => ?_, by omega⟩
  · have hw : (List.range n).findIdx P < (List.range n).length := by simp; omega
    have hb := List.findIdx_getElem (w := hw)
    simp [List.getElem_range, ← hj] at hb
    exact hb
  · have heq : (List.range n).findIdx P = (List.range n).length := by simp; omega
    have hall := List.findIdx_eq_length.mp heq
    exact hall x (by simpa using hx)

@[step] theorem check_overlap_spec (keys : Slice select.Key) (leaf : Bool) :
    select.check_overlap keys leaf ⦃ r => r = core.result.Result.Ok () ↔ Spec.OverlapOk leaf keys.val ⦄ := by
  unfold select.check_overlap select.check_overlap_loop Spec.OverlapOk Spec.Ranged
  step with any_ranged_in_group_spec as ⟨b, hb⟩
  split
  · rename_i hr
    have hex : ∃ k ∈ keys.val, Spec.isLeaf k = leaf ∧ Spec.hasRange k = true := by
      have := hb ▸ hr
      simpa [List.any_eq_true] using this
    have hQ : (∀ k ∈ keys.val, Spec.isLeaf k = leaf → Spec.hasRange k = true →
        keys.val.Pairwise fun a b => Spec.isLeaf a = leaf → Spec.isLeaf b = leaf → Spec.overlap a b = false) ↔
        ∀ j, j < keys.val.length → overlapBad keys.val leaf j = false := by
      rw [pairwise_iff_take]
      constructor
      · intro H j hj
        obtain ⟨k, hk, h1, h2⟩ := hex
        rw [overlapBad_iff _ _ _ hj]
        exact H k hk h1 h2 j hj
      · intro H k hk h1 h2 j hj o ho h3 h4
        exact (overlapBad_iff _ _ _ hj).mp (H j hj) o ho h3 h4
    have h := loop_findIdx (List.range keys.val.length) (fun j => overlapBad keys.val leaf j)
        (fun j1 => select.check_overlap_loop.body keys leaf j1) ?_
    · refine WP.spec_bind h ?_
      intro j hj
      have hfr := findIdx_range _ _ _ hj
      refine WP.spec_mono (P₀ := fun r => r = core.result.Result.Ok () ↔
        ∀ x, x < keys.val.length → overlapBad keys.val leaf x = false) ?_ (fun r hr => hr.trans hQ.symm)
      by_cases hlt : j.val < keys.val.length
      · have hjlt : j < keys.len := by simpa [Slice.len, UScalar.lt_equiv] using hlt
        simp only [hjlt, if_true]
        step with first_overlap_before_spec as ⟨i1, hi1⟩
        simp
        exact ⟨j.val, hlt, by rw [hfr.1 hlt]⟩
      · have hjlt : ¬ j < keys.len := by simpa [Slice.len, UScalar.lt_equiv] using hlt
        simp only [hjlt, if_false, WP.spec_ok]
        simp
        intro x hx
        exact hfr.2.1 (by omega) x hx
    · intro j hj
      unfold select.check_overlap_loop.body
      by_cases hlt : j.val < keys.val.length
      · simp [Slice.len, hlt]
        step*
        all_goals (rw [overlapBad_eq _ _ _ hlt]; simp_all)
      · simp [Slice.len, hlt]
        omega
  · rename_i hr
    simp only [WP.spec_ok]
    simp only [true_iff]
    intro k hk h1 h2
    exact absurd (by rw [hb]; simp only [List.any_eq_true]; exact ⟨k, hk, by simp [h1, h2]⟩) hr

@[step] theorem holds_fold_spec (s f : select.Key) : select.holds_fold s f ⦃ r => r = Spec.holds s f ⦄ := by
  unfold select.holds_fold Spec.holds Spec.isStark
  cases hk : s.kind <;> simp
  step*
  all_goals simp_all [UScalar.le_equiv]

@[step] theorem is_held_spec (keys : Slice select.Key) (f : select.Key) :
    select.is_held keys f ⦃ b => b = keys.val.any fun s => Spec.holds s f ⦄ := by
  unfold select.is_held select.is_held_loop
  have h := loop_findIdx keys.val (fun s => Spec.holds s f)
      (fun i1 => select.is_held_loop.body keys f i1) ?_
  · refine WP.spec_bind h ?_
    intro r hr
    simp only [WP.spec_ok]
    simp [Slice.len, hr]
    rw [Bool.eq_iff_iff]
    simp [List.any_eq_true]
  · intro i hi
    unfold select.is_held_loop.body
    by_cases hlt : i.val < keys.val.length
    · simp [Slice.len, hlt]
      step*
    · simp [Slice.len, hlt]
      omega

/-- Entry `j` is a fold entry that no STARK entry holds. -/
def foldBad (ks : List select.Key) (j : Nat) : Bool :=
  match ks[j]? with
  | none => false
  | some f => Spec.isFold f && !(ks.any fun s => Spec.holds s f)

theorem fold_ok_iff (ks : List select.Key) :
    Spec.FoldOk ks ↔ ∀ j, j < ks.length → foldBad ks j = false := by
  unfold Spec.FoldOk foldBad
  constructor
  · intro H j hj
    rw [List.getElem?_eq_getElem hj]
    simp only
    by_cases hf : Spec.isFold ks[j] = true
    · obtain ⟨s, hs, hh⟩ := H ks[j] (List.getElem_mem hj) hf
      have : (ks.any fun s => Spec.holds s ks[j]) = true := List.any_eq_true.mpr ⟨s, hs, hh⟩
      simp [this]
    · simp at hf; simp [hf]
  · intro H f hf hff
    obtain ⟨j, hj, rfl⟩ := List.getElem_of_mem hf
    have := H j hj
    rw [List.getElem?_eq_getElem hj] at this
    simpa [hff, List.any_eq_true] using this

@[step] theorem check_fold_inside_spec (keys : Slice select.Key) :
    select.check_fold_inside keys ⦃ r => r = core.result.Result.Ok () ↔ Spec.FoldOk keys.val ⦄ := by
  unfold select.check_fold_inside select.check_fold_inside_loop
  rw [fold_ok_iff]
  have h := loop_findIdx (List.range keys.val.length) (fun j => foldBad keys.val j)
      (fun j1 => select.check_fold_inside_loop.body keys j1) ?_
  · refine WP.spec_bind h ?_
    intro j hj
    have hfr := findIdx_range _ _ _ hj
    by_cases hlt : j.val < keys.val.length
    · have hjlt : j < keys.len := by simpa [Slice.len, UScalar.lt_equiv] using hlt
      simp only [hjlt, if_true, WP.spec_ok]
      simp
      exact ⟨j.val, hlt, by rw [hfr.1 hlt]⟩
    · have hjlt : ¬ j < keys.len := by simpa [Slice.len, UScalar.lt_equiv] using hlt
      simp only [hjlt, if_false, WP.spec_ok]
      simp
      intro x hx
      exact hfr.2.1 (by omega) x hx
  · intro j hj
    unfold select.check_fold_inside_loop.body
    by_cases hlt : j.val < keys.val.length
    · simp [Slice.len, hlt]
      step*
      all_goals simp_all [foldBad, Spec.isLeaf, List.getElem?_eq_getElem hlt]
    · simp [Slice.len, hlt]
      omega

theorem entries_iff (ks : List select.Key) :
    (∀ j, j < ks.length → entryBad ks j = false) ↔ Spec.ReleaseOk ks ∧ Spec.UniqueOk ks := by
  unfold Spec.ReleaseOk Spec.UniqueOk entryBad
  rw [pairwise_iff_take]
  constructor
  · intro H
    refine ⟨fun k hk hp => ?_, fun j hj o ho => ?_⟩
    · obtain ⟨j, hj, rfl⟩ := List.getElem_of_mem hk
      have := H j hj
      rw [List.getElem?_eq_getElem hj] at this
      simp only [Bool.or_eq_false_iff, hp] at this
      simpa using this.1
    · have := H j hj
      rw [List.getElem?_eq_getElem hj] at this
      simp only [Bool.or_eq_false_iff, List.any_eq_false] at this
      simpa using this.2 o ho
  · rintro ⟨H1, H2⟩ j hj
    rw [List.getElem?_eq_getElem hj]
    simp only [Bool.or_eq_false_iff, List.any_eq_false]
    refine ⟨?_, fun o ho => by simpa using H2 j hj o ho⟩
    by_cases hp : Spec.isPlonk ks[j] = true
    · simp [hp]
    · have := H1 ks[j] (List.getElem_mem hj) (by simpa using hp)
      simp [this]

@[step] theorem is_empty_spec (keys : Slice select.Key) :
    core.slice.Slice.is_empty keys ⦃ b => b = decide (keys.val.length = 0) ⦄ := by
  unfold core.slice.Slice.is_empty
  simp [WP.spec_ok, Slice.length]

theorem max_keys_val : select.MAX_KEYS.val = 8 := by
  unfold select.MAX_KEYS; rfl

theorem check_keys_spec (keys : Slice select.Key) :
    select.check_keys keys ⦃ r => r = core.result.Result.Ok () ↔ Spec.Valid keys.val ⦄ := by
  unfold select.check_keys Spec.Valid
  step*
  all_goals simp_all [entries_iff, Slice.len, UScalar.lt_equiv, max_keys_val]
  intro _
  exact List.length_pos_of_ne_nil b_post

/-! ## What follows for a key list the sidecar accepted (pure statements about the spec) -/

theorem covers_overlap (a b : select.Key) (n : Nat) (ha : Spec.covers a n = true) (hb : Spec.covers b n = true) :
    Spec.overlap a b = true := by
  unfold Spec.covers at ha hb
  unfold Spec.overlap Spec.beforeEnd
  rcases hua : a.until_block with _ | ua <;> rcases hub : b.until_block with _ | ub <;>
    simp_all <;> omega

theorem overlap_symm (a b : select.Key) : Spec.overlap a b = Spec.overlap b a := by
  unfold Spec.overlap; rw [Bool.and_comm]

/-- Two different entries of the leaf group never cover the same block, when any leaf entry has a range. -/
theorem leaf_disjoint {ks : List select.Key} (hv : Spec.Valid ks) (hr : Spec.Ranged true ks) (n : Nat)
    {a b : select.Key} (ha : a ∈ ks) (hb : b ∈ ks) (hab : ¬ a = b)
    (hla : Spec.isLeaf a = true) (hlb : Spec.isLeaf b = true) :
    ¬ (Spec.covers a n = true ∧ Spec.covers b n = true) := by
  rintro ⟨h1, h2⟩
  have hp := hv.2.2.2.2.1 hr
  obtain ⟨i, hi, rfl⟩ := List.getElem_of_mem ha
  obtain ⟨j, hj, rfl⟩ := List.getElem_of_mem hb
  rw [List.pairwise_iff_getElem] at hp
  have hij : i ≠ j := fun e => hab (by subst e; rfl)
  rcases Nat.lt_or_gt_of_ne hij with h | h
  · have := hp i j hi hj h hla hlb
    rw [covers_overlap _ _ n h1 h2] at this; exact absurd this (by simp)
  · have := hp j i hj hi h hlb hla
    rw [covers_overlap _ _ n h2 h1] at this; exact absurd this (by simp)

/-- A PLONK key never covers a block that a STARK key covers (the list mixes the two kinds, so every entry has a range and the
    leaf ranges are disjoint), and the other way round. So a PLONK proof is not accepted for a block in a STARK range. -/
theorem plonk_stark_disjoint {ks : List select.Key} (hv : Spec.Valid ks) (n : Nat)
    {p s : select.Key} (hp : p ∈ ks) (hs : s ∈ ks) (hpp : Spec.isPlonk p = true) (hss : Spec.isStark s = true) :
    ¬ (Spec.covers p n = true ∧ Spec.covers s n = true) := by
  have hmixed : Spec.Mixed ks := Or.inr ⟨⟨p, hp, hpp⟩, ⟨s, hs, hss⟩⟩
  have hrange := hv.2.2.2.1 hmixed
  have hr : Spec.Ranged true ks := ⟨s, hs, by simp [Spec.isLeaf, Spec.isFold, Spec.isStark] at *; cases hk : s.kind <;> simp_all [Spec.isStark], hrange s hs⟩
  refine leaf_disjoint hv hr n hp hs ?_ ?_ ?_
  · intro e; subst e; simp [Spec.isPlonk, Spec.isStark] at hpp hss; cases hk : p.kind <;> simp_all
  · simp [Spec.isLeaf, Spec.isFold]; cases hk : p.kind <;> simp_all [Spec.isPlonk]
  · simp [Spec.isLeaf, Spec.isFold]; cases hk : s.kind <;> simp_all [Spec.isStark]

theorem same_entry_of_class (c : select.Class) (hc : c = .Plonk ∨ c = .Stark) (vk root : List Std.U8) (k1 k2 : select.Key)
    (h1 : Spec.inClass k1 c = true ∧ Spec.carries k1 vk root = true)
    (h2 : Spec.inClass k2 c = true ∧ Spec.carries k2 vk root = true) : Spec.sameEntry k1 k2 = true := by
  obtain ⟨a1, b1⟩ := h1
  obtain ⟨a2, b2⟩ := h2
  simp only [Spec.carries, Bool.and_eq_true, decide_eq_true_eq] at b1 b2
  unfold Spec.sameEntry Spec.sameKind
  have hv : k1.program_vk.val = k2.program_vk.val := by rw [b1.1, b2.1]
  rcases hc with rfl | rfl
  · rw [in_class_plonk] at a1 a2; simp [hv, a1, a2]
  · rw [in_class_stark] at a1 a2; simp [hv, a1, a2]

/-- In an accepted list, the key a proof's pins name is the first listed key of its class that carries them, and it is the only
    such key: no other entry has that program key and kind. So the choice is unique and does not depend on the order. -/
theorem pinned_accepts {ks : List select.Key} (hv : Spec.Valid ks) (c : select.Class) (hc : c = .Plonk ∨ c = .Stark)
    (vk root : List Std.U8) (n : Nat) :
    (∀ i, Spec.pinned ks c vk root = some i → ∀ k, ks[i]? = some k →
      (Spec.covers k n = true ↔ Spec.AcceptedAt ks c vk root n i)) ∧
    (∀ i, Spec.AcceptedAt ks c vk root n i → Spec.pinned ks c vk root = some i) := by
  refine ⟨fun i hi k hk => ?_, fun i hacc => ?_⟩
  · unfold Spec.pinned at hi
    rw [List.findIdx?_eq_some_iff_getElem] at hi
    obtain ⟨hlt, hP, _⟩ := hi
    rw [List.getElem?_eq_getElem hlt] at hk
    cases hk
    simp only [Bool.and_eq_true] at hP
    constructor
    · intro hc'; exact ⟨_, List.getElem?_eq_getElem hlt, hP.1, hP.2, hc'⟩
    · rintro ⟨k', hk', _, _, hcov⟩
      rw [List.getElem?_eq_getElem hlt] at hk'; cases hk'; exact hcov
  · obtain ⟨k, hk, hcl, hca, _⟩ := hacc
    obtain ⟨hlt, rfl⟩ := List.getElem?_eq_some_iff.mp hk
    unfold Spec.pinned
    rw [List.findIdx?_eq_some_iff_findIdx_eq]
    refine ⟨hlt, (List.findIdx_eq hlt).mpr ⟨by simp [hcl, hca], fun j hj => ?_⟩⟩
    by_contra hP
    simp only [Bool.not_eq_false, Bool.and_eq_true] at hP
    have hsame := same_entry_of_class c hc vk root ks[j] ks[i] ⟨hP.1, hP.2⟩ ⟨hcl, hca⟩
    have := (List.pairwise_iff_getElem.mp hv.2.2.1) j i (by omega) hlt hj
    simp [hsame] at this

theorem same_entry_of_fold (fr vk root : List Std.U8) (k1 k2 : select.Key)
    (h1 : Spec.takesFold k1 fr vk root = true) (h2 : Spec.takesFold k2 fr vk root = true) :
    Spec.sameEntry k1 k2 = true := by
  simp only [Spec.takesFold, Spec.carries, Bool.and_eq_true, decide_eq_true_eq] at h1 h2
  unfold Spec.sameEntry Spec.sameKind
  have hv : k1.program_vk.val = k2.program_vk.val := by rw [h1.2.1, h2.2.1]
  have hr : Spec.foldRoot k1 = Spec.foldRoot k2 := by rw [h1.1.2, h2.1.2]
  simp [hv, hr, h1.1.1, h2.1.1]

/-- In an accepted list, a window of blocks is taken by the first fold key with its fold root and pins that covers the first
    block, which must cover the last; there is no other such key; and the choice answers `NoKey` only when no fold key with the
    fold root and pins covers the first block. -/
theorem select_fold_accepts {ks : List select.Key} (hv : Spec.Valid ks) (fr vk root : List Std.U8) (first last : Nat) :
    (∀ i, Spec.selectFold ks fr vk root first last = .Ok i → Spec.FoldAcceptedAt ks fr vk root first last i) ∧
    (∀ i, Spec.FoldAcceptedAt ks fr vk root first last i → Spec.selectFold ks fr vk root first last = .Ok i) ∧
    (Spec.selectFold ks fr vk root first last = .Err .NoKey ↔
      ∀ k ∈ ks, ¬ (Spec.takesFold k fr vk root = true ∧ Spec.covers k first = true)) := by
  unfold Spec.selectFold
  refine ⟨fun i hi => ?_, fun i hacc => ?_, ?_⟩
  · split at hi
    · cases hi
    · rename_i i' hfind
      split at hi
      · rename_i hcov
        cases hi
        rw [List.findIdx?_eq_some_iff_getElem] at hfind
        obtain ⟨hlt, hP, _⟩ := hfind
        simp only [Bool.and_eq_true] at hP
        rw [List.getElem?_eq_getElem hlt] at hcov
        simp at hcov
        exact ⟨_, List.getElem?_eq_getElem hlt, hP.1, hP.2, hcov⟩
      · cases hi
  · obtain ⟨k, hk, htk, hc1, hc2⟩ := hacc
    obtain ⟨hlt, rfl⟩ := List.getElem?_eq_some_iff.mp hk
    have hfind : ks.findIdx? (fun k => Spec.takesFold k fr vk root && Spec.covers k first) = some i := by
      rw [List.findIdx?_eq_some_iff_findIdx_eq]
      refine ⟨hlt, (List.findIdx_eq hlt).mpr ⟨by simp [htk, hc1], fun j hj => ?_⟩⟩
      by_contra hP
      simp only [Bool.not_eq_false, Bool.and_eq_true] at hP
      have hsame := same_entry_of_fold fr vk root ks[j] ks[i] hP.1 htk
      have := (List.pairwise_iff_getElem.mp hv.2.2.1) j i (by omega) hlt hj
      simp [hsame] at this
    rw [hfind]
    simp [List.getElem?_eq_getElem hlt, hc2]
  · have key := List.findIdx?_eq_none_iff (xs := ks) (p := fun k => Spec.takesFold k fr vk root && Spec.covers k first)
    constructor
    · intro h
      cases hf : ks.findIdx? (fun k => Spec.takesFold k fr vk root && Spec.covers k first) with
      | none =>
        intro k hk hk2
        have := key.mp hf k hk
        simp [hk2.1, hk2.2] at this
      | some i =>
        exfalso
        rw [hf] at h
        dsimp only at h
        split at h
        all_goals simp at h
    · intro h
      have hnone : ks.findIdx? (fun k => Spec.takesFold k fr vk root && Spec.covers k first) = none :=
        key.mpr (by intro k hk; by_contra hc; simp only [Bool.not_eq_false, Bool.and_eq_true] at hc; exact h k hk hc)
      rw [hnone]

theorem covers_convex (k : select.Key) {first last m : Nat} (h1 : Spec.covers k first = true) (h2 : Spec.covers k last = true)
    (hm1 : first ≤ m) (hm2 : m ≤ last) : Spec.covers k m = true := by
  unfold Spec.covers at *
  rcases hu : k.until_block with _ | u <;> simp_all <;> omega

/-- A window a fold key takes lies wholly in the range of that key, and, when the list is accepted, wholly in the range of a
    STARK key with the same program key and root. -/
theorem fold_window_inside {ks : List select.Key} (hv : Spec.Valid ks) {fr vk root : List Std.U8} {first last i : Nat}
    (h : Spec.FoldAcceptedAt ks fr vk root first last i) (m : Nat) (hm1 : first ≤ m) (hm2 : m ≤ last) :
    ∃ k s, ks[i]? = some k ∧ Spec.covers k m = true ∧ s ∈ ks ∧ Spec.isStark s = true ∧ Spec.carries s vk root = true ∧
      Spec.covers s m = true := by
  obtain ⟨k, hk, htk, hc1, hc2⟩ := h
  have hcm := covers_convex k hc1 hc2 hm1 hm2
  obtain ⟨hlt, rfl⟩ := List.getElem?_eq_some_iff.mp hk
  have hfold : Spec.isFold ks[i] = true := by simp only [Spec.takesFold, Bool.and_eq_true] at htk; exact htk.1.1
  obtain ⟨s, hs, hh⟩ := hv.2.2.2.2.2.2 ks[i] (List.getElem_mem hlt) hfold
  refine ⟨_, s, hk, hcm, hs, ?_, ?_, ?_⟩
  · simp only [Spec.holds, Bool.and_eq_true] at hh; exact hh.1.1.1.1
  · simp only [Spec.holds, Spec.takesFold, Spec.carries, Bool.and_eq_true, decide_eq_true_eq] at hh htk
    simp [Spec.carries, hh.1.1.1.2, hh.1.1.2, htk.2.1, htk.2.2]
  · simp only [Spec.holds, Bool.and_eq_true, decide_eq_true_eq] at hh
    unfold Spec.covers at hcm ⊢
    unfold Spec.endsWithin at hh
    rcases hu : ks[i].until_block with _ | u <;> rcases hv' : s.until_block with _ | v <;> simp_all <;> omega

/-! ## What a proof's first public value makes of it -/

/-- A proof is never accepted both as a block's and as a fold, when the leaf flag is not 0: what passes one gate is the wrong
    kind at the other. -/
theorem gates_exclusive (compressed familyOk : Bool) (first : Option Std.U64) (flag : Nat) (hflag : flag ≠ 0) :
    (Spec.leafGate compressed familyOk first flag = .Go → Spec.foldGate compressed familyOk first flag = .WrongKind) ∧
    (Spec.foldGate compressed familyOk first flag = .Go → Spec.leafGate compressed familyOk first flag = .WrongKind) := by
  have hz : ∀ (f : Option Std.U64), Spec.firstIs f 0 = true → Spec.firstIs f flag = false := by
    intro f h; unfold Spec.firstIs at *; cases f <;> simp_all
  have hz' : ∀ (f : Option Std.U64), Spec.firstIs f flag = true → Spec.firstIs f 0 = false := by
    intro f h; unfold Spec.firstIs at *; cases f <;> simp_all
  unfold Spec.leafGate Spec.foldGate
  cases compressed <;> cases familyOk <;> cases h0 : Spec.firstIs first 0 <;> cases hf : Spec.firstIs first flag <;>
    simp_all

end ostia_select.Proof
