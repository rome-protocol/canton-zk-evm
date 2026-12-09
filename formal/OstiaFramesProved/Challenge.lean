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

theorem u256_min_mul_u64 (x : u256.U256) (n : Std.U64) (cap : u256.U256) :
    u256.U256.min_mul_u64 x n cap ⦃ z => Spec.val z = min (Spec.val x * n.val) (Spec.val cap) ⦄ := sorry

theorem u256_div_u64 (x : u256.U256) (d : Std.U64) :
    u256.U256.div_u64 x d ⦃ z => Spec.val z = Spec.val x / d.val ⦄ := sorry

/-! ## The fee budget

`fees` charges `max_gas * base_fee` at most as the required maximum fee: a gas of 0 is `Overflow`; a budget (`max_fee`) below that is `InsufficientMaxFee`; otherwise the
required fee, the priority fee (the smaller of the tip times the gas and what the budget leaves), their sum (the most the payer can be charged) and the price `GASPRICE`
returns are what the arithmetic says, and the most the payer can be charged is never more than `max_fee`. Every operation is checked, so nothing wraps. -/

theorem fees_budget {D : Type} (tx : types.FrameTx D) (a : anchors.Anchors) (base : u256.U256) :
    fees.fees tx a base ⦃ r =>
      (a.max_gas.val = 0 → r = core.result.Result.Err error.FrameError.Overflow) ∧
      (a.max_gas.val ≠ 0 → Spec.val tx.max_fee < Spec.val base * a.max_gas.val →
        r = core.result.Result.Err error.FrameError.InsufficientMaxFee) ∧
      (a.max_gas.val ≠ 0 → Spec.val base * a.max_gas.val ≤ Spec.val tx.max_fee →
        ∃ f, r = core.result.Result.Ok f ∧
          Spec.val f.required_max_fee = Spec.val base * a.max_gas.val ∧
          Spec.val f.max_priority_fee =
            min (Spec.val tx.max_priority_fee_per_gas * a.max_gas.val) (Spec.val tx.max_fee - Spec.val base * a.max_gas.val) ∧
          Spec.val f.max_cost = Spec.val f.required_max_fee + Spec.val f.max_priority_fee ∧
          Spec.val f.max_cost ≤ Spec.val tx.max_fee ∧
          Spec.val f.gas_price = Spec.val base + Spec.val f.max_priority_fee / a.max_gas.val) ⦄ := sorry

end ostia_frames_proved
