-- Needs no review: what is proven is stated in Challenge.lean, which is pinned. `lake comparator` (formal/comparator.json) builds this file
-- only in its sandbox, and accepts it only if each theorem named there has exactly the statement it has in Challenge.lean (as a kernel term),
-- rests on no axiom but propext, Classical.choice and Quot.sound, and passes the kernel (formal/README.md, "How the statements are checked").
-- Nothing declared here changes how Challenge.lean reads: the two are never loaded together.
import OstiaFramesProved.Spec
import OstiaFramesProved.ModelProofs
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

@[step] theorem min_mul_spec (x : u256.U256) (n : Std.U64) (cap : u256.U256) :
    u256.U256.min_mul_u64 x n cap ⦃ z => Spec.val z = min (Spec.val x * n.val) (Spec.val cap) ⦄ := by
  unfold u256.U256.min_mul_u64
  step*
  all_goals (have := val_lt cap; simp_all; try omega)

/-- The four steps of the division of a 256-bit number by a number of 64 bits, as arithmetic. -/
theorem div_arith (x0 x1 x2 x3 d : Nat) (hd : 0 < d) :
    let c3 := x3
    let c2 := (c3 % d) * 2 ^ 64 + x2
    let c1 := (c2 % d) * 2 ^ 64 + x1
    let c0 := (c1 % d) * 2 ^ 64 + x0
    (x0 + 2 ^ 64 * x1 + 2 ^ 128 * x2 + 2 ^ 192 * x3) / d =
      c0 / d + 2 ^ 64 * (c1 / d) + 2 ^ 128 * (c2 / d) + 2 ^ 192 * (c3 / d) := by
  intro c3 c2 c1 c0
  have h3 := Nat.div_add_mod c3 d
  have h2 := Nat.div_add_mod c2 d
  have h1 := Nat.div_add_mod c1 d
  have h0 := Nat.div_add_mod c0 d
  have r0 : c0 % d < d := Nat.mod_lt _ hd
  have hQ : d * (c0 / d + 2 ^ 64 * (c1 / d) + 2 ^ 128 * (c2 / d) + 2 ^ 192 * (c3 / d)) =
      d * (c0 / d) + 2 ^ 64 * (d * (c1 / d)) + 2 ^ 128 * (d * (c2 / d)) + 2 ^ 192 * (d * (c3 / d)) := by ring
  have hx : x0 + 2 ^ 64 * x1 + 2 ^ 128 * x2 + 2 ^ 192 * x3 =
      d * (c0 / d + 2 ^ 64 * (c1 / d) + 2 ^ 128 * (c2 / d) + 2 ^ 192 * (c3 / d)) + c0 % d := by
    rw [hQ]
    simp only [c0, c1, c2, c3] at *
    omega
  rw [hx, Nat.mul_add_div hd, Nat.div_eq_of_lt r0, Nat.add_zero]

theorem q_lt (r x d : Nat) (hr : r < d) (hx : x < 2 ^ 64) : (r * 2 ^ 64 + x) / d < 2 ^ 64 := by
  apply Nat.div_lt_of_lt_mul
  omega

