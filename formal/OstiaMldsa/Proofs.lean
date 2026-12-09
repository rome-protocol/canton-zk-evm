-- Needs no review: what is proven is stated in Challenge.lean, which is pinned. `lake comparator` (formal/comparator.json) builds this file
-- only in its sandbox, and accepts it only if each of the twelve theorems at the end has exactly the statement it has in Challenge.lean (as a
-- kernel term), rests on no axiom but propext, Classical.choice and Quot.sound, and passes the kernel (formal/README.md, "How the statements
-- are checked"). Nothing declared here changes how Challenge.lean reads: the two are never loaded together.
import OstiaMldsa.Spec
open Aeneas Aeneas.Std Result

namespace ostia_mldsa.Proof

theorem sizes_a (addr : Std.U8) :
    (addr.val = 18 ∧ sizes addr = ok (some (PK44, SIG44))) ∨
    (addr.val = 19 ∧ sizes addr = ok (some (PK65, SIG65))) ∨
    (addr.val = 20 ∧ sizes addr = ok (some (PK87, SIG87))) ∨
    (addr.val ≠ 18 ∧ addr.val ≠ 19 ∧ addr.val ≠ 20 ∧ sizes addr = ok none) := by
  unfold sizes
  split
  · left; exact ⟨rfl, rfl⟩
  · right; left; exact ⟨rfl, rfl⟩
  · right; right; left; exact ⟨rfl, rfl⟩
  · rename_i h1 h2 h3
    right; right; right
    refine ⟨?_, ?_, ?_, rfl⟩
    · intro h; apply h1
      rw [UScalar.eq_equiv, h]; rfl
    · intro h; apply h2
      rw [UScalar.eq_equiv, h]; rfl
    · intro h; apply h3
      rw [UScalar.eq_equiv, h]; rfl

theorem base_a (addr : Std.U8) (s : Settings) :
    (addr.val = 18 ∧ base addr s = ok (some s.base44)) ∨
    (addr.val = 19 ∧ base addr s = ok (some s.base65)) ∨
    (addr.val = 20 ∧ ∃ l, s.l87 = some l ∧ base addr s = ok (some l.base87)) ∨
    (addr.val = 20 ∧ s.l87 = none ∧ base addr s = ok none) ∨
    (addr.val ≠ 18 ∧ addr.val ≠ 19 ∧ addr.val ≠ 20 ∧ base addr s = ok none) := by
  unfold base
  split
  · left; exact ⟨rfl, rfl⟩
  · right; left; exact ⟨rfl, rfl⟩
  · split
    · rename_i hl
      right; right; right; left; exact ⟨rfl, hl, rfl⟩
    · rename_i l hl
      right; right; left; exact ⟨rfl, l, hl, rfl⟩
  · rename_i h1 h2 h3
    right; right; right; right
    refine ⟨?_, ?_, ?_, rfl⟩
    · intro h; apply h1
      rw [UScalar.eq_equiv, h]; rfl
    · intro h; apply h2
      rw [UScalar.eq_equiv, h]; rfl
    · intro h; apply h3
      rw [UScalar.eq_equiv, h]; rfl

/-- The five cases of an address and settings, with what `sizes` and `base` return in each. -/
theorem cases_a (addr : Std.U8) (s : Settings) :
    (addr.val = 18 ∧ sizes addr = ok (some (PK44, SIG44)) ∧ base addr s = ok (some s.base44)) ∨
    (addr.val = 19 ∧ sizes addr = ok (some (PK65, SIG65)) ∧ base addr s = ok (some s.base65)) ∨
    (addr.val = 20 ∧ sizes addr = ok (some (PK87, SIG87)) ∧ ∃ l, s.l87 = some l ∧ base addr s = ok (some l.base87)) ∨
    (addr.val = 20 ∧ sizes addr = ok (some (PK87, SIG87)) ∧ s.l87 = none ∧ base addr s = ok none) ∨
    (addr.val ≠ 18 ∧ addr.val ≠ 19 ∧ addr.val ≠ 20 ∧ sizes addr = ok none ∧ base addr s = ok none) := by
  rcases sizes_a addr with ⟨h, hs⟩ | ⟨h, hs⟩ | ⟨h, hs⟩ | ⟨h1, h2, h3, hs⟩ <;>
  rcases base_a addr s with ⟨h', hb⟩ | ⟨h', hb⟩ | ⟨h', l, hl, hb⟩ | ⟨h', hl, hb⟩ | ⟨h1', h2', h3', hb⟩
  all_goals first
    | (exfalso; omega)
    | exact Or.inl ⟨h, hs, hb⟩
    | exact Or.inr (Or.inl ⟨h, hs, hb⟩)
    | exact Or.inr (Or.inr (Or.inl ⟨h, hs, l, hl, hb⟩))
    | exact Or.inr (Or.inr (Or.inr (Or.inl ⟨h, hs, hl, hb⟩)))
    | exact Or.inr (Or.inr (Or.inr (Or.inr ⟨h1, h2, h3, hs, hb⟩)))

theorem u64max : UScalar.max UScalarTy.U64 = 2 ^ 64 - 1 := by
  simp [UScalar.max_def]

theorem sat_add_val (x y : Std.U64) :
    (core.num.U64.saturating_add x y).val = min (2 ^ 64 - 1) (x.val + y.val) := by
  simp only [core.num.U64.saturating_add, UScalar.saturating_add, u64max]
  show (BitVec.ofNat _ (min (2^64-1) (x.val + y.val))).toNat = _
  rw [BitVec.toNat_ofNat]; apply Nat.mod_eq_of_lt; simp only [UScalarTy.U64_numBits_eq]; omega

@[step]
theorem sat_mul_val (x y : Std.U64) :
    core.num.U64.saturating_mul x y ⦃ z => z.val = min (2 ^ 64 - 1) (x.val * y.val) ⦄ := by
  simp only [core.num.U64.saturating_mul, u64max, WP.spec_ok]
  show (BitVec.ofNat _ (min (2^64-1) (x.val * y.val))).toNat = _
  rw [BitVec.toNat_ofNat]; apply Nat.mod_eq_of_lt; simp only [UScalarTy.U64_numBits_eq]; omega

theorem sat_sub_val (x y : Std.Usize) :
    (core.num.Usize.saturating_sub x y).val = x.val - y.val := by
  simp only [core.num.Usize.saturating_sub, UScalar.saturating_sub]
  show (BitVec.ofNat _ (max 0 (x.val - y.val))).toNat = _
  rw [BitVec.toNat_ofNat]; apply Nat.mod_eq_of_lt
  have := x.hBounds
  omega

theorem cast_val (x : Std.Usize) : (UScalar.cast .U64 x).val = x.val := by
  apply UScalar.cast_val_mod_pow_greater_numBits_eq
  cases System.Platform.numBits_eq <;> simp_all


/-- The code's capped sum equals the spec's single cap. -/
theorem cap_eq (b p : Nat) (hb : b ≤ 2 ^ 64 - 1) :
    min 18446744073709551615 (b + min 18446744073709551615 p) = min 18446744073709551615 (b + p) := by
  omega

/-- A served address: `gas` is the spec's, whichever of the three levels it is. -/
theorem gas_core (addr : Std.U8) (s : Settings) (n : Std.Usize) (pk sig : Std.Usize) (b : Std.U64)
    (hs : sizes addr = ok (some (pk, sig))) (hb : base addr s = ok (some b))
    (hmax : pk.val + sig.val ≤ Std.Usize.max) (hfix : pk.val + sig.val = Spec.fixedLen addr.val)
    (hbase : b.val = Spec.base addr.val s) (hS : Spec.Served addr.val s) :
    gas addr s n ⦃ g => g.val = Spec.gas addr.val s n.val ⦄ := by
  unfold gas
  simp [hs, hb, lift]
  step*
  rw [sat_add_val, i2_post, words_post, cast_val, sat_sub_val, i_post, Nat.ceilDiv_eq_add_pred_div, hfix]
  have hb' : b.val ≤ 2 ^ 64 - 1 := by scalar_tac
  have hq : ∀ x : Nat, (x + 32 - 1) / 32 = (x + 31) / 32 := fun x => by omega
  rw [hq, Spec.gas, if_pos hS, ← hbase]
  simp only [Spec.u64Max]
  omega

/-- Not served, and `sizes` has nothing: `u64::MAX`. -/
theorem gas_unknown (addr : Std.U8) (s : Settings) (n : Std.Usize) (h1 : addr.val ≠ 18) (h2 : addr.val ≠ 19)
    (h3 : addr.val ≠ 20) (hs : sizes addr = ok none) :
    gas addr s n ⦃ g => g.val = Spec.gas addr.val s n.val ⦄ := by
  unfold gas
  simp [hs, Spec.gas, Spec.Served, h1, h2, h3, Spec.u64Max]
  rfl

/-- 0x14 with no ML-DSA-87 in the settings: `u64::MAX`. -/
theorem gas_no87 (addr : Std.U8) (s : Settings) (n : Std.Usize) (h : addr.val = 20) (hl : s.l87 = none)
    (hs : sizes addr = ok (some (PK87, SIG87))) (hb : base addr s = ok none) :
    gas addr s n ⦃ g => g.val = Spec.gas addr.val s n.val ⦄ := by
  unfold gas
  simp [hs, hb, Spec.gas, Spec.Served, h, hl, Spec.u64Max]
  rfl

theorem gas_spec (addr : Std.U8) (s : Settings) (n : Std.Usize) :
    gas addr s n ⦃ g => g.val = Spec.gas addr.val s n.val ⦄ := by
  rcases cases_a addr s with ⟨h, hs, hb⟩ | ⟨h, hs, hb⟩ | ⟨h, hs, l, hl, hb⟩ | ⟨h, hs, hl, hb⟩ | ⟨h1, h2, h3, hs, hb⟩
  · exact gas_core addr s n PK44 SIG44 s.base44 hs hb (by simp [PK44, SIG44]; scalar_tac)
      (by simp [PK44, SIG44, Spec.fixedLen, Spec.pkLen, Spec.sigLen, h])
      (by simp [Spec.base, h]) (by simp [Spec.Served, h])
  · exact gas_core addr s n PK65 SIG65 s.base65 hs hb (by simp [PK65, SIG65]; scalar_tac)
      (by simp [PK65, SIG65, Spec.fixedLen, Spec.pkLen, Spec.sigLen, h])
      (by simp [Spec.base, h]) (by simp [Spec.Served, h])
  · exact gas_core addr s n PK87 SIG87 l.base87 hs hb (by simp [PK87, SIG87]; scalar_tac)
      (by simp [PK87, SIG87, Spec.fixedLen, Spec.pkLen, Spec.sigLen, h])
      (by simp [Spec.base, Spec.base87, h, hl]) (by simp [Spec.Served, h, hl])
  · exact gas_no87 addr s n h hl hs hb
  · exact gas_unknown addr s n h1 h2 h3 hs


theorem parse_none (pk_len sig_len : Std.Usize) (input : Slice Std.U8)
    (hsum : pk_len.val + sig_len.val ≤ Usize.max) (hlt : input.length < pk_len.val + sig_len.val) :
    parse pk_len sig_len input ⦃ o => o = none ⦄ := by
  unfold parse
  step*

theorem parse_some (pk_len sig_len : Std.Usize) (input : Slice Std.U8)
    (hsum : pk_len.val + sig_len.val ≤ Usize.max) (hle : pk_len.val + sig_len.val ≤ input.length) :
    parse pk_len sig_len input ⦃ o => ∃ pk sig msg, o = some (pk, sig, msg) ∧
      pk.val = input.val.take pk_len.val ∧ sig.val = (input.val.drop pk_len.val).take sig_len.val ∧
      msg.val = (input.val.drop pk_len.val).drop sig_len.val ⦄ := by
  unfold parse
  step*

theorem verify_44 (addr : Std.U8) (h : addr.val = 18) (pk sig msg : Slice Std.U8)
    (hpk : pk.length = 1312) (hsig : sig.length = 2420) :
    verify addr pk sig msg ⦃ b => ∃ (pka : Std.Array Std.U8 1312#usize) (siga : Std.Array Std.U8 2420#usize)
      (ctx : Slice Std.U8), pka.val = pk.val ∧ siga.val = sig.val ∧ ctx.val = [] ∧
      (b = true ↔ Libcrux.verify44 pka msg ctx siga = core.result.Result.Ok ()) ⦄ := by
  unfold verify
  simp [ADDR_MLDSA44, UScalar.eq_equiv, h]
  step*
  rename_i hr hr1
  subst hr hr1
  simp only at r_post r1_post
  simp only [libcrux_ml_dsa.types.MLDSAVerificationKey.new, libcrux_ml_dsa.types.MLDSASignature.new,
    libcrux_ml_dsa.ml_dsa_44.verify, lift]
  step*
  refine ⟨pk1, r_post.1, sig1, r1_post.1, (Std.Array.empty Std.U8).to_slice, ?_, ?_⟩
  · rfl
  · rw [b_post]
    cases Libcrux.verify44 pk1 msg (Std.Array.empty Std.U8).to_slice sig1 <;> simp [core.result.Result.ok?]

theorem verify_65 (addr : Std.U8) (h : addr.val = 19) (pk sig msg : Slice Std.U8)
    (hpk : pk.length = 1952) (hsig : sig.length = 3309) :
    verify addr pk sig msg ⦃ b => ∃ (pka : Std.Array Std.U8 1952#usize) (siga : Std.Array Std.U8 3309#usize)
      (ctx : Slice Std.U8), pka.val = pk.val ∧ siga.val = sig.val ∧ ctx.val = [] ∧
      (b = true ↔ Libcrux.verify65 pka msg ctx siga = core.result.Result.Ok ()) ⦄ := by
  unfold verify
  have h' : ¬ (addr = ADDR_MLDSA44) := by simp [ADDR_MLDSA44, UScalar.eq_equiv, h]
  have h'' : addr = ADDR_MLDSA65 := by simp [ADDR_MLDSA65, UScalar.eq_equiv, h]
  simp [h', h'']
  step*
  rename_i hr hr1
  subst hr hr1
  simp only at r_post r1_post
  simp only [libcrux_ml_dsa.types.MLDSAVerificationKey.new, libcrux_ml_dsa.types.MLDSASignature.new,
    libcrux_ml_dsa.ml_dsa_65.verify, lift]
  step*
  refine ⟨pk1, r_post.1, sig1, r1_post.1, (Std.Array.empty Std.U8).to_slice, ?_, ?_⟩
  · rfl
  · rw [b_post]
    cases Libcrux.verify65 pk1 msg (Std.Array.empty Std.U8).to_slice sig1 <;> simp [core.result.Result.ok?]


theorem verify_87 (addr : Std.U8) (h : addr.val = 20) (pk sig msg : Slice Std.U8)
    (hpk : pk.length = 2592) (hsig : sig.length = 4627) :
    verify addr pk sig msg ⦃ b => ∃ (pka : Std.Array Std.U8 2592#usize) (siga : Std.Array Std.U8 4627#usize)
      (ctx : Slice Std.U8), pka.val = pk.val ∧ siga.val = sig.val ∧ ctx.val = [] ∧
      (b = true ↔ Libcrux.verify87 pka msg ctx siga = core.result.Result.Ok ()) ⦄ := by
  unfold verify
  have h' : ¬ (addr = ADDR_MLDSA44) := by simp [ADDR_MLDSA44, UScalar.eq_equiv, h]
  have h'' : ¬ (addr = ADDR_MLDSA65) := by simp [ADDR_MLDSA65, UScalar.eq_equiv, h]
  simp [h', h'']
  step*
  rename_i hr hr1
  subst hr hr1
  simp only at r_post r1_post
  simp only [libcrux_ml_dsa.types.MLDSAVerificationKey.new, libcrux_ml_dsa.types.MLDSASignature.new,
    libcrux_ml_dsa.ml_dsa_87.verify, lift]
  step*
  refine ⟨pk1, r_post.1, sig1, r1_post.1, (Std.Array.empty Std.U8).to_slice, ?_, ?_⟩
  · rfl
  · rw [b_post]
    cases Libcrux.verify87 pk1 msg (Std.Array.empty Std.U8).to_slice sig1 <;> simp [core.result.Result.ok?]


theorem out0 : (Std.Array.repeat 32#usize (0#u8)).val = Spec.word 0#u8 := by
  rfl

theorem out1v : ((Std.Array.repeat 32#usize (0#u8)).set 31#usize 1#u8).val = Spec.word 1#u8 := by
  rfl

theorem word01 : Spec.word 0#u8 ≠ Spec.word 1#u8 := by
  decide


theorem dec_unique {a1 a2 b1 b2 c1 c2 : List Std.U8} (h : a1 ++ b1 ++ c1 = a2 ++ b2 ++ c2)
    (ha : a1.length = a2.length) (hb : b1.length = b2.length) : a1 = a2 ∧ b1 = b2 ∧ c1 = c2 := by
  have h1 := List.append_inj h (by simp [ha, hb])
  have h2 := List.append_inj h1.1 ha
  exact ⟨h2.1, h2.2, h1.2⟩

theorem accepts44 (input : Slice Std.U8) (pka : Std.Array Std.U8 1312#usize) (siga : Std.Array Std.U8 2420#usize)
    (msg ctx : Slice Std.U8) (hdec : input.val = pka.val ++ siga.val ++ msg.val) (hctx : ctx.val = []) :
    Spec.Accepts 18 input ↔ Libcrux.verify44 pka msg ctx siga = core.result.Result.Ok () := by
  simp only [Spec.Accepts, ite_true]
  constructor
  · rintro ⟨pk', sig', msg', ctx', h', hc', hv⟩
    obtain ⟨e1, e2, e3⟩ := dec_unique (h'.symm.trans hdec) (by simp)
      (by simp)
    have q1 : pk' = pka := Std.Array.ext _ _ e1
    have q2 : sig' = siga := Std.Array.ext _ _ e2
    have q3 : msg' = msg := Slice.ext _ _ e3
    have q4 : ctx' = ctx := Slice.ext _ _ (hc'.trans hctx.symm)
    subst q1 q2 q3 q4
    exact hv
  · intro hv
    exact ⟨pka, siga, msg, ctx, hdec, hctx, hv⟩

theorem accepts65 (input : Slice Std.U8) (pka : Std.Array Std.U8 1952#usize) (siga : Std.Array Std.U8 3309#usize)
    (msg ctx : Slice Std.U8) (hdec : input.val = pka.val ++ siga.val ++ msg.val) (hctx : ctx.val = []) :
    Spec.Accepts 19 input ↔ Libcrux.verify65 pka msg ctx siga = core.result.Result.Ok () := by
  simp only [Spec.Accepts, show ¬ ((19 : Nat) = 0x12) from by decide, ite_false, ite_true]
  constructor
  · rintro ⟨pk', sig', msg', ctx', h', hc', hv⟩
    obtain ⟨e1, e2, e3⟩ := dec_unique (h'.symm.trans hdec) (by simp)
      (by simp)
    have q1 : pk' = pka := Std.Array.ext _ _ e1
    have q2 : sig' = siga := Std.Array.ext _ _ e2
    have q3 : msg' = msg := Slice.ext _ _ e3
    have q4 : ctx' = ctx := Slice.ext _ _ (hc'.trans hctx.symm)
    subst q1 q2 q3 q4
    exact hv
  · intro hv
    exact ⟨pka, siga, msg, ctx, hdec, hctx, hv⟩

theorem accepts87 (input : Slice Std.U8) (pka : Std.Array Std.U8 2592#usize) (siga : Std.Array Std.U8 4627#usize)
    (msg ctx : Slice Std.U8) (hdec : input.val = pka.val ++ siga.val ++ msg.val) (hctx : ctx.val = []) :
    Spec.Accepts 20 input ↔ Libcrux.verify87 pka msg ctx siga = core.result.Result.Ok () := by
  simp only [Spec.Accepts, show ¬ ((20 : Nat) = 0x12) from by decide, show ¬ ((20 : Nat) = 0x13) from by decide, ite_false]
  constructor
  · rintro ⟨pk', sig', msg', ctx', h', hc', hv⟩
    obtain ⟨e1, e2, e3⟩ := dec_unique (h'.symm.trans hdec) (by simp)
      (by simp)
    have q1 : pk' = pka := Std.Array.ext _ _ e1
    have q2 : sig' = siga := Std.Array.ext _ _ e2
    have q3 : msg' = msg := Slice.ext _ _ e3
    have q4 : ctx' = ctx := Slice.ext _ _ (hc'.trans hctx.symm)
    subst q1 q2 q3 q4
    exact hv
  · intro hv
    exact ⟨pka, siga, msg, ctx, hdec, hctx, hv⟩

attribute [local step] gas_spec

theorem run_unknown (addr : Std.U8) (s : Settings) (input : Slice Std.U8) (gl : Std.U64)
    (h1 : addr.val ≠ 18) (h2 : addr.val ≠ 19) (h3 : addr.val ≠ 20) (hs : sizes addr = ok none) :
    run addr s input gl ⦃ r => Spec.Run addr s input gl r ⦄ := by
  unfold run
  simp [hs, Spec.Run, Spec.Served, h1, h2, h3]
  step*

/-- 0x14 with no ML-DSA-87 in the settings is `UnknownAddress`, whatever the gas limit. -/
theorem run_no87 (addr : Std.U8) (s : Settings) (input : Slice Std.U8) (gl : Std.U64)
    (h : addr.val = 20) (hl : s.l87 = none) (hs : sizes addr = ok (some (PK87, SIG87))) (hb : base addr s = ok none) :
    run addr s input gl ⦃ r => Spec.Run addr s input gl r ⦄ := by
  unfold run
  simp [hs, hb, Spec.Run, Spec.Served, h, hl]
  step*
  rcases val with ⟨pk_len, sig_len⟩
  simp [WP.spec_ok]

theorem run_44 (addr : Std.U8) (s : Settings) (input : Slice Std.U8) (gl : Std.U64)
    (h : addr.val = 18) (hs : sizes addr = ok (some (PK44, SIG44))) (b : Std.U64) (hb : base addr s = ok (some b))
    (hS : Spec.Served addr.val s) :
    run addr s input gl ⦃ r => Spec.Run addr s input gl r ⦄ := by
  unfold run
  simp [hs, hb]
  step as ⟨cf, hcf⟩
  subst hcf
  simp only
  step as ⟨used, hused⟩
  rw [Slice.len_val] at hused
  split
  · rename_i hlt
    simp [Spec.Run, hS, ← hused, hlt]
  · rename_i hge
    have hg : ¬ gl.val < Spec.gas addr.val s input.length := by rw [← hused]; exact hge
    by_cases hlen : input.length < 3732
    · step with parse_none
      · simp [PK44, SIG44]; scalar_tac
      · simp [PK44, SIG44]; scalar_tac
      · subst o2_post
        simp only [WP.spec_ok, Spec.Run, hS, hg, ite_false, not_true_eq_false]
        refine ⟨used, _, rfl, hused, Or.inl out0, ?_⟩
        rw [out0]
        constructor
        · intro hw; exact absurd hw word01
        · rintro ⟨hf, _⟩
          simp [Spec.fixedLen, Spec.pkLen, Spec.sigLen, h] at hf
          scalar_tac
    · step with parse_some as ⟨o, pk, sig, msg, ho, hpk, hsig, hmsg⟩
      · simp [PK44, SIG44]; scalar_tac
      · simp [PK44, SIG44]; scalar_tac
      · subst ho
        simp only [PK44, SIG44] at hpk hsig hmsg
        have lpk : pk.length = 1312 := by
          simp only [Slice.length, hpk, List.length_take]; scalar_tac
        have lsig : sig.length = 2420 := by
          simp only [Slice.length, hsig, List.length_take, List.length_drop]; scalar_tac
        have hdec : input.val = pk.val ++ sig.val ++ msg.val := by
          rw [hpk, hsig, hmsg, List.append_assoc, List.take_append_drop, List.take_append_drop]
        step with verify_44 as ⟨b, pka, siga, ctx, hpa, hsa, hctx, hb⟩
        have hacc := accepts44 input pka siga msg ctx (by rw [hpa, hsa]; exact hdec) hctx
        have hfix : Spec.fixedLen 18 ≤ input.length := by
          have e : Spec.fixedLen 18 = 3732 := rfl
          rw [e]; omega
        split
        · rename_i hbt
          step as ⟨out1, hout1⟩
          subst hout1
          simp only [Spec.Run, hS, hg, ite_false, not_true_eq_false]
          refine ⟨used, _, rfl, hused, Or.inr out1v, ?_⟩
          rw [out1v, h, hacc]
          simp only [true_iff]
          exact ⟨hfix, hb.mp hbt⟩
        · rename_i hbf
          simp only [WP.spec_ok, Spec.Run, hS, hg, ite_false, not_true_eq_false]
          refine ⟨used, _, rfl, hused, Or.inl out0, ?_⟩
          rw [out0, h, hacc]
          constructor
          · intro hw; exact absurd hw word01
          · rintro ⟨_, hv⟩; exact absurd (hb.mpr hv) hbf

theorem run_65 (addr : Std.U8) (s : Settings) (input : Slice Std.U8) (gl : Std.U64)
    (h : addr.val = 19) (hs : sizes addr = ok (some (PK65, SIG65))) (b : Std.U64) (hb : base addr s = ok (some b))
    (hS : Spec.Served addr.val s) :
    run addr s input gl ⦃ r => Spec.Run addr s input gl r ⦄ := by
  unfold run
  simp [hs, hb]
  step as ⟨cf, hcf⟩
  subst hcf
  simp only
  step as ⟨used, hused⟩
  rw [Slice.len_val] at hused
  split
  · rename_i hlt
    simp [Spec.Run, hS, ← hused, hlt]
  · rename_i hge
    have hg : ¬ gl.val < Spec.gas addr.val s input.length := by rw [← hused]; exact hge
    by_cases hlen : input.length < 5261
    · step with parse_none
      · simp [PK65, SIG65]; scalar_tac
      · simp [PK65, SIG65]; scalar_tac
      · subst o2_post
        simp only [WP.spec_ok, Spec.Run, hS, hg, ite_false, not_true_eq_false]
        refine ⟨used, _, rfl, hused, Or.inl out0, ?_⟩
        rw [out0]
        constructor
        · intro hw; exact absurd hw word01
        · rintro ⟨hf, _⟩
          simp [Spec.fixedLen, Spec.pkLen, Spec.sigLen, h] at hf
          scalar_tac
    · step with parse_some as ⟨o, pk, sig, msg, ho, hpk, hsig, hmsg⟩
      · simp [PK65, SIG65]; scalar_tac
      · simp [PK65, SIG65]; scalar_tac
      · subst ho
        simp only [PK65, SIG65] at hpk hsig hmsg
        have lpk : pk.length = 1952 := by
          simp only [Slice.length, hpk, List.length_take]; scalar_tac
        have lsig : sig.length = 3309 := by
          simp only [Slice.length, hsig, List.length_take, List.length_drop]; scalar_tac
        have hdec : input.val = pk.val ++ sig.val ++ msg.val := by
          rw [hpk, hsig, hmsg, List.append_assoc, List.take_append_drop, List.take_append_drop]
        step with verify_65 as ⟨b, pka, siga, ctx, hpa, hsa, hctx, hb⟩
        have hacc := accepts65 input pka siga msg ctx (by rw [hpa, hsa]; exact hdec) hctx
        have hfix : Spec.fixedLen 19 ≤ input.length := by
          have e : Spec.fixedLen 19 = 5261 := rfl
          rw [e]; omega
        split
        · rename_i hbt
          step as ⟨out1, hout1⟩
          subst hout1
          simp only [Spec.Run, hS, hg, ite_false, not_true_eq_false]
          refine ⟨used, _, rfl, hused, Or.inr out1v, ?_⟩
          rw [out1v, h, hacc]
          simp only [true_iff]
          exact ⟨hfix, hb.mp hbt⟩
        · rename_i hbf
          simp only [WP.spec_ok, Spec.Run, hS, hg, ite_false, not_true_eq_false]
          refine ⟨used, _, rfl, hused, Or.inl out0, ?_⟩
          rw [out0, h, hacc]
          constructor
          · intro hw; exact absurd hw word01
          · rintro ⟨_, hv⟩; exact absurd (hb.mpr hv) hbf


theorem run_87 (addr : Std.U8) (s : Settings) (input : Slice Std.U8) (gl : Std.U64)
    (h : addr.val = 20) (hs : sizes addr = ok (some (PK87, SIG87))) (b : Std.U64) (hb : base addr s = ok (some b))
    (hS : Spec.Served addr.val s) :
    run addr s input gl ⦃ r => Spec.Run addr s input gl r ⦄ := by
  unfold run
  simp [hs, hb]
  step as ⟨cf, hcf⟩
  subst hcf
  simp only
  step as ⟨used, hused⟩
  rw [Slice.len_val] at hused
  split
  · rename_i hlt
    simp [Spec.Run, hS, ← hused, hlt]
  · rename_i hge
    have hg : ¬ gl.val < Spec.gas addr.val s input.length := by rw [← hused]; exact hge
    by_cases hlen : input.length < 7219
    · step with parse_none
      · simp [PK87, SIG87]; scalar_tac
      · simp [PK87, SIG87]; scalar_tac
      · subst o2_post
        simp only [WP.spec_ok, Spec.Run, hS, hg, ite_false, not_true_eq_false]
        refine ⟨used, _, rfl, hused, Or.inl out0, ?_⟩
        rw [out0]
        constructor
        · intro hw; exact absurd hw word01
        · rintro ⟨hf, _⟩
          simp [Spec.fixedLen, Spec.pkLen, Spec.sigLen, h] at hf
          scalar_tac
    · step with parse_some as ⟨o, pk, sig, msg, ho, hpk, hsig, hmsg⟩
      · simp [PK87, SIG87]; scalar_tac
      · simp [PK87, SIG87]; scalar_tac
      · subst ho
        simp only [PK87, SIG87] at hpk hsig hmsg
        have lpk : pk.length = 2592 := by
          simp only [Slice.length, hpk, List.length_take]; scalar_tac
        have lsig : sig.length = 4627 := by
          simp only [Slice.length, hsig, List.length_take, List.length_drop]; scalar_tac
        have hdec : input.val = pk.val ++ sig.val ++ msg.val := by
          rw [hpk, hsig, hmsg, List.append_assoc, List.take_append_drop, List.take_append_drop]
        step with verify_87 as ⟨b, pka, siga, ctx, hpa, hsa, hctx, hb⟩
        have hacc := accepts87 input pka siga msg ctx (by rw [hpa, hsa]; exact hdec) hctx
        have hfix : Spec.fixedLen 20 ≤ input.length := by
          have e : Spec.fixedLen 20 = 7219 := rfl
          rw [e]; omega
        split
        · rename_i hbt
          step as ⟨out1, hout1⟩
          subst hout1
          simp only [Spec.Run, hS, hg, ite_false, not_true_eq_false]
          refine ⟨used, _, rfl, hused, Or.inr out1v, ?_⟩
          rw [out1v, h, hacc]
          simp only [true_iff]
          exact ⟨hfix, hb.mp hbt⟩
        · rename_i hbf
          simp only [WP.spec_ok, Spec.Run, hS, hg, ite_false, not_true_eq_false]
          refine ⟨used, _, rfl, hused, Or.inl out0, ?_⟩
          rw [out0, h, hacc]
          constructor
          · intro hw; exact absurd hw word01
          · rintro ⟨_, hv⟩; exact absurd (hb.mpr hv) hbf



theorem exists_of_spec {α : Type} {m : Result α} {P : α → Prop} (h : m ⦃ x => P x ⦄) :
    ∃ x, m = ok x ∧ P x := by
  cases m with
  | ret x => exact ⟨x, rfl, (WP.spec_ok x).mp h⟩
  | vis e k => exact ((WP.spec_vis e k).mp h).elim
  | div => exact (WP.spec_div.mp h).elim

theorem active_spec' (s : Option Settings) (t : Std.U64) :
    active s t ⦃ b => (b = true ↔ Spec.Active s t) ⦄ := by
  unfold active
  cases s with
  | none => simp [Spec.Active]
  | some s' =>
    simp only [Spec.Active]
    split <;> simp_all

theorem active87_spec' (s : Option Settings) (t : Std.U64) :
    active87 s t ⦃ b => (b = true ↔ Spec.Active87 s t) ⦄ := by
  unfold active87
  cases s with
  | none => simp [Spec.Active87]
  | some s' =>
    simp only [Spec.Active87]
    split
    · simp_all
    · rename_i l hl
      simp [hl]

theorem serves_spec' (addr : Std.U8) (s : Option Settings) (t : Std.U64) :
    serves addr s t ⦃ b => (b = true ↔ Spec.Serves addr.val s t) ⦄ := by
  unfold serves
  split
  · rename_i h
    have hv : addr.val = 18 := by simpa [ADDR_MLDSA44, UScalar.eq_equiv] using h
    obtain ⟨b, hb, hP⟩ := exists_of_spec (active_spec' s t)
    rw [hb]; simp only [WP.spec_ok]
    rw [hP]; simp [Spec.Serves, hv]
  · split
    · rename_i hn h
      have hv : addr.val = 19 := by simpa [ADDR_MLDSA65, UScalar.eq_equiv] using h
      obtain ⟨b, hb, hP⟩ := exists_of_spec (active_spec' s t)
      rw [hb]; simp only [WP.spec_ok]
      rw [hP]; simp [Spec.Serves, hv]
    · split
      · rename_i hn1 hn2 h
        have hv : addr.val = 20 := by simpa [ADDR_MLDSA87, UScalar.eq_equiv] using h
        obtain ⟨b, hb, hP⟩ := exists_of_spec (active87_spec' s t)
        rw [hb]; simp only [WP.spec_ok]
        rw [hP]; simp [Spec.Serves, hv]
      · rename_i hn1 hn2 hn3
        have h1 : addr.val ≠ 18 := fun h => hn1 (by simp [ADDR_MLDSA44, UScalar.eq_equiv, h])
        have h2 : addr.val ≠ 19 := fun h => hn2 (by simp [ADDR_MLDSA65, UScalar.eq_equiv, h])
        have h3 : addr.val ≠ 20 := fun h => hn3 (by simp [ADDR_MLDSA87, UScalar.eq_equiv, h])
        simp [Spec.Serves, h1, h2, h3]

theorem gas_mono' (addr : Nat) (s : Settings) {n n' : Nat} (h : n ≤ n') :
    Spec.gas addr s n ≤ Spec.gas addr s n' := by
  unfold Spec.gas
  split
  · have h1 : (n - Spec.fixedLen addr + 31) / 32 ≤ (n' - Spec.fixedLen addr + 31) / 32 :=
      Nat.div_le_div_right (by omega)
    have h2 := Nat.mul_le_mul_left s.per_word.val h1
    omega
  · exact le_refl _


end ostia_mldsa.Proof

namespace ostia_mldsa
open Proof

/-! ## What is proven

`f ⦃ r => P r ⦄` (Aeneas's total-correctness triple) says: `f` returns `ok r` (it does not panic, overflow,
index out of bounds or fail to terminate) and `P r` holds. Every theorem below is for every value of every argument. -/

/-- `run` returns for every address, settings, input and gas limit, and its result is exactly `Spec.Run`:
    `UnknownAddress` off 0x12/0x13, `OutOfGas` below the gas, otherwise the gas and word 1 iff the input holds the
    fixed part and ML-DSA.Verify accepts it (word 0 in every other case). -/
theorem run_correct (addr : Std.U8) (s : Settings) (input : Slice Std.U8) (gasLimit : Std.U64) :
    run addr s input gasLimit ⦃ r => Spec.Run addr s input gasLimit r ⦄ := by
  rcases cases_a addr s with ⟨h, hs, hb⟩ | ⟨h, hs, hb⟩ | ⟨h, hs, l, hl, hb⟩ | ⟨h, hs, hl, hb⟩ | ⟨h1, h2, h3, hs, hb⟩
  · exact run_44 addr s input gasLimit h hs _ hb (by simp [Spec.Served, h])
  · exact run_65 addr s input gasLimit h hs _ hb (by simp [Spec.Served, h])
  · exact run_87 addr s input gasLimit h hs _ hb (by simp [Spec.Served, h, hl])
  · exact run_no87 addr s input gasLimit h hl hs hb
  · exact run_unknown addr s input gasLimit h1 h2 h3 hs

/-- The same, spelt out: `run` always returns `ok r`, and `r` satisfies `Spec.Run`. -/
theorem run_returns (addr : Std.U8) (s : Settings) (input : Slice Std.U8) (gasLimit : Std.U64) :
    ∃ r, run addr s input gasLimit = ok r ∧ Spec.Run addr s input gasLimit r :=
  exists_of_spec (run_correct addr s input gasLimit)

/-- `gas` returns for every input, and its value is `Spec.gas` (computed over unbounded naturals, capped at
    `u64::MAX`; `u64::MAX` off 0x12/0x13). So the code's saturating arithmetic never wraps. -/
theorem gas_correct (addr : Std.U8) (s : Settings) (n : Std.Usize) :
    gas addr s n ⦃ g => g.val = Spec.gas addr.val s n.val ⦄ :=
  gas_spec addr s n

/-- The gas never falls as the input grows. -/
theorem gas_monotone (addr : Nat) (s : Settings) {n n' : Nat} (h : n ≤ n') :
    Spec.gas addr s n ≤ Spec.gas addr s n' :=
  gas_mono' addr s h

/-- `active` returns for every input, and is true exactly when there are settings and `t ≥ time`. -/
theorem active_correct (s : Option Settings) (t : Std.U64) :
    active s t ⦃ b => (b = true ↔ Spec.Active s t) ⦄ :=
  active_spec' s t

/-- `active87` returns for every input, and is true exactly when there are settings that carry ML-DSA-87 and `t ≥ time87`. -/
theorem active87_correct (s : Option Settings) (t : Std.U64) :
    active87 s t ⦃ b => (b = true ↔ Spec.Active87 s t) ⦄ :=
  active87_spec' s t

/-- `serves` returns for every address, settings and time: 0x12 and 0x13 by `active`, 0x14 by `active87`, no other address. -/
theorem serves_correct (addr : Std.U8) (s : Option Settings) (t : Std.U64) :
    serves addr s t ⦃ b => (b = true ↔ Spec.Serves addr.val s t) ⦄ :=
  serves_spec' addr s t

/-- 0x14 is served exactly from `time87` (and only with ML-DSA-87 in the settings). -/
theorem serves_0x14 (s : Option Settings) (t : Std.U64) : Spec.Serves 0x14 s t ↔ Spec.Active87 s t := by
  simp [Spec.Serves]

/-- No address but 0x12, 0x13 and 0x14 is ever served. -/
theorem serves_only_three (addr : Nat) (s : Option Settings) (t : Std.U64)
    (h1 : addr ≠ 0x12) (h2 : addr ≠ 0x13) (h3 : addr ≠ 0x14) : ¬ Spec.Serves addr s t := by
  simp [Spec.Serves, h1, h2, h3]

/-- Any address other than 0x12, 0x13 and 0x14 is `UnknownAddress`, whatever the settings, the input and the gas limit. -/
theorem run_unknown_address (addr : Std.U8) (s : Settings) (input : Slice Std.U8) (gasLimit : Std.U64)
    (h1 : addr.val ≠ 18) (h2 : addr.val ≠ 19) (h3 : addr.val ≠ 20) :
    run addr s input gasLimit = ok (core.result.Result.Err Error.UnknownAddress) := by
  obtain ⟨r, hr, hspec⟩ := run_returns addr s input gasLimit
  simp [Spec.Run, Spec.Served, h1, h2, h3] at hspec
  rw [hr, hspec]

/-- 0x14 with no ML-DSA-87 in the settings is `UnknownAddress` too, and its gas is `u64::MAX`. -/
theorem run_0x14_without_level (addr : Std.U8) (s : Settings) (input : Slice Std.U8) (gasLimit : Std.U64)
    (h : addr.val = 20) (hl : s.l87 = none) :
    run addr s input gasLimit = ok (core.result.Result.Err Error.UnknownAddress) := by
  obtain ⟨r, hr, hspec⟩ := run_returns addr s input gasLimit
  simp [Spec.Run, Spec.Served, h, hl] at hspec
  rw [hr, hspec]

/-- 0x14 with ML-DSA-87 in the settings: the gas is `min(u64::MAX, base87 + per_word * ceil(max(0, n - 7219) / 32))`. -/
theorem gas_0x14 (addr : Std.U8) (s : Settings) (l : Level87) (n : Std.Usize) (h : addr.val = 20)
    (hl : s.l87 = some l) :
    gas addr s n ⦃ g => g.val = min Spec.u64Max (l.base87.val + s.per_word.val * ((n.val - 7219 + 31) / 32)) ⦄ := by
  obtain ⟨g, hg, hP⟩ := exists_of_spec (gas_correct addr s n)
  rw [hg]; simp only [WP.spec_ok]
  rw [hP]
  simp [Spec.gas, Spec.Served, Spec.base, Spec.base87, Spec.fixedLen, Spec.pkLen, Spec.sigLen, h, hl]

end ostia_mldsa
