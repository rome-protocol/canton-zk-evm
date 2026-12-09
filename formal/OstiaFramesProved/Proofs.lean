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


/-! ## Refinement: bytes, addresses, equality of arrays -/

theorem u8_lt (b : Std.U8) : b.val < 256 := by
  first
  | scalar_tac
  | (have := b.hBounds; simp [UScalarTy.U8_numBits_eq] at this; omega)

theorem u64_lt (a : Std.U64) : a.val < 2 ^ 64 := by
  first
  | scalar_tac
  | (have := a.hBounds; simp [UScalarTy.U64_numBits_eq] at this; omega)

theorem arr20_len (a : Array Std.U8 20#usize) : a.val.length = 20 := by simp

theorem ofLE_inj : ∀ (l l' : List Nat), l.length = l'.length → (∀ x ∈ l, x < 256) → (∀ x ∈ l', x < 256) →
    Model.ofLE l = Model.ofLE l' → l = l' := by
  intro l
  induction l with
  | nil =>
    intro l' h _ _ _
    cases l' with
    | nil => rfl
    | cons _ _ => simp at h
  | cons x xs ih =>
    intro l' h hx hy he
    cases l' with
    | nil => simp at h
    | cons y ys =>
      simp only [List.length_cons, Nat.add_right_cancel_iff] at h
      have hx1 := hx x (by simp)
      have hy1 := hy y (by simp)
      simp only [Model.ofLE] at he
      have h1 : x = y := by omega
      have h2 : Model.ofLE xs = Model.ofLE ys := by omega
      have := ih ys h (fun z hz => hx z (by simp [hz])) (fun z hz => hy z (by simp [hz])) h2
      rw [h1, this]

theorem bytes_inj : ∀ (l l' : List Std.U8), Spec.bytes l = Spec.bytes l' → l = l' := by
  intro l
  induction l with
  | nil =>
    intro l' h
    cases l' with
    | nil => rfl
    | cons _ _ => simp [Spec.bytes] at h
  | cons x xs ih =>
    intro l' h
    cases l' with
    | nil => simp [Spec.bytes] at h
    | cons y ys =>
      simp only [Spec.bytes, List.map_cons, List.cons.injEq] at h
      have h1 : x = y := UScalar.eq_of_val_eq h.1
      have h2 := ih ys h.2
      rw [h1, h2]

theorem bytes_lt (l : List Std.U8) : ∀ x ∈ Spec.bytes l, x < 256 := by
  intro x hx
  simp only [Spec.bytes, List.mem_map] at hx
  obtain ⟨b, _, rfl⟩ := hx
  exact u8_lt b

theorem addr_inj (a b : Array Std.U8 20#usize) : Spec.addr a = Spec.addr b ↔ a = b := by
  constructor
  · intro h
    apply Aeneas.Std.Array.ext
    apply bytes_inj
    have hl : (Spec.bytes a.val).reverse.length = (Spec.bytes b.val).reverse.length := by
      simp [Spec.bytes, arr20_len]
    have h1 := ofLE_inj _ _ hl
      (fun x hx => bytes_lt a.val x (List.mem_reverse.mp hx))
      (fun x hx => bytes_lt b.val x (List.mem_reverse.mp hx)) h
    exact List.reverse_injective h1
  · intro h
    rw [h]

theorem allM_pairs_eq {α : Type} (p : α → α → Result Bool) (hp : ∀ x y, p x y ⦃ b => b ↔ x = y ⦄) :
    ∀ (l1 l2 : List α), l1.length = l2.length →
    WP.spec (List.allM (fun (xy : α × α) => p xy.1 xy.2) (List.zip l1 l2)) (fun b => b ↔ l1 = l2) := by
  intro l1
  induction l1 with
  | nil =>
    intro l2 hlen
    have : l2 = [] := by cases l2 <;> simp_all
    subst this
    simp only [List.zip_nil_left, List.allM, pure, WP.spec_ok]
  | cons x xs ih =>
    intro l2 hlen
    cases l2 with
    | nil => simp at hlen
    | cons y ys =>
      simp only [List.length_cons, Nat.add_right_cancel_iff] at hlen
      simp only [List.zip_cons_cons, List.allM]
      apply WP.spec_bind (hp x y)
      intro r hr
      cases r with
      | true =>
        have hxy : x = y := hr.mp rfl
        subst hxy
        apply WP.spec_mono (ih ys hlen)
        intro b hb
        simp only [List.cons.injEq, true_and] at *
        exact hb
      | false =>
        simp only [pure, WP.spec_ok]
        have hne : x ≠ y := by intro h; have := hr.mpr h; simp at this
        simp [hne]

theorem arr_eq_spec {α : Type} {n : Std.Usize} (pe : core.cmp.PartialEq α α)
    (hne : ∀ x y, pe.ne x y ⦃ b => b ↔ ¬ (x = y) ⦄) (a b : Array α n) :
    core.array.equality.PartialEqArray.eq pe a b ⦃ r => r ↔ a = b ⦄ := by
  unfold core.array.equality.PartialEqArray.eq
  have hl : a.length = b.length := by
    show a.val.length = b.val.length
    rw [Array.length_eq, Array.length_eq]
  rw [if_pos hl]
  apply WP.spec_mono (allM_pairs_eq (fun x y => do let b ← pe.ne x y; ok (¬ b))
    (by
      intro x y
      apply WP.spec_bind (hne x y)
      intro b hb
      simp only [WP.spec_ok]
      cases b <;> simp_all)
    a.val b.val hl)
  intro r hr
  rw [Array.eq_iff]
  exact hr

theorem u8_ne_spec (x y : Std.U8) : core.cmp.PartialEqU8.ne x y ⦃ b => b ↔ ¬ (x = y) ⦄ := by
  first
  | (simp [core.cmp.PartialEqU8, WP.spec_ok]; done)
  | (unfold core.cmp.PartialEqU8; simp [WP.spec_ok]; done)
  | (simp [WP.spec_ok]; done)

theorem u64_ne_spec (x y : Std.U64) : core.cmp.PartialEqU64.ne x y ⦃ b => b ↔ ¬ (x = y) ⦄ := by
  first
  | (simp [core.cmp.PartialEqU64, WP.spec_ok]; done)
  | (unfold core.cmp.PartialEqU64; simp [WP.spec_ok]; done)
  | (simp [WP.spec_ok]; done)

theorem u8arr_eq_spec {n : Std.Usize} (a b : Array Std.U8 n) :
    core.array.equality.PartialEqArray.eq core.cmp.PartialEqU8 a b ⦃ r => r ↔ a = b ⦄ :=
  arr_eq_spec core.cmp.PartialEqU8 u8_ne_spec a b

theorem u8arr_ne_spec {n : Std.Usize} (a b : Array Std.U8 n) :
    core.array.equality.PartialEqArray.ne core.cmp.PartialEqU8 a b ⦃ r => r ↔ ¬ (a = b) ⦄ := by
  unfold core.array.equality.PartialEqArray.ne
  apply WP.spec_bind (u8arr_eq_spec a b)
  intro r hr
  simp only [WP.spec_ok]
  cases r <;> simp_all

@[step] theorem addr_eq_spec (a b : Array Std.U8 20#usize) :
    core.array.equality.PartialEqArray.eq core.cmp.PartialEqU8 a b ⦃ r => r = true ↔ Spec.addr a = Spec.addr b ⦄ := by
  apply WP.spec_mono (u8arr_eq_spec a b)
  intro r hr
  rw [addr_inj]
  exact hr

@[step] theorem addr_ne_spec (a b : Array Std.U8 20#usize) :
    core.array.equality.PartialEqArray.ne core.cmp.PartialEqU8 a b ⦃ r => r = true ↔ Spec.addr a ≠ Spec.addr b ⦄ := by
  apply WP.spec_mono (u8arr_ne_spec a b)
  intro r hr
  rw [ne_eq, addr_inj]
  exact hr

@[step] theorem word_ne_spec (a b : Array Std.U8 32#usize) :
    core.array.equality.PartialEqArray.ne core.cmp.PartialEqU8 a b ⦃ r => r = true ↔ ¬ (a = b) ⦄ :=
  u8arr_ne_spec a b

theorem u256_eq_spec (x y : u256.U256) :
    u256.U256.Insts.CoreCmpPartialEqU256.eq x y ⦃ r => r ↔ x = y ⦄ := by
  unfold u256.U256.Insts.CoreCmpPartialEqU256.eq
  exact arr_eq_spec core.cmp.PartialEqU64 u64_ne_spec x y

theorem u256_ne_spec (x y : u256.U256) :
    core.cmp.PartialEq.ne.trait_default u256.U256.Insts.CoreCmpPartialEqU256 x y ⦃ r => r ↔ x ≠ y ⦄ :=
  core.cmp.PartialEq.ne.trait_default.spec _ x y (u256_eq_spec x y)

theorem val_inj (x y : u256.U256) : Spec.val x = Spec.val y ↔ x = y := by
  constructor
  · intro h
    obtain ⟨a, b, c, d, hx⟩ := u256_val x
    obtain ⟨a', b', c', d', hy⟩ := u256_val y
    rw [val_of x a b c d hx, val_of y a' b' c' d' hy] at h
    have h1 := u64_lt a
    have h2 := u64_lt b
    have h3 := u64_lt c
    have h4 := u64_lt d
    have h1' := u64_lt a'
    have h2' := u64_lt b'
    have h3' := u64_lt c'
    have h4' := u64_lt d'
    have e1 : a = a' := UScalar.eq_of_val_eq (by omega)
    have e2 : b = b' := UScalar.eq_of_val_eq (by omega)
    have e3 : c = c' := UScalar.eq_of_val_eq (by omega)
    have e4 : d = d' := UScalar.eq_of_val_eq (by omega)
    apply Aeneas.Std.Array.ext
    rw [hx, hy, e1, e2, e3, e4]
  · intro h
    rw [h]

@[step] theorem from_u64_spec (v : Std.U64) : u256.U256.from_u64 v ⦃ u => Spec.val u = v.val ⦄ := by
  unfold u256.U256.from_u64
  simp [WP.spec_ok, Spec.val, Spec.limbs]

@[step] theorem to_u64_spec (x : u256.U256) :
    u256.U256.to_u64 x ⦃ o => (o = none ↔ 2 ^ 64 ≤ Spec.val x) ∧ ∀ s, o = some s → s.val = Spec.val x ⦄ := by
  obtain ⟨a, b, c, d, hx⟩ := u256_val x
  have hv := val_of x a b c d hx
  have h1 := u64_lt a
  have h2 := u64_lt b
  have h3 := u64_lt c
  have h4 := u64_lt d
  unfold u256.U256.to_u64
  step*
  all_goals (first
    | (simp_all [hx, UScalar.eq_equiv]; omega)
    | (simp_all [hx, UScalar.eq_equiv]; done)
    | skip)

/-! ## `check_start` -/

theorem check_start_spec {D : Type} (tx : types.FrameTx D) (chain_id sender_nonce : Std.U64) :
    anchors.check_start tx chain_id sender_nonce ⦃ r =>
      Spec.Rel (fun _ _ => True) r (Model.checkStart (Spec.val tx.chain_id) tx.nonce.val chain_id.val sender_nonce.val) ⦄ := by
  unfold anchors.check_start
  apply WP.spec_bind (from_u64_spec chain_id)
  intro u hu
  apply WP.spec_bind (u256_ne_spec tx.chain_id u)
  intro b hb
  by_cases h1 : b = true
  · rw [if_pos h1]
    simp only [WP.spec_ok]
    have hne : Spec.val tx.chain_id ≠ chain_id.val := by
      rw [← hu]
      intro e
      exact (hb.mp h1) ((val_inj _ _).mp e)
    have hm : Model.checkStart (Spec.val tx.chain_id) tx.nonce.val chain_id.val sender_nonce.val = Model.Out.bad Model.Err.wrongChainId := by
      simp [Model.checkStart, hne]
    rw [hm]
    exact Spec.Rel.err rfl
  · rw [if_neg h1]
    have heq : Spec.val tx.chain_id = chain_id.val := by
      rw [← hu]
      apply (val_inj _ _).mpr
      by_contra hne
      exact h1 (hb.mpr hne)
    by_cases h2 : tx.nonce = sender_nonce
    · have h2' : ¬ (tx.nonce != sender_nonce) = true := by simp [h2]
      rw [if_neg h2']
      simp only [WP.spec_ok]
      have hm : Model.checkStart (Spec.val tx.chain_id) tx.nonce.val chain_id.val sender_nonce.val = Model.Out.good () := by
        simp [Model.checkStart, heq, h2]
      rw [hm]
      exact Spec.Rel.ok trivial
    · have h2' : (tx.nonce != sender_nonce) = true := by simpa using h2
      rw [if_pos h2']
      simp only [WP.spec_ok]
      have hne : tx.nonce.val ≠ sender_nonce.val := fun e => h2 (UScalar.eq_of_val_eq e)
      have hm : Model.checkStart (Spec.val tx.chain_id) tx.nonce.val chain_id.val sender_nonce.val = Model.Out.bad Model.Err.wrongNonce := by
        simp [Model.checkStart, heq, hne]
      rw [hm]
      exact Spec.Rel.err rfl

/-! ## Small facts used below -/

theorem bind_ite_std {α β : Type} (c : Prop) [Decidable c] (a b : Result α) (k : α → Result β) :
    Aeneas.Std.bind (if c then a else b) k = if c then Aeneas.Std.bind a k else Aeneas.Std.bind b k := by
  split <;> rfl

theorem bind_ite_tc {α β : Type} (c : Prop) [Decidable c] (a b : Result α) (k : α → Result β) :
    Bind.bind (if c then a else b) k = if c then Bind.bind a k else Bind.bind b k := by
  split <;> rfl

theorem bne_eq_decide {ty : Std.UScalarTy} (a b : Std.UScalar ty) : (a != b) = decide (a.val ≠ b.val) := by
  rw [Bool.eq_iff_iff]
  simp [bne_iff_ne, UScalar.eq_equiv]

/-- The comparisons of a function's body as statements about numbers, before `step*` splits on them. -/
macro "ofp_pre" : tactic =>
  `(tactic| try simp only [bne_eq_decide, decide_eq_true_eq, ge_iff_le, gt_iff_lt, UScalar.le_equiv, UScalar.lt_equiv, Slice.len_val])

/-- A computation that is an `if` with two results, bound and used after: the rest goes inside both branches. -/
macro "ofp_binds" : tactic =>
  `(tactic| all_goals (try simp only [bind_ite_std, bind_ite_tc, Aeneas.Std.bind_ok, Aeneas.Std.bind_tc_ok]))

@[simp] theorem rel_ok_good {α β : Type} (R : α → β → Prop) (a : α) (b : β) :
    Spec.Rel R (core.result.Result.Ok a) (Model.Out.good b) ↔ R a b :=
  ⟨fun h => by cases h; assumption, Spec.Rel.ok⟩

@[simp] theorem rel_err_bad {α β : Type} (R : α → β → Prop) (e : error.FrameError) (m : Model.Err) :
    Spec.Rel R (core.result.Result.Err e) (Model.Out.bad m : Model.Out β) ↔ Spec.errOf e = some m :=
  ⟨fun h => by cases h; assumption, Spec.Rel.err⟩

@[simp] theorem rel_ok_bad {α β : Type} (R : α → β → Prop) (a : α) (m : Model.Err) :
    ¬ Spec.Rel R (core.result.Result.Ok a) (Model.Out.bad m : Model.Out β) := fun h => by cases h

@[simp] theorem rel_err_good {α β : Type} (R : α → β → Prop) (e : error.FrameError) (b : β) :
    ¬ Spec.Rel R (core.result.Result.Err e) (Model.Out.good b) := fun h => by cases h

theorem bne_iff_val {ty : Std.UScalarTy} (a b : Std.UScalar ty) : (a != b) = true ↔ a.val ≠ b.val := by
  simp [bne_iff_ne, UScalar.eq_equiv]

theorem not_bne_iff_val {ty : Std.UScalarTy} (a b : Std.UScalar ty) : ¬ (a != b) = true ↔ a.val = b.val := by
  rw [bne_iff_val]; simp

theorem modeOf_sender (m : types.Mode) : Spec.modeOf m = Model.Mode.sender ↔ m = types.Mode.Sender := by
  cases m <;> simp [Spec.modeOf]

theorem modeOf_proof (m : types.Mode) : Spec.modeOf m = Model.Mode.proof ↔ m = types.Mode.Proof := by
  cases m <;> simp [Spec.modeOf]

theorem modeOf_verify (m : types.Mode) : Spec.modeOf m = Model.Mode.verify ↔ m = types.Mode.Verify := by
  cases m <;> simp [Spec.modeOf]

theorem atomic_val : consts.ATOMIC_BATCH_FLAG.val = 4 := by
  unfold consts.ATOMIC_BATCH_FLAG
  simp

theorem take_set_succ {α : Type} : ∀ (us : List α) (d : Nat) (x : α), d < us.length → (us.set d x).take (d + 1) = us.take d ++ [x]
  | u :: us, 0, x, _ => by simp
  | u :: us, d + 1, x, h => by
    simp only [List.set_cons_succ, List.take_succ_cons, List.cons_append]
    rw [take_set_succ us d x (by simpa using h)]
  | [], d, x, h => by simp at h

theorem used_step (us : Std.Array frameloop.FrameUsed 64#usize) (done : Nat) (hlt : done < 64) (i : Std.Usize) (hi : i.val = done)
    (x : frameloop.FrameUsed) :
    ((us.set i x).val.take (done + 1)).map (fun u => (Spec.statusOf u.status, u.gas_used.val)) =
      (us.val.take done).map (fun u => (Spec.statusOf u.status, u.gas_used.val)) ++ [(Spec.statusOf x.status, x.gas_used.val)] := by
  have hl : us.val.length = 64 := by simp
  rw [Array.set_val_eq, hi, take_set_succ _ _ _ (by omega)]
  simp

@[simp] theorem take_set_succ' {α : Type} (l : List α) (d : Nat) (x : α) (h : d < l.length) :
    (l.set d x).take (d + 1) = l.take d ++ [x] := take_set_succ l d x h

theorem LoopRel_iff (s : frameloop.FrameLoop) (m : Model.Loop) :
    Spec.LoopRel s m ↔ (Spec.appr s.approval = m.approval ∧ Spec.appr s.entry_approval = m.entry ∧ s.batch_open = m.batchOpen ∧
      s.batch_first.val = m.batchFirst ∧ s.skipping = m.skipping ∧ s.done.val = m.done ∧ s.done.val ≤ 64 ∧
      m.used = (s.used.val.take s.done.val).map fun u => (Spec.statusOf u.status, u.gas_used.val)) :=
  ⟨fun h => ⟨h.hApproval, h.hEntry, h.hOpen, h.hFirst, h.hSkipping, h.hDone, h.hLe, h.hUsed⟩,
   fun ⟨a, b, c, d, e, f, g, h⟩ => ⟨a, b, c, d, e, f, g, h⟩⟩

/-! ## `approve` -/

theorem u8_not_val (x : Std.U8) : (~~~x).val = 255 - x.val := by
  have h : (~~~x).val = (~~~x.bv).toNat := by rw [← UScalar.bv_toNat, UScalar.bv_not]
  rw [h, BitVec.toNat_not]
  simp [UScalarTy.U8_numBits_eq]

theorem scope_mask_val : consts.APPROVE_SCOPE_MASK.val = 3 := by
  unfold consts.APPROVE_SCOPE_MASK
  simp

theorem new_account_gas_val : consts.NEW_ACCOUNT_GAS.val = 25000 := by
  unfold consts.NEW_ACCOUNT_GAS
  simp

theorem cast8_val (s : Std.U64) : (UScalar.cast .U8 s).val = s.val % 2 ^ 8 := by
  simp [UScalar.cast_val_eq, UScalarTy.U8_numBits_eq]

theorem scope_facts (s : Std.U64) (flags : Std.U8) (sv : Nat) (scope allowed i1 i2 : Std.U8) (hsv : s.val = sv) (h255 : s.val ≤ 255)
    (hsc : scope = UScalar.cast .U8 s) (hal : allowed.val = (flags &&& consts.APPROVE_SCOPE_MASK).val) (h1 : i1 = ~~~allowed)
    (h2 : i2.val = (scope &&& i1).val) :
    scope.val = sv ∧ i2.val = sv &&& (255 - (flags.val &&& 3)) := by
  have hscv : scope.val = s.val := by
    rw [hsc, cast8_val]
    omega
  refine ⟨by omega, ?_⟩
  rw [h2, UScalar.val_and, h1, u8_not_val, hal, UScalar.val_and, scope_mask_val, hscv, hsv]

set_option maxHeartbeats 4000000 in
theorem approve_spec (cur : approve.Approval) (i : approve.ApproveInput) :
    approve.approve cur i ⦃ r => Spec.approveOut r = Model.decideApprove (Spec.appr cur) (Spec.approveIn i) ⦄ := by
  unfold approve.approve
  step*
  all_goals (try (obtain ⟨hsv, hi2v⟩ := scope_facts s i.frame_flags (Spec.val i.scope) scope allowed i1 i2
    (o_post1 s ‹o = some s›) (by scalar_tac) scope_post allowed_post i1_post i2_post))
  all_goals (try simp only [bind_ite_std, bind_ite_tc, Aeneas.Std.bind_ok, Aeneas.Std.bind_tc_ok])
  all_goals (try (repeat' split))
  all_goals (try step*)
  all_goals (try simp only [WP.spec_ok])
  all_goals (simp only [Spec.approveOut, Model.decideApprove, Spec.appr, Spec.approveIn])
  all_goals (simp_all [bne_eq_decide, UScalar.eq_equiv, UScalar.le_equiv, new_account_gas_val])

/-! ## The frame loop -/

theorem frame_loop_new_spec : frameloop.FrameLoop.new ⦃ s => Spec.LoopRel s Model.Loop.new ⦄ := by
  unfold frameloop.FrameLoop.new
  simp only [WP.spec_ok]
  refine ⟨?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_⟩ <;> simp [Spec.appr, Model.Loop.new, Array.repeat_val]

theorem set_approval_spec (s : frameloop.FrameLoop) (m : Model.Loop) (a : approve.Approval) (hs : Spec.LoopRel s m) :
    frameloop.FrameLoop.set_approval s a ⦃ s' => Spec.LoopRel s' (m.setApproval (Spec.appr a)) ⦄ := by
  obtain ⟨hA, hE, hO, hF, hS, hD, hLe, hU⟩ := hs
  unfold frameloop.FrameLoop.set_approval
  simp only [WP.spec_ok]
  refine ⟨?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_⟩ <;> simp_all [Model.Loop.setApproval]

theorem finish_spec (s : frameloop.FrameLoop) (m : Model.Loop) (hs : Spec.appr s.approval = m.approval) :
    frameloop.FrameLoop.finish s ⦃ r =>
      Spec.Rel (fun (p : Array Std.U8 20#usize) (q : Model.Addr) => Spec.addr p = q) r (Model.Loop.finish m) ⦄ := by
  unfold frameloop.FrameLoop.finish
  rcases hp : s.approval.payer with _ | p
  · simp only [WP.spec_ok]
    have hn : m.approval.payer = none := by
      rw [← hs]; simp [Spec.appr, hp]
    have hm : Model.Loop.finish m = Model.Out.bad Model.Err.noPayer := by
      simp [Model.Loop.finish, hn]
    rw [hm]
    exact Spec.Rel.err rfl
  · simp only [WP.spec_ok]
    have hn : m.approval.payer = some (Spec.addr p) := by
      rw [← hs]; simp [Spec.appr, hp]
    have hm : Model.Loop.finish m = Model.Out.good (Spec.addr p) := by
      simp [Model.Loop.finish, hn]
    rw [hm]
    exact Spec.Rel.ok rfl

@[step] theorem count_spec {D : Type} (tx : types.FrameTx D) :
    types.FrameTx.count tx ⦃ n => n.val = min tx.n_frames.val 64 ⦄ := by
  unfold types.FrameTx.count
  step*
  all_goals (first | (simp_all [UScalar.lt_equiv]; omega) | (simp_all [UScalar.lt_equiv]; done) | skip)

@[step] theorem frames_spec {D : Type} (tx : types.FrameTx D) :
    types.FrameTx.impl.frames tx ⦃ s => s.val = tx.frames.val.take (min tx.n_frames.val 64) ∧ s.length = min tx.n_frames.val 64 ⦄ := by
  unfold types.FrameTx.impl.frames
  step*
  all_goals (first | (simp_all; done) | skip)

@[step] theorem mode_eq_spec (a b : types.Mode) :
    types.Mode.Insts.CoreCmpPartialEqMode.eq a b ⦃ r => r = true ↔ a = b ⦄ := by
  unfold types.Mode.Insts.CoreCmpPartialEqMode.eq
  cases a <;> cases b <;> simp [WP.spec_ok, read_discriminant, types.Mode.read_discriminant]

@[step] theorem result_eq_spec (a b : frameloop.FrameResult) :
    frameloop.FrameResult.Insts.CoreCmpPartialEqFrameResult.eq a b ⦃ r => r = true ↔ a = b ⦄ := by
  unfold frameloop.FrameResult.Insts.CoreCmpPartialEqFrameResult.eq
  cases a <;> cases b <;> simp [WP.spec_ok, read_discriminant, frameloop.FrameResult.read_discriminant]

set_option maxHeartbeats 4000000 in
theorem begin_frame_spec {D : Type} (s : frameloop.FrameLoop) (m : Model.Loop) (tx : types.FrameTx D) (fl : List Model.Frame)
    (i : Std.Usize) (hs : Spec.LoopRel s m) (hf : Spec.FramesRel tx fl) :
    frameloop.FrameLoop.begin_frame s tx i ⦃ r =>
      Spec.Rel (fun b (q : Model.Begin × Model.Loop) => Spec.beginOf b = q.1 ∧ Spec.LoopRel r.2 q.2) r.1 (Model.beginFrame fl m i.val) ⦄ := by
  obtain ⟨hA, hE, hO, hF, hS, hD, hLe, hU⟩ := hs
  obtain ⟨hl, hfr⟩ := hf
  have hused64 : s.used.val.length = 64 := by simp
  have hAs : s.approval.sender_approved = m.approval.senderApproved := by rw [← hA]; rfl
  by_cases hlt : i.val < fl.length
  · obtain ⟨g, hg⟩ : ∃ g, fl[i.val]? = some g := ⟨fl[i.val], List.getElem?_eq_getElem hlt⟩
    obtain ⟨fr, hfr1, hm, hfl, hex⟩ := hfr i.val g hg
    have hmS : fr.mode = types.Mode.Sender ↔ g.mode = Model.Mode.sender := by
      rw [← hm]; exact (modeOf_sender _).symm
    have hlt64 : i.val < 64 := by omega
    by_cases hid : i.val = s.done.val
    · have hid' : i.val = m.done := by rw [hid]; exact hD
      simp only [Model.beginFrame, hg]
      unfold frameloop.FrameLoop.begin_frame
      step*
      ofp_binds
      all_goals (try step*)
      ofp_binds
      all_goals (try step*)
      all_goals (try (subst index_mut_back_post))
      all_goals (first
        | (exfalso; exact absurd ‹(i != s.done) = true› (by simp [bne_eq_decide, hid]))
        | (exfalso; scalar_tac)
        | (simp_all [LoopRel_iff, Spec.beginOf, Spec.errOf, Spec.statusOf, bne_eq_decide, Model.atomicFlag, UScalar.val_and, atomic_val, Array.set_val_eq]))
    · have hid' : i.val ≠ m.done := by rw [hD] at *; exact hid
      simp only [Model.beginFrame, hg]
      unfold frameloop.FrameLoop.begin_frame
      step*
      all_goals (first
        | (exfalso; exact ‹¬(i != s.done) = true› (by simp [bne_eq_decide, hid]))
        | (simp_all [LoopRel_iff, Spec.beginOf, Spec.errOf, bne_eq_decide]))
  · have hn : fl[i.val]? = none := List.getElem?_eq_none (by omega)
    simp only [Model.beginFrame, hn]
    unfold frameloop.FrameLoop.begin_frame
    step*
    all_goals (first
      | (exfalso; scalar_tac)
      | (simp_all [LoopRel_iff, Spec.beginOf, Spec.errOf, bne_eq_decide]))

set_option maxHeartbeats 4000000 in
theorem end_frame_spec {D : Type} (s : frameloop.FrameLoop) (m : Model.Loop) (tx : types.FrameTx D) (fl : List Model.Frame)
    (i : Std.Usize) (result : frameloop.FrameResult) (gas : Std.U64) (hs : Spec.LoopRel s m) (hf : Spec.FramesRel tx fl) :
    frameloop.FrameLoop.end_frame s tx i result gas ⦃ r =>
      Spec.Rel (fun e (q : Model.End × Model.Loop) => Spec.endOf e = q.1 ∧ Spec.LoopRel r.2 q.2) r.1
        (Model.endFrame fl m i.val (Spec.resultOk result) gas.val) ⦄ := by
  obtain ⟨hA, hE, hO, hF, hS, hD, hLe, hU⟩ := hs
  obtain ⟨hl, hfr⟩ := hf
  have hused64 : s.used.val.length = 64 := by simp
  have hAs : s.approval.sender_approved = m.approval.senderApproved := by rw [← hA]; rfl
  cases result
  all_goals (
  by_cases hlt : i.val < fl.length
  · obtain ⟨g, hg⟩ : ∃ g, fl[i.val]? = some g := ⟨fl[i.val], List.getElem?_eq_getElem hlt⟩
    obtain ⟨fr, hfr1, hm, hfl, hex⟩ := hfr i.val g hg
    have hmP : fr.mode = types.Mode.Proof ↔ g.mode = Model.Mode.proof := by
      rw [← hm]; exact (modeOf_proof _).symm
    have hmV : fr.mode = types.Mode.Verify ↔ g.mode = Model.Mode.verify := by
      rw [← hm]; exact (modeOf_verify _).symm
    have hlt64 : i.val < 64 := by omega
    by_cases hid : i.val = s.done.val
    · have hid' : i.val = m.done := by rw [hid]; exact hD
      simp only [Model.endFrame, hg]
      unfold frameloop.FrameLoop.end_frame
      step*
      ofp_binds
      all_goals (try step*)
      ofp_binds
      all_goals (try step*)
      ofp_binds
      all_goals (try step*)
      all_goals (try (subst index_mut_back_post))
      all_goals (first
        | (exfalso; exact absurd ‹(i != s.done) = true› (by simp [bne_eq_decide, hid]))
        | (simp_all [LoopRel_iff, Spec.endOf, Spec.errOf, Spec.resultOk, Spec.statusOf, bne_eq_decide, Model.atomicFlag, UScalar.val_and, atomic_val, Array.set_val_eq])
        | (exfalso; scalar_tac))
    · have hid' : i.val ≠ m.done := by rw [hD] at *; exact hid
      simp only [Model.endFrame, hg]
      unfold frameloop.FrameLoop.end_frame
      step*
      all_goals (first
        | (exfalso; exact ‹¬(i != s.done) = true› (by simp [bne_eq_decide, hid]))
        | (simp_all [LoopRel_iff, Spec.endOf, Spec.errOf, bne_eq_decide]))
  · have hn : fl[i.val]? = none := List.getElem?_eq_none (by omega)
    simp only [Model.endFrame, hn]
    unfold frameloop.FrameLoop.end_frame
    step*
    all_goals (first
      | (exfalso; scalar_tac)
      | (simp_all [LoopRel_iff, Spec.endOf, Spec.errOf, bne_eq_decide])))

/-! ## The verifier's check -/

@[step] theorem proof_len_spec (v : verifier.Verifier) :
    verifier.proof_len v ⦃ n => n.val = (Spec.level v).proofLen ⦄ := by
  cases v <;> simp [verifier.proof_len, Spec.level, Model.Level.proofLen, consts.PROOF_LEN_65, consts.PROOF_LEN_87, WP.spec_ok]

@[step] theorem key_len_spec (v : verifier.Verifier) :
    verifier.key_len v ⦃ n => n.val = (Spec.level v).keyLen ⦄ := by
  cases v <;> simp [verifier.key_len, Spec.level, Model.Level.keyLen, WP.spec_ok]

theorem bytes_arr_eq {n : Std.Usize} (a b : Std.Array Std.U8 n) : Spec.bytes a.val = Spec.bytes b.val ↔ a = b :=
  ⟨fun h => Aeneas.Std.Array.ext _ _ (bytes_inj _ _ h), fun h => by rw [h]⟩

set_option maxHeartbeats 4000000 in
theorem check_spec {E : Type} (inst : verifier.Crypto E) (e : E) (k : Model.Crypto)
    (hk : ∀ d : Slice Std.U8, inst.keccak e d ⦃ w => Spec.bytes w.val = k.keccak (Spec.bytes d.val) ⦄)
    (hm : ∀ (v : verifier.Verifier) (pk sg : Slice Std.U8) (msg : Array Std.U8 32#usize),
      inst.mldsa e v pk sg msg ⦃ b => b = k.mldsa (Spec.level v) (Spec.bytes pk.val) (Spec.bytes sg.val) (Spec.bytes msg.val) ⦄)
    (v : verifier.Verifier) (key msg : Array Std.U8 32#usize) (proof : Slice Std.U8) (ga g : Std.U64) :
    verifier.check inst e v key msg proof ga g ⦃ r =>
      r = Model.checkClaim k (Spec.level v) (Spec.bytes key.val) (Spec.bytes msg.val) (Spec.bytes proof.val) ga.val g.val ⦄ := by
  cases v
  all_goals (
    unfold verifier.check
    step*
    all_goals (first
      | (have hbk : ¬ Spec.bytes a.val = Spec.bytes key.val := by
           rw [bytes_arr_eq]; exact b_post.mp ‹b = true›
         rw [a_post, pk_post2] at hbk
         simp_all [Model.checkClaim, Spec.level, Model.Level.proofLen, Model.Level.keyLen, Spec.bytes, List.map_take, List.map_drop,
           bne_eq_decide, UScalar.lt_equiv, Slice.len_val, bytes_arr_eq]
         done)
      | (simp_all [Model.checkClaim, Spec.level, Model.Level.proofLen, Model.Level.keyLen, Spec.bytes, List.map_take, List.map_drop,
           bne_eq_decide, UScalar.lt_equiv, Slice.len_val, bytes_arr_eq])))

/-! ## `settle` -/

/-- What each frame left of its limit, added up, over the limits and the uses as numbers. -/
def lo : List Nat → List Nat → Nat
  | e :: es, u :: us => (e - u) + lo es us
  | _, _ => 0

theorem leftOver_eq_lo : ∀ (fl : List Model.Frame) (U : List Nat), Model.leftOver fl U = lo (fl.map (·.execLimit)) U
  | f :: fl, u :: U => by simp [Model.leftOver, lo, leftOver_eq_lo fl U]
  | [], _ => by simp [Model.leftOver, lo]
  | _ :: _, [] => by simp [Model.leftOver, lo]

theorem lo_step : ∀ (j : Nat) (E U : List Nat) (e u : Nat), E[j]? = some e → U[j]? = some u →
    lo (E.take (j + 1)) (U.take (j + 1)) = lo (E.take j) (U.take j) + (e - u)
  | 0, e0 :: E, u0 :: U, e, u, he, hu => by
    simp at he hu
    subst he
    subst hu
    simp [lo]
  | j + 1, e0 :: E, u0 :: U, e, u, he, hu => by
    simp only [List.getElem?_cons_succ] at he hu
    have ih := lo_step j E U e u he hu
    simp only [List.take_succ_cons, lo]
    rw [ih]
    omega
  | _, [], _, e, u, he, hu => by simp at he
  | _, _ :: _, [], e, u, he, hu => by simp at hu

theorem E_get {D : Type} (frames : Std.Array (types.Frame D) 64#usize) (count j : Nat) (hj : j < count) (hc : count ≤ 64) (f : types.Frame D)
    (hf : frames.val[j]? = some f) :
    ((frames.val.take count).map fun f => f.exec_limit.val)[j]? = some f.exec_limit.val := by
  simp [List.getElem?_map, List.getElem?_take, hj, hf]

theorem left_over_loop_spec {D : Type} (frames : Std.Array (types.Frame D) 64#usize) (count : Std.Usize) (used : Slice frameloop.FrameUsed)
    (hcount : count.val ≤ 64) (hused : used.val.length = count.val)
    (left_sum : Std.U128) (i : Std.Usize) (hi : i.val ≤ count.val)
    (hs : left_sum.val = lo (((frames.val.take count.val).map fun f => f.exec_limit.val).take i.val)
      ((used.val.map fun u => u.gas_used.val).take i.val))
    (hb : left_sum.val ≤ i.val * (2 ^ 64 - 1)) :
    fees.left_over_loop frames count used left_sum i ⦃ r =>
      r.val = lo ((frames.val.take count.val).map fun f => f.exec_limit.val) (used.val.map fun u => u.gas_used.val) ⦄ := by
  have hfl : frames.val.length = 64 := by simp
  have hE : ((frames.val.take count.val).map fun f => f.exec_limit.val).length = count.val := by simp [hfl]; omega
  have hU : (used.val.map fun u => u.gas_used.val).length = count.val := by simp [hused]
  unfold fees.left_over_loop
  apply loop.spec_decr_nat (fun (p : Std.U128 × Std.Usize) => count.val - p.2.val)
    (fun (p : Std.U128 × Std.Usize) => p.2.val ≤ count.val ∧ p.1.val = lo (((frames.val.take count.val).map fun f => f.exec_limit.val).take p.2.val)
        ((used.val.map fun u => u.gas_used.val).take p.2.val) ∧ p.1.val ≤ p.2.val * (2 ^ 64 - 1))
    (fun (r : Std.U128) => r.val = lo ((frames.val.take count.val).map fun f => f.exec_limit.val) (used.val.map fun u => u.gas_used.val))
  · rintro ⟨ls, j⟩ ⟨hj, hls, hlb⟩
    dsimp only at hj hls hlb ⊢
    unfold fees.left_over_loop.body
    step*
    ofp_binds
    all_goals (try step*)
    all_goals (first
      | (have hjc : j.val = count.val := by scalar_tac
         rw [hjc, List.take_of_length_le hE.le, List.take_of_length_le hU.le] at hls
         exact hls)
      | (have hf1 : frames.val[j.val]? = some f := by rw [f_post]; exact List.getElem?_eq_getElem _
         have hu1 : used.val[j.val]? = some fu := by rw [fu_post]; exact List.getElem?_eq_getElem _
         have hE1 := E_get frames count.val j.val (by scalar_tac) hcount f hf1
         have hU1 : (used.val.map fun u => u.gas_used.val)[j.val]? = some fu.gas_used.val := by simp [List.getElem?_map, hu1]
         have hstep := lo_step j.val _ _ _ _ hE1 hU1
         simp_all [cast128_val]
         scalar_tac)
      | skip)
  · exact ⟨hi, hs, hb⟩

@[step] theorem left_over_spec {D : Type} (inst : types.Data D) (frames : Std.Array (types.Frame D) 64#usize) (count : Std.Usize)
    (used : Slice frameloop.FrameUsed) (hcount : count.val ≤ 64) (hused : used.val.length = count.val) :
    fees.left_over inst frames count used ⦃ r =>
      r.val = lo ((frames.val.take count.val).map fun f => f.exec_limit.val) (used.val.map fun u => u.gas_used.val) ⦄ := by
  unfold fees.left_over
  exact left_over_loop_spec frames count used hcount hused 0#u128 0#usize (by simp) (by simp [lo]) (by simp)

theorem exec_list_eq {D : Type} (tx : types.FrameTx D) (fl : List Model.Frame) (hl : fl.length = min tx.n_frames.val 64)
    (hfr : ∀ (j : Nat) (g : Model.Frame), fl[j]? = some g →
      ∃ f : types.Frame D, tx.frames.val[j]? = some f ∧ Spec.modeOf f.mode = g.mode ∧ f.flags.val = g.flags ∧ f.exec_limit.val = g.execLimit) :
    fl.map (·.execLimit) = (tx.frames.val.take (min tx.n_frames.val 64)).map fun f => f.exec_limit.val := by
  apply List.ext_getElem?
  intro j
  rw [List.getElem?_map, List.getElem?_map, List.getElem?_take]
  by_cases hj : j < fl.length
  · obtain ⟨g, hg⟩ : ∃ g, fl[j]? = some g := ⟨fl[j], List.getElem?_eq_getElem hj⟩
    obtain ⟨fr, hfr1, _, _, hex⟩ := hfr j g hg
    have hj' : j < min tx.n_frames.val 64 := by omega
    rw [hg, if_pos hj', hfr1]
    simp [hex]
  · have hn : fl[j]? = none := List.getElem?_eq_none (by omega)
    have hj' : ¬ j < min tx.n_frames.val 64 := by omega
    rw [hn, if_neg hj']
    simp

set_option maxHeartbeats 4000000 in
theorem settle_spec {D : Type} (inst : types.Data D) (tx : types.FrameTx D) (a : anchors.Anchors) (f : fees.Fees)
    (used : Slice frameloop.FrameUsed) (refund : Std.U64) (base : u256.U256) (fl : List Model.Frame) (ma : Model.Anchors)
    (hf : Spec.FramesRel tx fl) (hst : ma.standard = a.standard_gas_limit.val) (hfl : ma.floor = a.calldata_floor.val) :
    fees.settle inst tx a f used refund base ⦃ r =>
      Spec.Rel (fun s t => Spec.settleOut s = t) r
        (Model.settleOf fl (used.val.map fun u => u.gas_used.val) ma (Spec.val f.max_cost) refund.val (Spec.val base)
          (Spec.val tx.max_priority_fee_per_gas)) ⦄ := by
  obtain ⟨hl, hfr⟩ := hf
  have hq : consts.MAX_REFUND_QUOTIENT.val = 5 := by
    unfold consts.MAX_REFUND_QUOTIENT
    simp
  unfold fees.settle
  step*
  ofp_binds
  all_goals (try step*)
  ofp_binds
  all_goals (try step*)

/-! ## The words of `verify_claim` -/

theorem take_replicate_set (wm : List Nat) (j : Nat) (hj : j < wm.length) (hj32 : j < 32) (x : Nat) (hx : wm[j]? = some x) :
    (wm.take j ++ List.replicate (32 - j) 0).set j x = wm.take (j + 1) ++ List.replicate (32 - (j + 1)) 0 := by
  have hA : (wm.take j).length = j := by simp; omega
  have h1 : wm.take (j + 1) = wm.take j ++ [x] := by rw [List.take_succ, hx]; rfl
  have h2 : List.replicate (32 - j) 0 = 0 :: List.replicate (31 - j) 0 := by
    have : 32 - j = (31 - j) + 1 := by omega
    rw [this, List.replicate_succ]
  have h3 : 32 - (j + 1) = 31 - j := by omega
  rw [h1, h3, h2, List.set_append_right _ _ (by omega)]
  simp [hA]

theorem bytes_set {n : Std.Usize} (a : Std.Array Std.U8 n) (j : Std.Usize) (x : Std.U8) :
    Spec.bytes (a.set j x).val = (Spec.bytes a.val).set j.val x.val := by
  simp [Spec.bytes, Array.set_val_eq, List.map_set]

theorem wm_get (data : List Nat) (at_ j : Nat) (x : Nat) (hj : j < 32) (hx : data[at_ + j]? = some x) :
    ((data.drop at_).take 32)[j]? = some x := by
  simp [List.getElem?_take, List.getElem?_drop, hj, hx]

theorem word_done (data : List Nat) (at_ : Nat) (j : Nat) (w : List Nat) (hj : j ≤ 32)
    (hjl : j ≤ ((data.drop at_).take 32).length)
    (hw : w = ((data.drop at_).take 32).take j ++ List.replicate (32 - j) 0)
    (hend : j = 32 ∨ data.length < at_ ∨ data.length - at_ ≤ j) :
    w = Model.wordAt data at_ := by
  have hL : j = ((data.drop at_).take 32).length := by
    simp only [List.length_take, List.length_drop] at hjl ⊢
    rcases hend with h | h | h <;> omega
  subst hw
  simp only [Model.wordAt]
  rw [List.take_of_length_le hL.ge, ← hL]

set_option maxHeartbeats 4000000 in
theorem word_at_loop_spec (data : Slice Std.U8) (at_ : Std.Usize) (w : Std.Array Std.U8 32#usize) (j : Std.Usize)
    (hj : j.val ≤ 32)
    (hjl : j.val ≤ (((Spec.bytes data.val).drop at_.val).take 32).length)
    (hw : Spec.bytes w.val = (((Spec.bytes data.val).drop at_.val).take 32).take j.val ++ List.replicate (32 - j.val) 0) :
    verifier.word_at_loop data at_ w j ⦃ r => Spec.bytes r.val = Model.wordAt (Spec.bytes data.val) at_.val ⦄ := by
  unfold verifier.word_at_loop
  apply loop.spec_decr_nat (fun (p : Std.Array Std.U8 32#usize × Std.Usize) => 32 - p.2.val)
    (fun (p : Std.Array Std.U8 32#usize × Std.Usize) => p.2.val ≤ 32 ∧ p.2.val ≤ (((Spec.bytes data.val).drop at_.val).take 32).length ∧
       Spec.bytes p.1.val = (((Spec.bytes data.val).drop at_.val).take 32).take p.2.val ++ List.replicate (32 - p.2.val) 0)
    (fun (r : Std.Array Std.U8 32#usize) => Spec.bytes r.val = Model.wordAt (Spec.bytes data.val) at_.val)
  · rintro ⟨w1, j0⟩ ⟨hj1, hjl1, hw1⟩
    dsimp only at hj1 hjl1 hw1 ⊢
    unfold verifier.word_at_loop.body
    step*
    all_goals (first
      | (have hi3 : data.val[i3.val]? = some i4 := by rw [i4_post]; exact List.getElem?_eq_getElem _
         have hx : (Spec.bytes data.val)[at_.val + j0.val]? = some i4.val := by
           rw [← i3_post]; simp [Spec.bytes, List.getElem?_map, hi3]
         have hwm := wm_get (Spec.bytes data.val) at_.val j0.val i4.val (by scalar_tac) hx
         have hL : j0.val < (((Spec.bytes data.val).drop at_.val).take 32).length := by
           simp [Spec.bytes, List.length_take, List.length_drop]; scalar_tac
         refine ⟨by scalar_tac, ?_, ?_, by scalar_tac⟩
         · simp [Spec.bytes, List.length_take, List.length_drop]; scalar_tac
         · rw [a_post, bytes_set, hw1, take_replicate_set _ _ hL (by scalar_tac) _ hwm, j1_post])
      | (apply word_done (Spec.bytes data.val) at_.val j0.val (Spec.bytes w1.val) hj1 hjl1 hw1
         first
         | exact Or.inl (by scalar_tac)
         | exact Or.inr (Or.inl (by simp [Spec.bytes]; scalar_tac))
         | exact Or.inr (Or.inr (by simp [Spec.bytes]; scalar_tac)))
      | skip)
  · exact ⟨hj, hjl, hw⟩

@[step] theorem word_at_spec (data : Slice Std.U8) (at_ : Std.Usize) :
    verifier.word_at data at_ ⦃ w => Spec.bytes w.val = Model.wordAt (Spec.bytes data.val) at_.val ⦄ := by
  unfold verifier.word_at
  apply word_at_loop_spec
  · simp
  · simp
  · simp [Spec.bytes, Array.repeat_val]


/-! ## The gas anchors -/

theorem tokens_succ (l : List Nat) (j x : Nat) (hx : l[j]? = some x) :
    Model.tokens (l.take (j + 1)) = Model.tokens (l.take j) + (if x = 0 then 1 else 4) := by
  rw [List.take_succ, hx]
  simp [Model.tokens, List.sum_append]

set_option maxHeartbeats 4000000 in
theorem tokens_in_loop_spec {D : Type} (inst : types.Data D) (toL : D → List Nat) (hd : Spec.DataLaws inst toL) (d : D) (n : Std.Usize)
    (hn : n.val ≤ (toL d).length) (t : Std.U128) (i : Std.Usize) (hi : i.val ≤ n.val)
    (ht : t.val = Model.tokens ((toL d).take i.val)) (htb : t.val ≤ 4 * i.val) :
    anchors.tokens_in_loop inst d n t i ⦃ r => r.val = Model.tokens ((toL d).take n.val) ⦄ := by
  have hd' := hd
  obtain ⟨hlen, hbyte, hprefix⟩ := hd'
  unfold anchors.tokens_in_loop
  apply loop.spec_decr_nat (fun (p : Std.U128 × Std.Usize) => n.val - p.2.val)
    (fun (p : Std.U128 × Std.Usize) => p.2.val ≤ n.val ∧ p.1.val = Model.tokens ((toL d).take p.2.val) ∧ p.1.val ≤ 4 * p.2.val)
    (fun (r : Std.U128) => r.val = Model.tokens ((toL d).take n.val))
  · rintro ⟨t1, j0⟩ ⟨hi1, ht1, htb1⟩
    dsimp only at hi1 ht1 htb1 ⊢
    unfold anchors.tokens_in_loop.body
    step*
    ofp_binds
    all_goals (try step*)
    all_goals (first
      | (have hs := tokens_succ (toL d) j0.val i2.val i2_post
         simp_all [UScalar.eq_equiv]
         omega)
      | (have hjn : j0.val = n.val := by scalar_tac
         rw [hjn] at ht1
         exact ht1)
      | skip)
  · exact ⟨hi, ht, htb⟩

@[step] theorem claim_len_spec (len : Std.Usize) : anchors.claim_len len ⦃ c => c.val = min len.val 64 ⦄ := by
  unfold anchors.claim_len
  step*
  all_goals (simp_all [UScalar.lt_equiv]; try omega)

@[step] theorem is_zero_spec (x : u256.U256) : u256.U256.is_zero x ⦃ b => b = true ↔ Spec.val x = 0 ⦄ := by
  obtain ⟨a, b, c, d, hx⟩ := u256_val x
  have hv := val_of x a b c d hx
  have h1 := u64_lt a
  have h2 := u64_lt b
  have h3 := u64_lt c
  have h4 := u64_lt d
  unfold u256.U256.is_zero
  step*
  all_goals (first | (simp_all [UScalar.eq_equiv, hx]; omega) | (simp_all [UScalar.eq_equiv, hx]; done) | skip)


set_option maxHeartbeats 4000000 in
theorem verify_claim_spec {E : Type} (inst : verifier.Crypto E) (e : E) (k : Model.Crypto)
    (hk : ∀ d : Slice Std.U8, inst.keccak e d ⦃ w => Spec.bytes w.val = k.keccak (Spec.bytes d.val) ⦄)
    (hm : ∀ (v : verifier.Verifier) (pk sg : Slice Std.U8) (msg : Array Std.U8 32#usize),
      inst.mldsa e v pk sg msg ⦃ b => b = k.mldsa (Spec.level v) (Spec.bytes pk.val) (Spec.bytes sg.val) (Spec.bytes msg.val) ⦄)
    (v : verifier.Verifier) (input : Slice Std.U8) (ga g : Std.U64) :
    verifier.verify_claim inst e v input ga g ⦃ r =>
      r = Model.verifyClaim k (Spec.level v) (Spec.bytes input.val) ga.val g.val ⦄ := by
  have hc : ∀ (key msg : Std.Array Std.U8 32#usize) (proof : Slice Std.U8),
      verifier.check inst e v key msg proof ga g ⦃ r =>
        r = Model.checkClaim k (Spec.level v) (Spec.bytes key.val) (Spec.bytes msg.val) (Spec.bytes proof.val) ga.val g.val ⦄ :=
    fun key msg proof => check_spec inst e k hk hm v key msg proof ga g
  unfold verifier.verify_claim
  step*
  all_goals (simp_all [Model.verifyClaim, Spec.bytes, List.map_take, List.map_drop, UScalar.lt_equiv, Slice.len_val])


theorem tokens_in_spec {D : Type} (inst : types.Data D) (toL : D → List Nat) (hd : Spec.DataLaws inst toL) (d : D) (n : Std.Usize)
    (hn : n.val ≤ (toL d).length) :
    anchors.tokens_in inst d n ⦃ r => r.val = Model.tokens ((toL d).take n.val) ⦄ := by
  unfold anchors.tokens_in
  exact tokens_in_loop_spec inst toL hd d n hn 0#u128 0#usize (by simp) (by simp [Model.tokens]) (by simp)

theorem value_cost_spec {D : Type} (toL : D → List Nat) (f : types.Frame D) (g : Model.Frame) (sender : Std.Array Std.U8 20#usize)
    (hr : Spec.FrameRel toL f g) :
    anchors.value_cost f sender ⦃ v => v.val = Model.valueCost g (Spec.addr sender) ⦄ := by
  obtain ⟨hMode, hFlags, hTarget, hExec, hState, hValue, hData⟩ := hr
  unfold anchors.value_cost
  step*

@[step] theorem narrow_spec (v : Std.U128) :
    anchors.narrow v ⦃ r => (v.val < 2 ^ 64 → ∃ x, r = core.result.Result.Ok x ∧ x.val = v.val) ∧
      (2 ^ 64 ≤ v.val → r = core.result.Result.Err error.FrameError.Overflow) ⦄ := by
  unfold anchors.narrow
  step*


theorem sum_take_succ {α : Type} (l : List α) (F : α → Nat) (j : Nat) (g : α) (hg : l[j]? = some g) :
    ((l.take (j + 1)).map F).sum = ((l.take j).map F).sum + F g := by
  rw [List.take_succ, hg]
  simp [List.sum_append]

set_option maxHeartbeats 4000000 in
theorem wide_over_loop_spec {D : Type} (inst : types.Data D) (toL : D → List Nat) (hd : Spec.DataLaws inst toL)
    (frames : Std.Array (types.Frame D) 64#usize) (count : Std.Usize) (sender : Std.Array Std.U8 20#usize) (fl : List Model.Frame)
    (hcount : count.val ≤ 64) (hlen : fl.length = count.val)
    (hfr : ∀ (j : Nat) (g : Model.Frame), fl[j]? = some g → ∃ f : types.Frame D, frames.val[j]? = some f ∧ Spec.FrameRel toL f g)
    (dw db va es : Std.U128) (i : Std.Usize) (hi : i.val ≤ count.val)
    (hdw : dw.val = ((fl.take i.val).map Model.weight).sum)
    (hdb : db.val = ((fl.take i.val).map fun f => f.data.length).sum)
    (hva : va.val = ((fl.take i.val).map fun f => Model.valueCost f (Spec.addr sender)).sum)
    (hes : es.val = ((fl.take i.val).map fun f => f.execLimit).sum)
    (bdw : dw.val ≤ i.val * 2 ^ 66) (bdb : db.val ≤ i.val * 2 ^ 64) (bva : va.val ≤ i.val * 6000) (bes : es.val ≤ i.val * 2 ^ 64) :
    anchors.wide_over_loop inst frames count sender dw db va es i ⦃ r =>
      r.1.val = (fl.map Model.weight).sum ∧ r.2.1.val = (fl.map fun f => f.data.length).sum ∧
      r.2.2.1.val = (fl.map fun f => Model.valueCost f (Spec.addr sender)).sum ∧ r.2.2.2.val = (fl.map fun f => f.execLimit).sum ⦄ := by
  have hd' := hd
  obtain ⟨hlen', hbyte, hprefix⟩ := hd'
  unfold anchors.wide_over_loop
  apply loop.spec_decr_nat (fun (p : Std.U128 × Std.U128 × Std.U128 × Std.U128 × Std.Usize) => count.val - p.2.2.2.2.val)
    (fun (p : Std.U128 × Std.U128 × Std.U128 × Std.U128 × Std.Usize) => p.2.2.2.2.val ≤ count.val ∧
      p.1.val = ((fl.take p.2.2.2.2.val).map Model.weight).sum ∧
      p.2.1.val = ((fl.take p.2.2.2.2.val).map fun f => f.data.length).sum ∧
      p.2.2.1.val = ((fl.take p.2.2.2.2.val).map fun f => Model.valueCost f (Spec.addr sender)).sum ∧
      p.2.2.2.1.val = ((fl.take p.2.2.2.2.val).map fun f => f.execLimit).sum ∧
      p.1.val ≤ p.2.2.2.2.val * 2 ^ 66 ∧ p.2.1.val ≤ p.2.2.2.2.val * 2 ^ 64 ∧ p.2.2.1.val ≤ p.2.2.2.2.val * 6000 ∧
      p.2.2.2.1.val ≤ p.2.2.2.2.val * 2 ^ 64)
    (fun (r : Std.U128 × Std.U128 × Std.U128 × Std.U128) =>
      r.1.val = (fl.map Model.weight).sum ∧ r.2.1.val = (fl.map fun f => f.data.length).sum ∧
      r.2.2.1.val = (fl.map fun f => Model.valueCost f (Spec.addr sender)).sum ∧ r.2.2.2.val = (fl.map fun f => f.execLimit).sum)
  · rintro ⟨dw1, db1, va1, es1, j0⟩ ⟨hj0, h1, h2, h3, h4, b1, b2, b3, b4⟩
    dsimp only at hj0 h1 h2 h3 h4 b1 b2 b3 b4 ⊢
    unfold anchors.wide_over_loop.body
    step*
  · exact ⟨hi, hdw, hdb, hva, hes, bdw, bdb, bva, bes⟩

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

theorem check_start_refines {D : Type} (tx : types.FrameTx D) (chain_id sender_nonce : Std.U64) :
    anchors.check_start tx chain_id sender_nonce ⦃ r =>
      Spec.Rel (fun _ _ => True) r (Model.checkStart (Spec.val tx.chain_id) tx.nonce.val chain_id.val sender_nonce.val) ⦄ :=
  Proof.check_start_spec tx chain_id sender_nonce

theorem approve_refines (cur : approve.Approval) (i : approve.ApproveInput) :
    approve.approve cur i ⦃ r => Spec.approveOut r = Model.decideApprove (Spec.appr cur) (Spec.approveIn i) ⦄ :=
  Proof.approve_spec cur i

theorem frame_loop_new_refines : frameloop.FrameLoop.new ⦃ s => Spec.LoopRel s Model.Loop.new ⦄ :=
  Proof.frame_loop_new_spec

theorem set_approval_refines (s : frameloop.FrameLoop) (m : Model.Loop) (a : approve.Approval) (hs : Spec.LoopRel s m) :
    frameloop.FrameLoop.set_approval s a ⦃ s' => Spec.LoopRel s' (m.setApproval (Spec.appr a)) ⦄ :=
  Proof.set_approval_spec s m a hs

theorem finish_refines (s : frameloop.FrameLoop) (m : Model.Loop) (hs : Spec.appr s.approval = m.approval) :
    frameloop.FrameLoop.finish s ⦃ r =>
      Spec.Rel (fun (p : Array Std.U8 20#usize) (q : Model.Addr) => Spec.addr p = q) r (Model.Loop.finish m) ⦄ :=
  Proof.finish_spec s m hs

theorem begin_frame_refines {D : Type} (s : frameloop.FrameLoop) (m : Model.Loop) (tx : types.FrameTx D) (fl : List Model.Frame)
    (i : Std.Usize) (hs : Spec.LoopRel s m) (hf : Spec.FramesRel tx fl) :
    frameloop.FrameLoop.begin_frame s tx i ⦃ r =>
      Spec.Rel (fun b (q : Model.Begin × Model.Loop) => Spec.beginOf b = q.1 ∧ Spec.LoopRel r.2 q.2) r.1 (Model.beginFrame fl m i.val) ⦄ :=
  Proof.begin_frame_spec s m tx fl i hs hf

theorem end_frame_refines {D : Type} (s : frameloop.FrameLoop) (m : Model.Loop) (tx : types.FrameTx D) (fl : List Model.Frame)
    (i : Std.Usize) (result : frameloop.FrameResult) (gas : Std.U64) (hs : Spec.LoopRel s m) (hf : Spec.FramesRel tx fl) :
    frameloop.FrameLoop.end_frame s tx i result gas ⦃ r =>
      Spec.Rel (fun e (q : Model.End × Model.Loop) => Spec.endOf e = q.1 ∧ Spec.LoopRel r.2 q.2) r.1
        (Model.endFrame fl m i.val (Spec.resultOk result) gas.val) ⦄ :=
  Proof.end_frame_spec s m tx fl i result gas hs hf

theorem verifier_check_refines {E : Type} (inst : verifier.Crypto E) (e : E) (k : Model.Crypto)
    (hk : ∀ d : Slice Std.U8, inst.keccak e d ⦃ w => Spec.bytes w.val = k.keccak (Spec.bytes d.val) ⦄)
    (hm : ∀ (v : verifier.Verifier) (pk sg : Slice Std.U8) (msg : Array Std.U8 32#usize),
      inst.mldsa e v pk sg msg ⦃ b => b = k.mldsa (Spec.level v) (Spec.bytes pk.val) (Spec.bytes sg.val) (Spec.bytes msg.val) ⦄)
    (v : verifier.Verifier) (key msg : Array Std.U8 32#usize) (proof : Slice Std.U8) (ga g : Std.U64) :
    verifier.check inst e v key msg proof ga g ⦃ r =>
      r = Model.checkClaim k (Spec.level v) (Spec.bytes key.val) (Spec.bytes msg.val) (Spec.bytes proof.val) ga.val g.val ⦄ :=
  Proof.check_spec inst e k hk hm v key msg proof ga g

end ostia_frames_proved