theorem div_final (a b c e d i1 i2 c2 i5 i6 c1 i9 i10 c0 i13 i15 i17 i19 : Nat) (hd : 0 < d)
    (ha : a < 2 ^ 64) (hb : b < 2 ^ 64) (hc : c < 2 ^ 64) (he : e < 2 ^ 64)
    (h1 : i1 = e % d) (h2 : i2 = i1 * 2 ^ 64) (h3 : c2 = i2 + c) (h4 : i5 = c2 % d) (h5 : i6 = i5 * 2 ^ 64)
    (h6 : c1 = i6 + b) (h7 : i9 = c1 % d) (h8 : i10 = i9 * 2 ^ 64) (h9 : c0 = i10 + a)
    (j13 : i13 = c0 / d) (j15 : i15 = c1 / d) (j17 : i17 = c2 / d) (j19 : i19 = e / d) :
    i13 % 2 ^ 64 + 2 ^ 64 * (i15 % 2 ^ 64 + 2 ^ 64 * (i17 % 2 ^ 64 + 2 ^ 64 * (i19 % 2 ^ 64))) =
      (a + 2 ^ 64 * (b + 2 ^ 64 * (c + 2 ^ 64 * e))) / d := by
  have key := div_arith a b c e d hd
  simp only at key
  have q0 : c0 / d < 2 ^ 64 := by rw [h9, h8, h7]; exact q_lt _ _ _ (Nat.mod_lt _ hd) ha
  have q1 : c1 / d < 2 ^ 64 := by rw [h6, h5, h4]; exact q_lt _ _ _ (Nat.mod_lt _ hd) hb
  have q2 : c2 / d < 2 ^ 64 := by rw [h3, h2, h1]; exact q_lt _ _ _ (Nat.mod_lt _ hd) hc
  have q3 : e / d < 2 ^ 64 := lt_of_le_of_lt (Nat.div_le_self _ _) he
  have e1 : (a + 2 ^ 64 * (b + 2 ^ 64 * (c + 2 ^ 64 * e))) = a + 2 ^ 64 * b + 2 ^ 128 * c + 2 ^ 192 * e := by ring
  rw [e1, key]
  subst h1 h2 h3 h4 h5 h6 h7 h8 h9 j13 j15 j17 j19
  rw [Nat.mod_eq_of_lt q0, Nat.mod_eq_of_lt q1, Nat.mod_eq_of_lt q2, Nat.mod_eq_of_lt q3]
  ring

theorem zero_val : Spec.val u256.U256.ZERO = 0 := by
  unfold u256.U256.ZERO
  simp [Spec.val, Spec.limbs, Array.repeat_val]

@[step] theorem div_spec (x : u256.U256) (d : Std.U64) :
    u256.U256.div_u64 x d ⦃ z => Spec.val z = Spec.val x / d.val ⦄ := by
  obtain ⟨a, b, c, e, hx⟩ := u256_val x
  unfold u256.U256.div_u64
  step*
  all_goals (subst_vars; simp [hx, Spec.val, Spec.limbs, cast64_val, cast128_val] at *)
  · simpa [Spec.val] using zero_val
  · have ha := a.hBounds; have hb := b.hBounds; have hc := c.hBounds; have he := e.hBounds
    exact div_final a.val b.val c.val e.val d.val i1.val i2.val c2.val i5.val i6.val c1.val i9.val i10.val c0.val
      i13.val i15.val i17.val i19.val (by omega) ha hb hc he i1_post i2_post c2_post i5_post i6_post c1_post
      i9_post i10_post c0_post i13_post i15_post i17_post i19_post

theorem u64_pos {n : Std.U64} (h : ¬ n = 0#u64) : 0 < n.val := by
  have : n.val ≠ 0 := fun e => h (by apply UScalar.eq_of_val_eq; simpa using e)
  omega

theorem u64_zero {n : Std.U64} (h : n = 0#u64) : n.val = 0 := by simp [h]

/-- What `fees` returns, as arithmetic (`Spec.val`): the three cases of the gas and the budget. -/
theorem fees_spec {D : Type} (tx : types.FrameTx D) (a : anchors.Anchors) (base : u256.U256) :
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
          Spec.val f.gas_price = Spec.val base + Spec.val f.max_priority_fee / a.max_gas.val) ⦄ := by
  unfold fees.fees
  step*
  all_goals (
    have h1 := val_lt tx.max_fee
    have h2 := val_lt base
    have h3 : 0 < a.max_gas.val → Spec.val base ≤ Spec.val base * a.max_gas.val := fun h => Nat.le_mul_of_pos_right _ h
    first
    | (simp_all; done)
    | (simp_all; omega)
    | (have h4 := Nat.div_le_self (Spec.val max_priority_fee) a.max_gas.val; simp_all; omega))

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

theorem u256_min_mul_u64 (x : u256.U256) (n : Std.U64) (cap : u256.U256) :
    u256.U256.min_mul_u64 x n cap ⦃ z => Spec.val z = min (Spec.val x * n.val) (Spec.val cap) ⦄ :=
  Proof.min_mul_spec x n cap

theorem u256_div_u64 (x : u256.U256) (d : Std.U64) :
    u256.U256.div_u64 x d ⦃ z => Spec.val z = Spec.val x / d.val ⦄ := Proof.div_spec x d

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
          Spec.val f.gas_price = Spec.val base + Spec.val f.max_priority_fee / a.max_gas.val) ⦄ :=
  Proof.fees_spec tx a base

end ostia_frames_proved
