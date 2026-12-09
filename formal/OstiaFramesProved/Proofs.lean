-- Needs no review: what is proven is stated in Challenge.lean, which is pinned. `lake comparator` (formal/comparator.json) builds this file
-- only in its sandbox, and accepts it only if each theorem named there has exactly the statement it has in Challenge.lean (as a kernel term),
-- rests on no axiom but propext, Classical.choice and Quot.sound, and passes the kernel (formal/README.md, "How the statements are checked").
-- Nothing declared here changes how Challenge.lean reads: the two are never loaded together.
import OstiaFramesProved.Spec
open Aeneas Aeneas.Std Result
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace ostia_frames_proved.Proof
open ostia_frames_proved

/-- A `U256` is four limbs. -/
theorem u256_val (u : u256.U256) : ∃ a b c d : Std.U64, u.val = [a, b, c, d] := by
  have h := u.property
  match hv : u.val, h with
  | [a, b, c, d], _ => exact ⟨a, b, c, d, rfl⟩

theorem val_of (u : u256.U256) (a b c d : Std.U64) (h : u.val = [a, b, c, d]) :
    Spec.val u = a.val + 2 ^ 64 * b.val + 2 ^ 128 * c.val + 2 ^ 192 * d.val := by
  simp [Spec.val, h, Spec.limbs]
  ring

@[step] theorem lt_spec (x y : u256.U256) :
    u256.U256.less_than x y ⦃ r => (r = true ↔ Spec.val x < Spec.val y) ⦄ := by
  obtain ⟨a, b, c, d, hx⟩ := u256_val x
  obtain ⟨a', b', c', d', hy⟩ := u256_val y
  unfold u256.U256.less_than
  step*
  all_goals simp [hx, hy, UScalar.lt_equiv, bne_iff_ne, ne_eq, UScalar.eq_equiv, Spec.val, Spec.limbs, i_post, i1_post] at *
  all_goals (constructor <;> intro h <;> scalar_tac)

@[step] theorem add_spec (x y : u256.U256) :
    u256.U256.checked_add x y ⦃ r => (r = none ↔ 2 ^ 256 ≤ Spec.val x + Spec.val y) ∧
      ∀ z, r = some z → Spec.val z = Spec.val x + Spec.val y ⦄ := by
  obtain ⟨a, b, c, d, hx⟩ := u256_val x
  obtain ⟨a', b', c', d', hy⟩ := u256_val y
  unfold u256.U256.checked_add
  step*
  all_goals (subst_vars; simp [hx, hy, Spec.val, Spec.limbs, UScalar.cast_val_eq] at *)
  all_goals scalar_tac

theorem val_lt (u : u256.U256) : Spec.val u < 2 ^ 256 := by
  obtain ⟨a, b, c, d, hx⟩ := u256_val u
  rw [val_of u a b c d hx]
  have := a.hBounds; have := b.hBounds; have := c.hBounds; have := d.hBounds
  simp [UScalarTy.U64_numBits_eq] at *
  omega

@[step] theorem at_least_spec (x y : u256.U256) :
    u256.U256.at_least x y ⦃ r => (r = true ↔ Spec.val y ≤ Spec.val x) ⦄ := by
  unfold u256.U256.at_least
  step*

@[step] theorem sub_spec (x y : u256.U256) :
    u256.U256.checked_sub x y ⦃ r => (r = none ↔ Spec.val x < Spec.val y) ∧
      ∀ z, r = some z → Spec.val z + Spec.val y = Spec.val x ⦄ := by
  obtain ⟨a, b, c, d, hx⟩ := u256_val x
  obtain ⟨a', b', c', d', hy⟩ := u256_val y
  unfold u256.U256.checked_sub
  step*
  all_goals (subst_vars; simp [hx, hy, Spec.val, Spec.limbs, UScalar.cast_val_eq] at *)
  all_goals scalar_tac

theorem cast64_val (y : Std.U128) : (UScalar.cast .U64 y).val = y.val % 2 ^ 64 := by
  simp [UScalar.cast_val_eq, UScalarTy.U64_numBits_eq]

theorem cast128_val (x : Std.U64) : (UScalar.cast .U128 x).val = x.val := U64.cast_U128_val_eq x

theorem expand4 (a b c d n : Nat) :
    (a + 18446744073709551616 * (b + 18446744073709551616 * (c + 18446744073709551616 * d))) * n =
      a * n + 18446744073709551616 * (b * n) + 340282366920938463463374607431768211456 * (c * n) +
        6277101735386680763835789423207666416102355444464034512896 * (d * n) := by
  ring

theorem mul_le (a n : Std.U64) : a.val * n.val ≤ (2 ^ 64 - 1) * (2 ^ 64 - 1) := by
  have h1 := a.hBounds
  have h2 := n.hBounds
  simp [UScalarTy.U64_numBits_eq] at h1 h2
  exact Nat.mul_le_mul (by omega) (by omega)

@[step] theorem mul_spec (x : u256.U256) (n : Std.U64) :
    u256.U256.checked_mul_u64 x n ⦃ r => (r = none ↔ 2 ^ 256 ≤ Spec.val x * n.val) ∧
      ∀ z, r = some z → Spec.val z = Spec.val x * n.val ⦄ := by
  obtain ⟨a, b, c, d, hx⟩ := u256_val x
  have h1 := mul_le a n
  have h2 := mul_le b n
  have h3 := mul_le c n
  have h4 := mul_le d n
  have h5 : UScalar.max UScalarTy.U128 = 2 ^ 128 - 1 := by simp [UScalar.max_def, UScalarTy.U128_numBits_eq]
  unfold u256.U256.checked_mul_u64
  step*
  all_goals (subst_vars; simp [hx, Spec.val, Spec.limbs, cast64_val, cast128_val] at *)
  all_goals (try simp only [expand4] at *)
  all_goals omega

end ostia_frames_proved.Proof

namespace ostia_frames_proved

theorem u256_less_than (x y : u256.U256) :
    u256.U256.less_than x y ⦃ r => (r = true ↔ Spec.val x < Spec.val y) ⦄ := Proof.lt_spec x y

theorem u256_at_least (x y : u256.U256) :
    u256.U256.at_least x y ⦃ r => (r = true ↔ Spec.val y ≤ Spec.val x) ⦄ := Proof.at_least_spec x y

theorem u256_checked_add (x y : u256.U256) :
    u256.U256.checked_add x y ⦃ r => (r = none ↔ 2 ^ 256 ≤ Spec.val x + Spec.val y) ∧
      ∀ z, r = some z → Spec.val z = Spec.val x + Spec.val y ⦄ := Proof.add_spec x y

theorem u256_checked_sub (x y : u256.U256) :
    u256.U256.checked_sub x y ⦃ r => (r = none ↔ Spec.val x < Spec.val y) ∧
      ∀ z, r = some z → Spec.val z + Spec.val y = Spec.val x ⦄ := Proof.sub_spec x y

theorem u256_checked_mul_u64 (x : u256.U256) (n : Std.U64) :
    u256.U256.checked_mul_u64 x n ⦃ r => (r = none ↔ 2 ^ 256 ≤ Spec.val x * n.val) ∧
      ∀ z, r = some z → Spec.val z = Spec.val x * n.val ⦄ := Proof.mul_spec x n

end ostia_frames_proved
