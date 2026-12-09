-- Needs no review: what is proven is stated in Challenge.lean, which is pinned. `lake comparator` (formal/comparator.json) builds this file
-- only in its sandbox, and accepts it only if each theorem named there has exactly the statement it has in Challenge.lean (as a kernel term),
-- rests on no axiom but propext, Classical.choice and Quot.sound, and passes the kernel (formal/README.md, "How the statements are checked").
import ZkRlp.Spec
import OstiaRlp.Lemmas
open Aeneas Aeneas.Std Result ControlFlow
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace zk_rlp.Proof
open zk_rlp OstiaRlp
open zk_rlp.Spec (bs)

theorem bs_append (a b : List Std.U8) : bs (a ++ b) = bs a ++ bs b := by simp [bs]

/-! ## Equal byte strings -/

theorem take_succ_eq_iff {α : Type} (a b : List α) (i : Nat) (ha : i < a.length) (hb : i < b.length) :
    a.take (i + 1) = b.take (i + 1) ↔ a.take i = b.take i ∧ a[i] = b[i] := by
  rw [List.take_succ, List.take_succ, List.getElem?_eq_getElem ha, List.getElem?_eq_getElem hb]
  simp only [Option.toList_some]
  constructor
  · intro h
    have := List.append_inj h (by simp [List.length_take]; omega)
    simpa using this
  · rintro ⟨h1, h2⟩; rw [h1, h2]

