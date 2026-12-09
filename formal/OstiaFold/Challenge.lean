-- TRUSTED. What the fold proof guarantees: the seventeen theorems at the end of Proofs.lean, each under the name it has there, with `sorry` as its proof.
-- This file imports only the spec, so nothing of Proofs.lean is loaded while it is read. `lake comparator` (formal/comparator.json) builds
-- it on its own, then requires each theorem of Proofs.lean to have exactly this statement as a kernel term, to rest on no axiom but propext,
-- Classical.choice and Quot.sound, and to be accepted by the kernel (formal/README.md, "How the statements are checked").
import OstiaFold.Spec
open Aeneas Aeneas.Std Result

namespace zk_fold_acc.Proof
open zk_fold_acc

/-! ## The slot and the step: what the code computes, for every input -/

theorem leaf_slots_spec (h : Array Std.U8 32#usize) :
    zk_fold_acc.leaf_slots h ⦃ r => Spec.nums r = Spec.slots (Spec.hashBytes h) ⦄ := sorry

/-- A step hashes exactly 68 elements, each canonical: the accumulator and the 64 slots, each as its canonical element. -/
theorem step_input {F : Type} (inst : zk_fold_acc.Family F) (fam : F) (acc : Array Std.U64 4#usize) (sl : Array Std.U64 64#usize) :
    ∃ input : Slice Std.U64, zk_fold_acc.step inst fam acc sl = inst.linear_hash fam input ∧
      input.val.length = 68 ∧ (∀ x ∈ input.val, x.val < Spec.P) ∧
      input.val.map (·.val) = Spec.stepInput (Spec.nums acc) (Spec.nums sl) := sorry

theorem step_spec {F : Type} (inst : zk_fold_acc.Family F) (fam : F) (H : Spec.Hash) (hc : Spec.Computes inst fam H)
    (acc : Array Std.U64 4#usize) (sl : Array Std.U64 64#usize) :
    zk_fold_acc.step inst fam acc sl ⦃ w => Spec.nums w = Spec.step H (Spec.nums acc) (Spec.nums sl) ⦄ := sorry

theorem accumulator_spec {F : Type} (inst : zk_fold_acc.Family F) (fam : F) (H : Spec.Hash) (hc : Spec.Computes inst fam H)
    (hs : Slice (Array Std.U8 32#usize)) :
    zk_fold_acc.accumulator inst fam hs ⦃ w => Spec.nums w = Spec.acc H (Spec.windowBytes hs) ⦄ := sorry

theorem window_outputs_spec {F : Type} (inst : zk_fold_acc.Family F) (fam : F) (H : Spec.Hash) (hc : Spec.Computes inst fam H)
    (hs : Slice (Array Std.U8 32#usize)) (vk root : Array Std.U64 4#usize) :
    zk_fold_acc.window_outputs inst fam hs vk root ⦃ r =>
      r.map Spec.nums = Spec.windowOutputs H (Spec.windowBytes hs) (Spec.nums vk) (Spec.nums root) ⦄ := sorry

theorem normalize_spec {F : Type} (inst : zk_fold_acc.Family F) (fam : F) (H : Spec.Hash) (hc : Spec.Computes inst fam H)
    (publics : Array Std.U64 64#usize) (acc_in vk root : Array Std.U64 4#usize) :
    zk_fold_acc.normalize inst fam publics acc_in vk root ⦃ o =>
      Spec.nums o = Spec.normalize H (Spec.nums publics) (Spec.nums acc_in) (Spec.nums vk) (Spec.nums root) ⦄ := sorry

/-! ## F1a: the accumulator over a window binds its order, its count and its hashes, given that no two of the inputs hashed collide -/

/-- Two windows of block hashes (32 bytes each) with the same accumulator are the same window, unless two different inputs of their steps have one hash in the field
    or an input of a step hashes to the first accumulator. -/
theorem acc_injective (H : Spec.Hash) (hs1 hs2 : List (List Nat))
    (hb1 : ∀ h ∈ hs1, h.length = 32 ∧ ∀ x ∈ h, x < 256) (hb2 : ∀ h ∈ hs2, h.length = 32 ∧ ∀ x ∈ h, x < 256)
    (hcol : Spec.NoCollision H (Spec.stepInputs H hs1) (Spec.stepInputs H hs2))
    (hz : Spec.NoZeroPreimage H (Spec.stepInputs H hs1 ++ Spec.stepInputs H hs2))
    (heq : (Spec.acc H hs1).map Spec.canon = (Spec.acc H hs2).map Spec.canon) :
    hs1 = hs2 := sorry

theorem accumulator_injective {F : Type} (inst : zk_fold_acc.Family F) (fam : F) (H : Spec.Hash) (hc : Spec.Computes inst fam H)
    (hs1 hs2 : Slice (Array Std.U8 32#usize))
    (hcol : Spec.NoCollision H (Spec.stepInputs H (Spec.windowBytes hs1)) (Spec.stepInputs H (Spec.windowBytes hs2)))
    (hz : Spec.NoZeroPreimage H (Spec.stepInputs H (Spec.windowBytes hs1) ++ Spec.stepInputs H (Spec.windowBytes hs2)))
    (heq : zk_fold_acc.accumulator inst fam hs1 = zk_fold_acc.accumulator inst fam hs2) :
    hs1.val = hs2.val := sorry

/-! ## F1a: what `check_window` accepts -/

theorem check_window_spec {F : Type} (inst : zk_fold_acc.Family F) (fam : F) (H : Spec.Hash) (hc : Spec.Computes inst fam H)
    (o : Array Std.U64 64#usize) (hs : Slice (Array Std.U8 32#usize)) (vk root : Array Std.U64 4#usize) :
    zk_fold_acc.check_window inst fam o hs vk root ⦃ r =>
      r = Spec.checkWindow H (Spec.nums o) (Spec.windowBytes hs) (Spec.nums vk) (Spec.nums root) ⦄ := sorry

/-- `check_window` accepts if and only if the outputs equal the fold of exactly that window under the keys. -/
theorem check_window_accepts {F : Type} (inst : zk_fold_acc.Family F) (fam : F) (H : Spec.Hash) (hc : Spec.Computes inst fam H)
    (o : Array Std.U64 64#usize) (hs : Slice (Array Std.U8 32#usize)) (vk root : Array Std.U64 4#usize) :
    zk_fold_acc.check_window inst fam o hs vk root ⦃ r =>
      (r = core.result.Result.Ok () ↔ Spec.Accepts H (Spec.nums o) (Spec.windowBytes hs) (Spec.nums vk) (Spec.nums root)) ⦄ := sorry

/-! ## A leaf is never read as a fold, and a fold never as a leaf -/

/-- The slots of a leaf are never accepted by `check_window`, for any window and any keys. -/
theorem leaf_not_fold {F : Type} (inst : zk_fold_acc.Family F) (fam : F) (H : Spec.Hash) (hc : Spec.Computes inst fam H)
    (h : Array Std.U8 32#usize) (s : Array Std.U64 64#usize) (hl : zk_fold_acc.leaf_slots h = ok s)
    (hs : Slice (Array Std.U8 32#usize)) (vk root : Array Std.U64 4#usize) :
    zk_fold_acc.check_window inst fam s hs vk root ⦃ r => r ≠ core.result.Result.Ok () ⦄ := sorry

/-- The outputs of a fold of a window are never the slots of a leaf. -/
theorem fold_not_leaf {F : Type} (inst : zk_fold_acc.Family F) (fam : F) (H : Spec.Hash) (hc : Spec.Computes inst fam H)
    (hs : Slice (Array Std.U8 32#usize)) (vk root : Array Std.U64 4#usize) (o : Array Std.U64 64#usize)
    (hw : zk_fold_acc.window_outputs inst fam hs vk root = ok (some o))
    (h : Array Std.U8 32#usize) (s : Array Std.U64 64#usize) (hl : zk_fold_acc.leaf_slots h = ok s) :
    o ≠ s := sorry

/-! ## F1b: `aggregate` -/

theorem aggregate_spec (a b : Array Std.U64 64#usize) :
    zk_fold_acc.aggregate a b ⦃ r => Spec.mapNums r = Spec.aggregate (Spec.nums a) (Spec.nums b) ⦄ := sorry

/-- `aggregate` accepts only when `a`'s last accumulator is `b`'s first and the keys are equal (in the field), and then it accepts. -/
theorem aggregate_accepts (a b : Array Std.U64 64#usize) :
    zk_fold_acc.aggregate a b ⦃ r => ((∃ o, r = core.result.Result.Ok o) ↔ Spec.Joins (Spec.nums a) (Spec.nums b)) ⦄ := sorry

/-- The count of the result is the sum of the two counts, in the field: exactly their sum when it is below `p`, and it wraps past `p` only there. -/
theorem aggregate_count (a b : Array Std.U64 64#usize) :
    zk_fold_acc.aggregate a b ⦃ r => ∀ o, r = core.result.Result.Ok o →
      (Spec.nums o).getD 8 0 = (Spec.canon ((Spec.nums a).getD 8 0) + Spec.canon ((Spec.nums b).getD 8 0)) % Spec.P ∧
      (Spec.canon ((Spec.nums a).getD 8 0) + Spec.canon ((Spec.nums b).getD 8 0) < Spec.P →
        (Spec.nums o).getD 8 0 = Spec.canon ((Spec.nums a).getD 8 0) + Spec.canon ((Spec.nums b).getD 8 0)) ⦄ := sorry

/-! ## 7b: the circuit's two templates, as written in circom and transcribed, compute what the Rust reference computes -/

theorem circom_normalize (H : Spec.Hash) (publics free : List Nat) (hpc : ∀ x ∈ publics, x < Spec.P) (hfc : ∀ x ∈ free, x < Spec.P) :
    Spec.Circom.normalizePublics H publics free =
      Spec.normalize H publics free Spec.Circom.programVk Spec.Circom.rootC := sorry

theorem circom_aggregate (a b : List Nat) (ha : a.length = 64) (hb : b.length = 64) (hac : ∀ x ∈ a, x < Spec.P) (hbc : ∀ x ∈ b, x < Spec.P) :
    (∀ o, Spec.Circom.aggregatePublics a b = some o ↔ Spec.aggregate a b = core.result.Result.Ok (o ++ List.replicate 47 0)) ∧
    (Spec.Circom.aggregatePublics a b = none ↔ ∃ e, Spec.aggregate a b = core.result.Result.Err e) := sorry

end zk_fold_acc.Proof
