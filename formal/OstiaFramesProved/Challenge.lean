-- TRUSTED. What the proofs of the frame rules guarantee: the theorems, each under the name it has in Proofs.lean, with `sorry` as its proof.
-- This file imports only the spec, so nothing of Proofs.lean is loaded while it is read. `lake comparator` (formal/comparator.json) builds
-- it on its own, then requires each theorem of Proofs.lean to have exactly this statement as a kernel term, to rest on no axiom but propext,
-- Classical.choice and Quot.sound, and to be accepted by the kernel (formal/README.md, "How the statements are checked").
import OstiaFramesProved.Spec
open Aeneas Aeneas.Std Result

namespace ostia_frames_proved

/-! ## 256-bit numbers: every operation of the rules returns, and returns what the arithmetic says -/

theorem u256_less_than (x y : u256.U256) :
    u256.U256.less_than x y ⦃ r => (r = true ↔ Spec.val x < Spec.val y) ⦄ := sorry

theorem u256_at_least (x y : u256.U256) :
    u256.U256.at_least x y ⦃ r => (r = true ↔ Spec.val y ≤ Spec.val x) ⦄ := sorry

theorem u256_checked_add (x y : u256.U256) :
    u256.U256.checked_add x y ⦃ r => (r = none ↔ 2 ^ 256 ≤ Spec.val x + Spec.val y) ∧
      ∀ z, r = some z → Spec.val z = Spec.val x + Spec.val y ⦄ := sorry

theorem u256_checked_sub (x y : u256.U256) :
    u256.U256.checked_sub x y ⦃ r => (r = none ↔ Spec.val x < Spec.val y) ∧
      ∀ z, r = some z → Spec.val z + Spec.val y = Spec.val x ⦄ := sorry

theorem u256_checked_mul_u64 (x : u256.U256) (n : Std.U64) :
    u256.U256.checked_mul_u64 x n ⦃ r => (r = none ↔ 2 ^ 256 ≤ Spec.val x * n.val) ∧
      ∀ z, r = some z → Spec.val z = Spec.val x * n.val ⦄ := sorry

end ostia_frames_proved