theorem same_loop_spec (a b : Slice Std.U8) (hl : a.length = b.length) :
    rlp.same_loop a b 0#usize true ⦃ r => r = true ↔ a.val = b.val ⦄ := by
  unfold rlp.same_loop
  have ha : a.length ≤ Std.Usize.max := a.property
  apply loop.spec_decr_nat (fun x : Std.Usize × Bool => a.length - x.1.val)
    (fun x => x.1.val ≤ a.length ∧ (x.2 = true ↔ a.val.take x.1.val = b.val.take x.1.val))
  · rintro ⟨i, eq⟩ ⟨hi, he⟩
    simp only at hi he
    unfold rlp.same_loop.body
    by_cases heq : eq = true
    · simp only [heq, if_true]
      by_cases hlt : i.val < a.length
      · have hlt' : i < Slice.len a := by simp [Slice.len, UScalar.lt_equiv, hlt]
        simp only [hlt', if_true]
        have hb : i.val < b.length := by omega
        step*
        by_cases h23 : i2 = i3
        · have h' : (i2 != i3) = false := by simp [h23]
          simp only [h', Bool.false_eq_true, if_false]
          step*
          refine ⟨by omega, ?_, by omega⟩
          simp only [i4_post, true_iff]
          rw [take_succ_eq_iff _ _ _ hlt hb]
          refine ⟨(by simpa [heq] using he), ?_⟩
          rw [← i2_post, ← i3_post, h23]
        · have h' : (i2 != i3) = true := by simp [h23]
          simp only [h', if_true]
          step*
          refine ⟨by omega, ?_, by omega⟩
          simp only [i4_post, Bool.false_eq_true, false_iff]
          rw [take_succ_eq_iff _ _ _ hlt hb]
          rintro ⟨_, h⟩
          apply h23
          rw [i2_post, i3_post]; exact h
      · have hlt' : ¬ i < Slice.len a := by simp [Slice.len, UScalar.lt_equiv, hlt]
        simp only [hlt', if_false, WP.spec_ok]
        have : i.val = a.length := by omega
        rw [this] at he
        have hta : a.val.take a.length = a.val := by simp
        have htb : b.val.take a.length = b.val := by rw [hl]; simp
        rw [hta, htb] at he
        simpa [heq] using he
    · have hf : eq = false := by simpa using heq
      simp only [hf, Bool.false_eq_true, if_false, WP.spec_ok] at he ⊢
      constructor
      · intro h; cases h
      · intro hab
        exfalso
        have := he.mpr (by rw [hab])
        cases this
  · simp

theorem same_spec (a b : Slice Std.U8) : rlp.same a b ⦃ r => r = true ↔ a.val = b.val ⦄ := by
  unfold rlp.same
  by_cases hl : a.length = b.length
  · have hne : ¬ (Slice.len a != Slice.len b) = true := by
      simp [Slice.len, UScalar.eq_equiv, hl]
    simp only [hne, if_false]
    exact same_loop_spec a b hl
  · have hne : (Slice.len a != Slice.len b) = true := by
      simp [Slice.len, UScalar.eq_equiv, hl]
    simp only [hne, if_true, WP.spec_ok]
    constructor
    · intro h; cases h
    · intro hab; exfalso; apply hl; rw [Slice.length, Slice.length, hab]

/-! ## Vectors of bytes -/

theorem extend_u8_spec (v : alloc.vec.Vec Std.U8) (s : Slice Std.U8) (h : v.length + s.length ≤ Std.Usize.max) :
    alloc.vec.Vec.extend_from_slice core.clone.CloneU8 v s ⦃ r => r.val = v.val ++ s.val ⦄ := by
  unfold alloc.vec.Vec.extend_from_slice
  rw [dif_pos h]
  refine WP.spec_bind (List.clone_spec (clone := liftFun1 core.clone.impls.CloneU8.clone) (l := s.val) ?_) ?_
  · intro x _; simp [liftFun1, core.clone.impls.CloneU8.clone]
  · intro l' hl'
    simp [WP.spec_ok, hl'.1]

/-! ## The big-endian digits of a number -/

theorem be_step (n E : Nat) (hE : 1 ≤ E) :
    n / 256 ^ (E - 1) = (n / 256 ^ E) * 256 + (n / 256 ^ (E - 1)) % 256 := by
  obtain ⟨F, rfl⟩ : ∃ F, E = F + 1 := ⟨E - 1, by omega⟩
  simp only [Nat.add_sub_cancel, pow_succ]
  rw [← Nat.div_div_eq_div_mul]
  omega

theorem be_bytes_spec (n : Std.U64) : rlp.be_bytes n ⦃ v => bs v.val = be n.val ∧ v.length ≤ 8 ⦄ := by
  unfold rlp.be_bytes rlp.be_bytes_loop
  have hn : n.val < 2 ^ 64 := by have := n.hBounds; simpa using this
  apply loop.spec_decr_nat (fun x : (alloc.vec.Vec Std.U8) × Std.U64 × Std.U32 => 8 - x.2.2.val)
    (fun x => x.2.2.val ≤ 8 ∧ x.2.1.val = 256 ^ (8 - x.2.2.val) / 256 ∧ Bytes (bs x.1.val) ∧
      (bs x.1.val).head? ≠ some 0 ∧ val (bs x.1.val) = n.val / 256 ^ (8 - x.2.2.val) ∧ x.1.length ≤ x.2.2.val)
  · rintro ⟨out, place, k⟩ ⟨hk, hp, hb, hh, hv, hlen⟩
    simp only at hk hp hb hh hv hlen
    unfold rlp.be_bytes_loop.body
    by_cases hlt : k.val < 8
    · have hk8 : k < 8#u32 := by simp [UScalar.lt_equiv]; omega
      simp only [hk8, if_true]
      have hpl : place.val = 256 ^ (8 - k.val - 1) := by
        rw [hp]
        obtain ⟨F, hF⟩ : ∃ F, 8 - k.val = F + 1 := ⟨8 - k.val - 1, by omega⟩
        rw [hF, pow_succ, Nat.add_sub_cancel, Nat.mul_div_cancel _ (by decide)]
      have hpos : 0 < place.val := by rw [hpl]; positivity
      step*
      have hbyte : byte.val = n.val / 256 ^ (8 - k.val - 1) % 256 := by
        simp [byte_post, i1_post, i_post, hpl, UScalarTy.U8_numBits_eq]
      have hstep := be_step n.val (8 - k.val) (by omega)
      have hE : 8 - k.val - 1 = 8 - (k.val + 1) := by omega
      have hb256 : byte.val < 256 := by have := UScalar.hBounds byte; simpa using this
      have hnew : ∀ (out1 : alloc.vec.Vec Std.U8), out1.val = out.val ++ [byte] →
          val (bs out1.val) = n.val / 256 ^ (8 - (k.val + 1)) := by
        intro out1 h1
        have e : bs [byte] = [byte.val] := rfl
        rw [h1, bs_append, e, val_append, hv, hbyte, ← hE]
        exact hstep.symm
      have hfin : ∀ (out1 : alloc.vec.Vec Std.U8) (place1 : Std.U64) (k1 : Std.U32), out1.val = out.val ++ [byte] →
          place1.val = place.val / 256 → k1.val = k.val + 1 → (out.val = [] → byte.val ≠ 0) →
          (k1.val ≤ 8 ∧ place1.val = 256 ^ (8 - k1.val) / 256 ∧ Bytes (bs out1.val) ∧ (bs out1.val).head? ≠ some 0 ∧
            val (bs out1.val) = n.val / 256 ^ (8 - k1.val) ∧ out1.length ≤ k1.val) := by
        intro out1 place1 k1 h1 hp1 hk1 hz
        refine ⟨by omega, ?_, ?_, ?_, ?_, ?_⟩
        · rw [hp1, hk1, hpl, hE]
        · rw [h1, bs_append]
          intro d hd
          simp only [List.mem_append, bs, List.mem_map] at hd
          rcases hd with ⟨x, hx, rfl⟩ | hd
          · exact hb _ (by simp only [bs, List.mem_map]; exact ⟨x, hx, rfl⟩)
          · simp at hd; omega
        · rw [h1, bs_append]
          by_cases hn0 : out.val = []
          · simp [hn0, bs]; exact hz hn0
          · rw [List.head?_append_of_ne_nil]
            · exact hh
            · simpa [bs] using hn0
        · rw [hk1]; exact hnew out1 h1
        · have hlen' : out.val.length ≤ k.val := hlen
          show out1.val.length ≤ k1.val
          rw [h1, hk1]; simp; omega
      have hcont : ∀ (out1 : alloc.vec.Vec Std.U8) (place1 : Std.U64) (k1 : Std.U32), out1.val = out.val ++ [byte] →
          place1.val = place.val / 256 → k1.val = k.val + 1 → (out.val = [] → byte.val ≠ 0) →
          (k1.val ≤ 8 ∧ place1.val = 256 ^ (8 - k1.val) / 256 ∧ Bytes (bs out1.val) ∧ (bs out1.val).head? ≠ some 0 ∧
            val (bs out1.val) = n.val / 256 ^ (8 - k1.val) ∧ out1.length ≤ k1.val ∧ 8 - k1.val < 8 - k.val) := by
        intro out1 place1 k1 h1 hp1 hk1 hz
        have := hfin out1 place1 k1 h1 hp1 hk1 hz
        exact ⟨this.1, this.2.1, this.2.2.1, this.2.2.2.1, this.2.2.2.2.1, this.2.2.2.2.2, by omega⟩
      by_cases hbe : b = true
      · have h0 : out.length = 0 := (Iff.of_eq b_post).mp hbe
        have hnil : out.val = [] := List.eq_nil_of_length_eq_zero h0
        simp only [hbe, if_true]
        by_cases hz : (byte != 0#u8) = true
        · simp only [hz, if_true]
          step*
          refine hcont out1 place1 k1 out1_post place1_post k1_post (fun _ => ?_)
          intro h0'
          have : ¬ byte.val = 0 := by simpa using hz
          exact this (by simpa using h0')
        · have hz' : byte.val = 0 := by simpa using hz
          simp only [hz, Bool.false_eq_true, if_false]
          step*
          have hv0 : val (bs out.val) = 0 := by rw [hnil]; simp only [bs, List.map_nil]; exact val_nil
          refine ⟨by omega, ?_, hb, hh, ?_, by omega, by omega⟩
          · rw [place1_post, k1_post, hpl, hE]
          · rw [k1_post, ← hE]
            omega
      · have hne : ¬ out.length = 0 := fun h => hbe ((Iff.of_eq b_post).mpr h)
        simp only [hbe, Bool.false_eq_true, if_false]
        step*
        refine hcont out1 place1 k1 out1_post place1_post k1_post (fun h0 => ?_)
        exact absurd (by have : out.val.length = 0 := by simp [h0]
                         exact this) hne
    · have hk8 : ¬ k < 8#u32 := by simp [UScalar.lt_equiv]; omega
      simp only [hk8, if_false, WP.spec_ok]
      have hk' : k.val = 8 := by omega
      rw [hk'] at hv
      simp at hv
      have h1 := be_val hb hh
      rw [hv] at h1
      exact ⟨h1.symm, by omega⟩
  · dsimp only
    refine ⟨by simp, by norm_num, ?_, by simp [bs], ?_, by simp⟩
    · intro d hd; simp [bs] at hd
    · simp only [bs, List.map_nil, val_nil]
      symm
      apply Nat.div_eq_of_lt
      simpa using hn

/-! ## The header of an item -/

/-- The header at the front of `q`, as `rlp::header_at` reads it, over lists of numbers: `avail` is how many bytes may be read. A length is read in
    whatever form it is written. -/
def hdl (q : List Nat) (avail : Nat) : Option (Bool × Nat × Nat) :=
  match q with
  | [] => none
  | f :: r =>
    if avail = 0 then none
    else if f < 128 then some (false, 0, 1)
    else if f ≤ 183 then some (false, 1, f - 128)
    else if f ≤ 191 ∨ 248 ≤ f then
      if 8 < (if f ≤ 191 then f - 183 else f - 247) ∨ avail < 1 + (if f ≤ 191 then f - 183 else f - 247) then none
      else some (decide (191 < f), 1 + (if f ≤ 191 then f - 183 else f - 247), val (r.take (if f ≤ 191 then f - 183 else f - 247)))
    else some (true, 1, f - 192)

set_option maxRecDepth 100000 in
theorem header_at_loop0_spec (b : Slice Std.U8) (p size : Std.Usize) (hsz : size.val ≤ 8)
    (hp : p.val + 1 + size.val ≤ b.length) :
    rlp.header_at_loop0 b p size 0#u64 1#usize ⦃ len => len.val = val (((bs b.val).drop (p.val + 1)).take size.val) ⦄ := by
  unfold rlp.header_at_loop0
  apply loop.spec_decr_nat (fun x : Std.U64 × Std.Usize => size.val + 1 - x.2.val)
    (fun x => 1 ≤ x.2.val ∧ x.2.val ≤ size.val + 1 ∧
      x.1.val = val (((bs b.val).drop (p.val + 1)).take (x.2.val - 1)) ∧ x.1.val < 256 ^ (x.2.val - 1))
  · rintro ⟨len, i⟩ ⟨hi1, hi2, hv, hlt⟩
    simp only at hi1 hi2 hv hlt
    unfold rlp.header_at_loop0.body
    by_cases hle : i.val ≤ size.val
    · have hle' : i ≤ size := by simpa [UScalar.le_equiv] using hle
      simp only [hle', if_true]
      obtain ⟨j, hj⟩ : ∃ j, i.val = j + 1 := ⟨i.val - 1, by omega⟩
      have h7 : 256 ^ (i.val - 1) ≤ 256 ^ 7 := Nat.pow_le_pow_right (by norm_num) (by omega)
      have hmul : len.val * 256 + 255 ≤ Std.U64.max := by
        have h1 : (256 ^ 7 : Nat) * 256 = 2 ^ 64 := by norm_num
        have h2 : len.val * 256 + 255 < 2 ^ 64 := by nlinarith
        scalar_tac
      have hlenb : i.val + p.val < b.length := by omega
      step*
      have hj1 : i.val - 1 = j := by omega
      rw [hj1] at hv hlt
      have hi3 : i3.val < 256 := by have := UScalar.hBounds i3; simpa using this
      have hi4 : i4.val = i3.val := by rw [i4_post]; exact U8.cast_U64_val_eq i3
      have hi5 : i5.val - 1 = j + 1 := by omega
      refine ⟨by omega, by omega, ?_, ?_, by omega⟩
      · have hx : ((bs b.val).drop (p.val + 1))[j]? = some i3.val := by
          rw [List.getElem?_drop]
          have e : p.val + 1 + j = i2.val := by omega
          have hi2 : i2.val < b.length := by omega
          rw [e]
          simp [bs, i3_post, List.getElem?_eq_getElem hi2]
        rw [hi5, List.take_succ, hx]
        simp only [Option.toList_some, val_append]
        rw [len1_post, i1_post, hi4, hv]
      · rw [hi5, pow_succ]
        have : len.val + 1 ≤ 256 ^ j := hlt
        omega
    · have hle' : ¬ i ≤ size := by simpa [UScalar.le_equiv] using hle
      simp only [hle', if_false, WP.spec_ok]
      have : i.val - 1 = size.val := by omega
      rw [hv, this]
  · simp <;> rfl

set_option maxRecDepth 100000 in
theorem header_at_loop1_spec (b : Slice Std.U8) (p size : Std.Usize) (hsz : size.val ≤ 8)
    (hp : p.val + 1 + size.val ≤ b.length) :
    rlp.header_at_loop1 b p size 0#u64 1#usize ⦃ len => len.val = val (((bs b.val).drop (p.val + 1)).take size.val) ⦄ := by
  unfold rlp.header_at_loop1
  apply loop.spec_decr_nat (fun x : Std.U64 × Std.Usize => size.val + 1 - x.2.val)
    (fun x => 1 ≤ x.2.val ∧ x.2.val ≤ size.val + 1 ∧
      x.1.val = val (((bs b.val).drop (p.val + 1)).take (x.2.val - 1)) ∧ x.1.val < 256 ^ (x.2.val - 1))
  · rintro ⟨len, i⟩ ⟨hi1, hi2, hv, hlt⟩
    simp only at hi1 hi2 hv hlt
    unfold rlp.header_at_loop1.body
    by_cases hle : i.val ≤ size.val
    · have hle' : i ≤ size := by simpa [UScalar.le_equiv] using hle
      simp only [hle', if_true]
      obtain ⟨j, hj⟩ : ∃ j, i.val = j + 1 := ⟨i.val - 1, by omega⟩
      have h7 : 256 ^ (i.val - 1) ≤ 256 ^ 7 := Nat.pow_le_pow_right (by norm_num) (by omega)
      have hmul : len.val * 256 + 255 ≤ Std.U64.max := by
        have h1 : (256 ^ 7 : Nat) * 256 = 2 ^ 64 := by norm_num
        have h2 : len.val * 256 + 255 < 2 ^ 64 := by nlinarith
        scalar_tac
      have hlenb : i.val + p.val < b.length := by omega
      step*
      have hj1 : i.val - 1 = j := by omega
      rw [hj1] at hv hlt
      have hi3 : i3.val < 256 := by have := UScalar.hBounds i3; simpa using this
      have hi4 : i4.val = i3.val := by rw [i4_post]; exact U8.cast_U64_val_eq i3
      have hi5 : i5.val - 1 = j + 1 := by omega
      refine ⟨by omega, by omega, ?_, ?_, by omega⟩
      · have hx : ((bs b.val).drop (p.val + 1))[j]? = some i3.val := by
          rw [List.getElem?_drop]
          have e : p.val + 1 + j = i2.val := by omega
          have hi2 : i2.val < b.length := by omega
          rw [e]
          simp [bs, i3_post, List.getElem?_eq_getElem hi2]
        rw [hi5, List.take_succ, hx]
        simp only [Option.toList_some, val_append]
        rw [len1_post, i1_post, hi4, hv]
      · rw [hi5, pow_succ]
        have : len.val + 1 ≤ 256 ^ j := hlt
        omega
    · have hle' : ¬ i ≤ size := by simpa [UScalar.le_equiv] using hle
      simp only [hle', if_false, WP.spec_ok]
      have : i.val - 1 = size.val := by omega
      rw [hv, this]
  · simp <;> rfl


theorem drop_cons_of_lt (l : List Nat) (p : Nat) (h : p < l.length) : l.drop p = l[p] :: l.drop (p + 1) := by
  rw [List.drop_eq_getElem_cons h]

theorem cast_usize_small (i : Std.U8) : (UScalar.cast .Usize i).val = i.val := by
  rw [UScalar.cast_val_eq]
  apply Nat.mod_eq_of_lt
  have hi : i.val < 256 := by have := UScalar.hBounds i; simpa using this
  rcases System.Platform.numBits_eq with h | h <;> simp [UScalarTy.numBits, h] <;> omega

theorem header_at_spec (b : Slice Std.U8) (p limit : Std.Usize) (hl : limit.val ≤ b.length) :
    rlp.header_at b p limit ⦃ r =>
      r.map (fun t => (t.1, t.2.1.val, t.2.2.val)) = hdl ((bs b.val).drop p.val) (limit.val - p.val) ⦄ := by
  unfold rlp.header_at
  by_cases hpl : p ≥ limit
  · have hge : p.val ≥ limit.val := by simpa [UScalar.le_equiv] using hpl
    simp only [hpl, if_true, WP.spec_ok]
    have : limit.val - p.val = 0 := by omega
    rw [this]
    cases (bs b.val).drop p.val <;> simp [hdl]
  · have hlt : p.val < limit.val := by
      have : ¬ p.val ≥ limit.val := by simpa [UScalar.le_equiv] using hpl
      omega
    simp only [hpl, if_false]
    have hpb : p.val < b.length := by omega
    have hbs : (bs b.val).length = b.length := by simp [bs]
    have hdrop := drop_cons_of_lt (bs b.val) p.val (by omega)
    step as ⟨first, first_post⟩
    have hfv : (bs b.val)[p.val]'(by omega) = first.val := by simp [bs, first_post]
    have hav : limit.val - p.val ≠ 0 := by omega
    rw [hdrop, hfv]
    by_cases hA : first.val < 128
    · have h1 : first < 128#u8 := by simpa [UScalar.lt_equiv] using hA
      simp only [h1, if_true, WP.spec_ok]
      simp [hdl, hA, hav]
    · have h1 : ¬ first < 128#u8 := by simpa [UScalar.lt_equiv] using hA
      simp only [h1, if_false]
      by_cases hB : first.val ≤ 183
      · have h2 : first ≤ 183#u8 := by simpa [UScalar.le_equiv] using hB
        simp only [h2, if_true]
        step*
        rw [i1_post]
        simp [hdl, hA, hB, hav, U8.cast_U64_val_eq, i_post]
      · have h2 : ¬ first ≤ 183#u8 := by simpa [UScalar.le_equiv] using hB
        simp only [h2, if_false]
        by_cases hC : first.val ≤ 191
        · have h3 : first ≤ 191#u8 := by simpa [UScalar.le_equiv] using hC
          simp only [h3, if_true]
          step*
          have hf256 : first.val < 256 := by have := UScalar.hBounds first; simpa using this
          case h1 =>
            have hf256 : first.val < 256 := by have := UScalar.hBounds first; simpa using this
            have hsizev : size.val = first.val - 183 := by rw [size_post, cast_usize_small, i_post]
            have hsz8 : size.val ≤ 8 := by omega
            have hlt2 : i1 < i2 := by assumption
            have hlt2' : i1.val < i2.val := by simpa [UScalar.lt_equiv] using hlt2
            simp [hdl, hA, hB, hC, hav, hsizev]
            omega
          case h2 =>
            have hf256 : first.val < 256 := by have := UScalar.hBounds first; simpa using this
            have hsizev : size.val = first.val - 183 := by rw [size_post, cast_usize_small, i_post]
            have hsz8 : size.val ≤ 8 := by omega
            have hnlt : ¬ i1 < i2 := by assumption
            have hnlt' : ¬ i1.val < i2.val := by simpa [UScalar.lt_equiv] using hnlt
            have hp' : p.val + 1 + size.val ≤ b.length := by omega
            refine WP.spec_bind (header_at_loop0_spec b p size hsz8 hp') ?_
            intro len hlen
            step*
            have hgt : first > 191#u8 ↔ 191 < first.val := by simp [UScalar.lt_equiv]
            simp [hdl, hA, hB, hC, hav, hsizev, hlen, hgt]
            exact ⟨by omega, by omega⟩
        · have h3 : ¬ first ≤ 191#u8 := by simpa [UScalar.le_equiv] using hC
          simp only [h3, if_false]
          by_cases hD : first.val ≥ 248
          · have h4 : first ≥ 248#u8 := by simpa [UScalar.le_equiv] using hD
            simp only [h4, if_true]
            step*
            have hf256 : first.val < 256 := by have := UScalar.hBounds first; simpa using this
            case h1 =>
              have hf256 : first.val < 256 := by have := UScalar.hBounds first; simpa using this
              have hsizev : size.val = first.val - 247 := by rw [size_post, cast_usize_small, i_post]
              have hsz8 : size.val ≤ 8 := by omega
              have hlt2 : i1 < i2 := by assumption
              have hlt2' : i1.val < i2.val := by simpa [UScalar.lt_equiv] using hlt2
              simp [hdl, hA, hB, hC, hD, hav, hsizev]
              omega
            case h2 =>
              have hf256 : first.val < 256 := by have := UScalar.hBounds first; simpa using this
              have hsizev : size.val = first.val - 247 := by rw [size_post, cast_usize_small, i_post]
              have hsz8 : size.val ≤ 8 := by omega
              have hnlt : ¬ i1 < i2 := by assumption
              have hnlt' : ¬ i1.val < i2.val := by simpa [UScalar.lt_equiv] using hnlt
              have hp' : p.val + 1 + size.val ≤ b.length := by omega
              refine WP.spec_bind (header_at_loop1_spec b p size hsz8 hp') ?_
              intro len hlen
              step*
              have hgt : first > 191#u8 ↔ 191 < first.val := by simp [UScalar.lt_equiv]
              simp [hdl, hA, hB, hC, hD, hav, hsizev, hlen, hgt]
              exact ⟨by omega, by omega, by omega⟩
          · have h4 : ¬ first ≥ 248#u8 := by simpa [UScalar.le_equiv] using hD
            simp only [h4, if_false]
            step*
            rw [i1_post]
            simp [hdl, hA, hB, hC, hD, hav, U8.cast_U64_val_eq, i_post]


/-! ## Writing strings and lists -/

attribute [step] extend_u8_spec be_bytes_spec

theorem encStr_nonsingle (s : List Nat) (h : s.length ≠ 1) : encStr s = lenHeader 128 s.length ++ s := by
  match s with
  | [] => simp [encStr]
  | [x] => exact absurd rfl h
  | a :: b :: t => simp [encStr]

theorem usize_lt (x : Std.Usize) : x.val < 2 ^ 64 := by
  have := x.hBounds
  rcases System.Platform.numBits_eq with h | h <;> simp [UScalarTy.numBits, h] at this ⊢ <;> omega

theorem cast_u64_usize (x : Std.Usize) : (UScalar.cast .U64 x).val = x.val := by
  rw [UScalar.cast_val_eq]
  exact Nat.mod_eq_of_lt (by simpa [UScalarTy.U64_numBits_eq] using usize_lt x)

@[step] theorem cast_u8_step (x : Std.Usize) (h : x.val < 256) : lift (UScalar.cast .U8 x) ⦃ y => y.val = x.val ⦄ := by
  simp only [lift, WP.spec_ok]
  rw [UScalar.cast_val_eq]
  exact Nat.mod_eq_of_lt (by simpa [UScalarTy.U8_numBits_eq] using h)

@[step] theorem cast_usize_step (x : Std.U64) (h : x.val ≤ Std.Usize.max) : lift (UScalar.cast .Usize x) ⦃ y => y.val = x.val ⦄ := by
  simp only [lift, WP.spec_ok]
  rw [UScalar.cast_val_eq]
  apply Nat.mod_eq_of_lt
  scalar_tac

@[step] theorem cast_u64_step (x : Std.Usize) : lift (UScalar.cast .U64 x) ⦃ y => y.val = x.val ⦄ := by
  simp only [lift, WP.spec_ok]
  exact cast_u64_usize x

theorem with_length_spec (short : Std.U8) (payload : Slice Std.U8) (hs : short.val = 128 ∨ short.val = 192)
    (hlen : payload.length + 9 ≤ Std.Usize.max) :
    rlp.with_length short payload ⦃ v => bs v.val = lenHeader short.val payload.length ++ bs payload.val ⦄ := by
  unfold rlp.with_length
  by_cases h56 : payload.length < 56
  · have h1 : Slice.len payload < 56#usize := by simp [Slice.len, UScalar.lt_equiv, h56]
    simp only [h1, if_true]
    step*
    all_goals first
      | (rcases hs with hs | hs <;> scalar_tac)
      | (simp_all [bs, lenHeader_short h56]; try omega)
  · have h1 : ¬ Slice.len payload < 56#usize := by simp [Slice.len, UScalar.lt_equiv, h56]
    simp only [h1, if_false]
    step as ⟨n64, hn64⟩
    step as ⟨size, hsz1, hsz2⟩
    have hn : n64.val = payload.length := by rw [hn64]; simp [Slice.len_val]
    rw [hn] at hsz1
    have hszl : (size.val).length = (be payload.length).length := by
      have := congrArg List.length hsz1; simpa [bs] using this
    step*
    all_goals first
      | (rcases hs with hs | hs <;> scalar_tac)
      | (simpa [Slice.length] using hszl)
      | (simp_all [bs, lenHeader_long h56, alloc.vec.Vec.deref]; try omega)

/-! ## Reading an item -/

theorem hdl_zero (q : List Nat) : hdl q 0 = none := by
  cases q <;> simp [hdl]

theorem hdl_le {q : List Nat} {avail : Nat} {l : Bool} {hl n : Nat} (h : hdl q avail = some (l, hl, n)) : hl ≤ avail := by
  cases q with
  | nil => simp [hdl] at h
  | cons f r =>
    simp only [hdl] at h
    split_ifs at h <;> simp only [Option.some.injEq, Prod.mk.injEq, reduceCtorEq] at h <;> (try obtain ⟨rfl, rfl, rfl⟩ := h) <;> omega

theorem hdl_pos {q : List Nat} {avail : Nat} {l : Bool} {hl n : Nat} (h : hdl q avail = some (l, hl, n)) :
    0 < hl + n ∧ (hl = 0 → n = 1) := by
  cases q with
  | nil => simp [hdl] at h
  | cons f r =>
    simp only [hdl] at h
    split_ifs at h <;> simp only [Option.some.injEq, Prod.mk.injEq, reduceCtorEq] at h <;> (try obtain ⟨rfl, rfl, rfl⟩ := h) <;> omega

theorem hdl_enc_hdr {c n : Nat} (hc : c = 128 ∨ c = 192) (h64 : n < 2 ^ 64) (rest : List Nat) (avail : Nat)
    (hav : (lenHeader c n).length ≤ avail) :
    hdl (lenHeader c n ++ rest) avail = some (decide (c = 192), (lenHeader c n).length, n) := by
  by_cases h56 : n < 56
  · rw [lenHeader_short h56] at hav ⊢
    have hav1 : 1 ≤ avail := by simpa using hav
    have ha : avail ≠ 0 := by omega
    rcases hc with rfl | rfl
    · simp [hdl, ha, show ¬ 128 + n < 128 by omega, show 128 + n ≤ 183 by omega]
    · simp [hdl, ha, show ¬ 192 + n < 128 by omega, show ¬ 192 + n ≤ 183 by omega, show ¬ 192 + n ≤ 191 by omega,
        show ¬ 248 ≤ 192 + n by omega]
  · rw [lenHeader_long h56] at hav ⊢
    have h1 := be_length_ge_one h56
    have h2 := be_length_le h64
    have hv := val_be n
    have ht : (be n ++ rest).take (be n).length = be n := by simp
    have hav1 : (be n).length + 1 ≤ avail := by simpa using hav
    have ha : avail ≠ 0 := by omega
    rcases hc with rfl | rfl
    · simp [hdl, ha, show ¬ 128 + 55 + (be n).length < 128 by omega,
        show ¬ 128 + 55 + (be n).length ≤ 183 by omega, show 128 + 55 + (be n).length ≤ 191 by omega,
        show 128 + 55 + (be n).length - 183 = (be n).length by omega, show ¬ 8 < (be n).length by omega,
        show ¬ avail < 1 + (be n).length by omega, hv, ht] <;> omega
    · simp [hdl, ha, show ¬ 192 + 55 + (be n).length < 128 by omega,
        show ¬ 192 + 55 + (be n).length ≤ 183 by omega, show ¬ 192 + 55 + (be n).length ≤ 191 by omega,
        show 248 ≤ 192 + 55 + (be n).length by omega, show 192 + 55 + (be n).length - 247 = (be n).length by omega,
        show ¬ 8 < (be n).length by omega, show ¬ avail < 1 + (be n).length by omega, hv, ht] <;> omega


def viewOf (it : rlp.Item) : Bool × Nat × Nat × Nat := (it.is_list, it.start.val, it.head.val, it.«end».val)

/-- What `read_at` reads: the header says how long the payload is, and the payload must lie inside the input. -/
def readL (q : List Nat) (p limit : Nat) : Option (Bool × Nat × Nat × Nat) :=
  match hdl q (limit - p) with
  | none => none
  | some (l, hl, n) => if n ≤ limit - p - hl then some (l, p, p + hl, p + hl + n) else none

theorem read_at_spec (b : Slice Std.U8) (p limit : Std.Usize) (hl : limit.val ≤ b.length) :
    rlp.read_at b p limit ⦃ r => r.map viewOf = readL ((bs b.val).drop p.val) p.val limit.val ⦄ := by
  unfold rlp.read_at
  refine WP.spec_bind (header_at_spec b p limit hl) ?_
  intro o ho
  cases o with
  | none =>
    simp only [WP.spec_ok]
    simp [readL, ← ho]
  | some t =>
    obtain ⟨l, head, len⟩ := t
    simp only [Option.map_some] at ho
    have hh : hdl ((bs b.val).drop p.val) (limit.val - p.val) = some (l, head.val, len.val) := ho.symm
    have hle := hdl_le hh
    have hpos := hdl_pos hh
    have hne : limit.val - p.val ≠ 0 := fun h => by rw [h, hdl_zero] at hh; cases hh
    have hpl : p.val < limit.val := by omega
    step*
    all_goals (simp_all [readL, viewOf, UScalar.lt_equiv]; try omega)


theorem string_spec (b : Slice Std.U8) (h : b.length + 9 ≤ Std.Usize.max) :
    rlp.string b ⦃ v => bs v.val = encStr (bs b.val) ⦄ := by
  unfold rlp.string
  by_cases h1 : b.length = 1
  · have e : Slice.len b = 1#usize := by simp [Slice.len, UScalar.eq_equiv, h1]
    simp only [e, if_true]
    have hb : 0 < b.length := by omega
    step as ⟨x, x_post⟩
    obtain ⟨a, ha⟩ : ∃ a, b.val = [a] := List.length_eq_one_iff.mp h1
    have hx : x = a := by rw [x_post]; simp [ha]
    subst hx
    by_cases hx : x.val < 128
    · have : x < 128#u8 := by simpa [UScalar.lt_equiv] using hx
      simp only [this, if_true]
      refine WP.spec_mono (alloc.vec.Vec.push_spec (alloc.vec.Vec.new Std.U8) x (by simp; scalar_tac)) ?_
      intro v hv
      simp [hv, bs, ha, encStr, hx]
    · have : ¬ x < 128#u8 := by simpa [UScalar.lt_equiv] using hx
      simp only [this, if_false]
      refine WP.spec_mono (with_length_spec 128#u8 b (Or.inl rfl) h) ?_
      intro v hv
      rw [hv]
      simp [ha, bs, encStr, hx, lenHeader_short]
  · have e : ¬ Slice.len b = 1#usize := by simp [Slice.len, UScalar.eq_equiv, h1]
    simp only [e, if_false]
    refine WP.spec_mono (with_length_spec 128#u8 b (Or.inl rfl) h) ?_
    intro v hv
    rw [hv, encStr_nonsingle _ (by simpa [bs] using h1)]
    simp [bs]

theorem list_of_spec (items : Slice Std.U8) (h : items.length + 9 ≤ Std.Usize.max) :
    rlp.list_of items ⦃ v => bs v.val = lenHeader 192 items.length ++ bs items.val ⦄ := by
  unfold rlp.list_of
  exact with_length_spec 192#u8 items (Or.inr rfl) h


/-! ## What reading an encoding gives -/

open zk_rlp.Spec (isList payload hdrLen IsView)

theorem payload_length_lt {x : Item} (hf : Fits x) : (payload x).length < 2 ^ 64 := by
  cases x with
  | str s => exact hf
  | list xs => exact hf.1

/-- How an item is written: a byte below 0x80 as itself, anything else as a header and its payload. -/
theorem enc_cases (x : Item) :
    (∃ c, x = .str [c] ∧ c < 128 ∧ enc x = [c]) ∨
    (enc x = lenHeader (if isList x then 192 else 128) (payload x).length ++ payload x) := by
  cases x with
  | str s =>
    by_cases hs : ∃ c, s = [c] ∧ c < 128
    · obtain ⟨c, rfl, hc⟩ := hs
      left; exact ⟨c, rfl, hc, by simp [enc, encStr, hc]⟩
    · right
      have : ∀ c, s = [c] → 128 ≤ c := by
        intro c hc; by_contra h; exact hs ⟨c, hc, by omega⟩
      simp [enc, encStr_eq this, isList, payload]
  | list xs =>
    right
    simp [enc, isList, payload]

theorem hdl_enc (x : Item) (hf : Fits x) (rest : List Nat) (avail : Nat) (hav : (enc x).length ≤ avail) :
    hdl (enc x ++ rest) avail = some (isList x, hdrLen x, (payload x).length) := by
  have h64 := payload_length_lt hf
  rcases enc_cases x with ⟨c, rfl, hc, he⟩ | he
  · rw [he] at hav ⊢
    simp only [List.singleton_append, List.length_singleton] at hav ⊢
    have : hdrLen (.str [c]) = 0 := by simp [hdrLen, he, payload]
    rw [this]
    simp [hdl, show avail ≠ 0 by omega, hc, isList, payload]
  · have hhd : hdrLen x = (lenHeader (if isList x then 192 else 128) (payload x).length).length := by
      simp only [hdrLen]; rw [he]; simp
    have hav' : (lenHeader (if isList x then 192 else 128) (payload x).length).length ≤ avail := by
      have := congrArg List.length he
      simp at this
      omega
    rw [he, List.append_assoc, hdl_enc_hdr (by cases isList x <;> simp) h64 _ avail hav', hhd]
    cases isList x <;> simp

theorem hdl_trunc_hdr {c n : Nat} (hc : c = 128 ∨ c = 192) (h64 : n < 2 ^ 64) {k : Nat} (hk : k < (lenHeader c n).length) :
    hdl ((lenHeader c n).take k) k = none := by
  by_cases h56 : n < 56
  · rw [lenHeader_short h56] at hk ⊢
    have : k = 0 := by simpa using hk
    subst this; simp [hdl]
  · rw [lenHeader_long h56] at hk ⊢
    have h1 := be_length_ge_one h56
    have h2 := be_length_le h64
    rcases Nat.eq_zero_or_pos k with rfl | hkpos
    · simp [hdl]
    · obtain ⟨j, rfl⟩ : ∃ j, k = j + 1 := ⟨k - 1, by omega⟩
      simp only [List.take_succ_cons]
      simp only [List.length_cons] at hk
      rcases hc with rfl | rfl
      · simp [hdl, show ¬ 128 + 55 + (be n).length < 128 by omega, show ¬ 128 + 55 + (be n).length ≤ 183 by omega,
          show 128 + 55 + (be n).length ≤ 191 by omega, show 128 + 55 + (be n).length - 183 = (be n).length by omega]
        omega
      · simp [hdl, show ¬ 192 + 55 + (be n).length < 128 by omega, show ¬ 192 + 55 + (be n).length ≤ 183 by omega,
          show ¬ 192 + 55 + (be n).length ≤ 191 by omega, show 248 ≤ 192 + 55 + (be n).length by omega,
          show 192 + 55 + (be n).length - 247 = (be n).length by omega]
        omega

theorem hdl_trunc (x : Item) (hf : Fits x) {k : Nat} (hk : k < (enc x).length) :
    hdl ((enc x).take k) k = none ∨
    (hdl ((enc x).take k) k = some (isList x, hdrLen x, (payload x).length) ∧ hdrLen x ≤ k ∧ k < hdrLen x + (payload x).length) := by
  have h64 := payload_length_lt hf
  rcases enc_cases x with ⟨c, rfl, hc, he⟩ | he
  · left
    rw [he] at hk ⊢
    have : k = 0 := by simpa using hk
    subst this; simp [hdl]
  · have hhd : hdrLen x = (lenHeader (if isList x then 192 else 128) (payload x).length).length := by
      simp only [hdrLen]; rw [he]; simp
    have hc : (if isList x then 192 else 128) = 128 ∨ (if isList x then 192 else 128) = 192 := by cases isList x <;> simp
    by_cases hkh : k < hdrLen x
    · left
      rw [he, List.take_append_of_le_length (by omega)]
      rw [hhd] at hkh
      exact hdl_trunc_hdr hc h64 hkh
    · right
      have hkh' : (lenHeader (if isList x then 192 else 128) (payload x).length).length ≤ k := by rw [← hhd]; omega
      have hlen := congrArg List.length he
      simp at hlen
      refine ⟨?_, by omega, by omega⟩
      rw [he, List.take_append, List.take_of_length_le hkh', hdl_enc_hdr hc h64 _ k hkh', ← hhd]
      cases isList x <;> simp

theorem read_enc (x : Item) (hf : Fits x) (b : Slice Std.U8) (rest : List Nat) (hb : bs b.val = enc x ++ rest) :
    rlp.read b ⦃ r => ∃ it, r = some it ∧ IsView it x 0 ⦄ := by
  unfold rlp.read
  generalize hlen_def : Slice.len b = len
  have hlen : len.val = b.length := by rw [← hlen_def]; exact Slice.len_val b
  refine WP.spec_mono (read_at_spec b 0#usize len (by simp [hlen])) ?_
  intro r hr
  have hbl : (bs b.val).length = b.length := by simp [bs]
  have hlt : (enc x).length ≤ b.length := by rw [← hbl, hb]; simp
  have hh := hdl_enc x hf rest b.length hlt
  have hlen' : (enc x).length = hdrLen x + (payload x).length := by
    have : (payload x).length ≤ (enc x).length := by
      rcases enc_cases x with ⟨c, rfl, hc, he⟩ | he
      · simp [he, payload]
      · rw [he]; simp
    simp [hdrLen]; omega
  simp only [readL, show (0#usize).val = 0 from rfl, Nat.zero_add, Nat.sub_zero] at hr
  rw [show (bs b.val).drop 0 = enc x ++ rest by simp [hb]] at hr
  rw [hlen] at hr
  rw [hh] at hr
  simp only [] at hr
  rw [if_pos (by omega)] at hr
  obtain ⟨it, hit, hv⟩ := Option.map_eq_some_iff.mp hr
  refine ⟨it, hit, ?_⟩
  simp only [viewOf, Prod.mk.injEq] at hv
  obtain ⟨h1, h2, h3, h4⟩ := hv
  refine ⟨h1, by simpa using h2, by simpa using h3, by simp at h4 ⊢; omega⟩


theorem read_truncated (x : Item) (hf : Fits x) (hl : (enc x).length < limit64) {k : Nat} (hk : k < (enc x).length)
    (b : Slice Std.U8) (hb : bs b.val = (enc x).take k) : rlp.read b ⦃ r => r = none ⦄ := by
  unfold rlp.read
  generalize hlen_def : Slice.len b = len
  have hlen : len.val = b.length := by rw [← hlen_def]; exact Slice.len_val b
  refine WP.spec_mono (read_at_spec b 0#usize len (by simp [hlen])) ?_
  intro r hr
  have hbl : (bs b.val).length = b.length := by simp [bs]
  have hkb : b.length = k := by
    rw [← hbl, hb]; simp; omega
  simp only [readL, show (0#usize).val = 0 from rfl, Nat.zero_add, Nat.sub_zero] at hr
  rw [show (bs b.val).drop 0 = (enc x).take k by simp [hb], hlen, hkb] at hr
  rcases hdl_trunc x hf hk with h | ⟨h, hge, hlt⟩
  · rw [h] at hr
    simpa using hr
  · rw [h] at hr
    simp only [] at hr
    rw [if_neg (by omega)] at hr
    simpa using hr

theorem read_inside (b : Slice Std.U8) :
    rlp.read b ⦃ r => ∀ it, r = some it →
      it.start.val = 0 ∧ 0 < it.«end».val ∧ it.head.val ≤ it.«end».val ∧ it.«end».val ≤ b.length ⦄ := by
  unfold rlp.read
  generalize hlen_def : Slice.len b = len
  have hlen : len.val = b.length := by rw [← hlen_def]; exact Slice.len_val b
  refine WP.spec_mono (read_at_spec b 0#usize len (by simp [hlen])) ?_
  intro r hr it hit
  subst hit
  simp only [readL, show (0#usize).val = 0 from rfl, Nat.zero_add, Nat.sub_zero] at hr
  rw [hlen] at hr
  cases hh : hdl ((bs b.val).drop 0) b.length with
  | none => rw [hh] at hr; simp at hr
  | some t =>
    obtain ⟨l, hl, n⟩ := t
    rw [hh] at hr
    simp only [] at hr
    have hle := hdl_le hh
    have hpos := hdl_pos hh
    by_cases hn : n ≤ b.length - hl
    · rw [if_pos hn] at hr
      simp only [Option.map_some, viewOf, Option.some.injEq, Prod.mk.injEq] at hr
      obtain ⟨_, h2, h3, h4⟩ := hr
      omega
    · rw [if_neg hn] at hr; simp at hr

end zk_rlp.Proof
