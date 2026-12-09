-- Needs no review (see Proofs.lean). The small functions of header.rs: the 32 bytes of a string item, and the number a string item holds.
import ZkRlp.ReadL
open Aeneas Aeneas.Std Result ControlFlow
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace zk_rlp.Proof
open zk_rlp OstiaRlp
open zk_rlp.Spec (bs isList payload hdrLen IsView IsViews)

theorem word_spec (b : Slice Std.U8) (item : rlp.Item) (h1 : item.start.val ≤ item.head.val) (h2 : item.head.val ≤ item.«end».val)
    (h3 : item.«end».val ≤ b.length) :
    header.word b item ⦃ r => r.map (fun a => bs a.val) =
      (if item.is_list = false ∧ item.«end».val - item.head.val = 32 then some (((bs b.val).drop item.head.val).take 32) else none) ⦄ := by
  unfold header.word
  by_cases hl : item.is_list = true
  · simp [hl]
  · have hl' : item.is_list = false := by simpa using hl
    simp only [hl, Bool.false_eq_true, if_false]
    step*
    · rename_i hr
      rw [hr] at r_post
      obtain ⟨hra, hral⟩ := r_post
      have hlen32 : item.«end».val - item.head.val = 32 := by rw [← s_post1]; have := congrArg List.length hra; simpa [hral] using this.symm
      simp [hl', hlen32, bs, hra, s_post, List.slice]
    · rename_i e hr
      rw [hr] at r_post
      have hne : item.«end».val - item.head.val ≠ 32 := by rw [← s_post1]; exact r_post
      simp [hne]

set_option maxRecDepth 100000 in
theorem number_loop_spec (b : Slice Std.U8) (stop : Std.Usize) (hstop : stop.val ≤ b.length) (j0 : Nat) (hj0 : j0 ≤ stop.val)
    (hlen : stop.val - j0 ≤ 8) (n : Std.U64) (j : Std.Usize) (hj : j0 ≤ j.val) (hjs : j.val ≤ stop.val)
    (hn : n.val = val (((bs b.val).drop j0).take (j.val - j0))) :
    header.number_loop0 b stop n j ⦃ r => r.val = val (((bs b.val).drop j0).take (stop.val - j0)) ⦄ := by
  unfold header.number_loop0
  apply loop.spec_decr_nat (fun x : Std.U64 × Std.Usize => stop.val - x.2.val)
    (fun x => j0 ≤ x.2.val ∧ x.2.val ≤ stop.val ∧ x.1.val = val (((bs b.val).drop j0).take (x.2.val - j0)))
  · rintro ⟨m, k⟩ ⟨hk0, hks, hm⟩
    simp only at hk0 hks hm
    unfold header.number_loop0.body
    by_cases hlt : k < stop
    · have hlt' : k.val < stop.val := by simpa [UScalar.lt_equiv] using hlt
      simp only [hlt, if_true]
      have hbytes : Bytes (bs b.val) := bs_bytes b.val
      have hbb : b.val.length = b.length := rfl
      have hmlt : m.val < 256 ^ (k.val - j0) := by
        rw [hm]
        have := val_lt (l := ((bs b.val).drop j0).take (k.val - j0)) (fun d hd => hbytes d (List.mem_of_mem_drop (List.mem_of_mem_take hd)))
        have hl : (((bs b.val).drop j0).take (k.val - j0)).length = k.val - j0 := by simp [bs]; omega
        rw [hl] at this
        exact this
      have h256 : 256 ^ (k.val - j0) ≤ 256 ^ 7 := Nat.pow_le_pow_right (n := 256) (by norm_num) (show k.val - j0 ≤ 7 by omega)
      have hmul : m.val * 256 + 255 ≤ Std.U64.max := by
        have h1 : (256 ^ 7 : Nat) * 256 = 2 ^ 64 := by norm_num
        have h2 : m.val * 256 + 255 < 2 ^ 64 := by nlinarith
        scalar_tac
      have hkb : k.val < b.val.length := by omega
      step as ⟨i2, hi2⟩
      step as ⟨i3, hi3⟩
      step as ⟨i4, hi4⟩
      step as ⟨n1, hn1⟩
      step as ⟨i5, hi5⟩
      try simp only [WP.spec_ok]
      refine ⟨by omega, by omega, ?_, by omega⟩
      have hget : ((bs b.val).drop j0)[k.val - j0]? = some i3.val := by
        rw [List.getElem?_drop, show j0 + (k.val - j0) = k.val by omega]
        simp [bs, hi3, List.getElem?_eq_getElem hkb]
      rw [hi5, show k.val + 1 - j0 = (k.val - j0) + 1 by omega, List.take_succ, hget, Option.toList_some, val_append, ← hm]
      have h8 : i3.val < 256 := by have := UScalar.hBounds i3; simpa using this
      have hi4v : i4.val = i3.val := by
        rw [hi4, UScalar.cast_val_eq]
        simp only [UScalarTy.U64_numBits_eq]
        exact Nat.mod_eq_of_lt (by omega)
      omega
    · have hks' : k.val = stop.val := by
        have : ¬ k.val < stop.val := by simpa [UScalar.lt_equiv] using hlt
        omega
      simp only [hlt, if_false, WP.spec_ok]
      rw [hm, hks']
  · exact ⟨hj, hjs, hn⟩

set_option maxRecDepth 100000 in
theorem number_spec (b : Slice Std.U8) (item : rlp.Item) (h1 : item.start.val ≤ item.head.val) (h2 : item.head.val ≤ item.«end».val)
    (h3 : item.«end».val ≤ b.length) :
    header.number b item ⦃ r => r.map (fun n => n.val) =
      (if item.is_list = false ∧ item.«end».val - item.head.val ≤ 8 ∧ (item.head.val < item.«end».val → (bs b.val)[item.head.val]? ≠ some 0)
        then some (val (((bs b.val).drop item.head.val).take (item.«end».val - item.head.val))) else none) ⦄ := by
  unfold header.number
  have hbb : b.val.length = b.length := rfl
  by_cases hl : item.is_list = true
  · simp [hl]
  · have hl' : item.is_list = false := by simpa using hl
    simp only [hl, Bool.false_eq_true, if_false]
    step as ⟨i, hi⟩
    by_cases h8 : i > 8#usize
    · simp only [h8, if_true, WP.spec_ok]
      have : ¬ (item.«end».val - item.head.val ≤ 8) := by
        have : 8 < i.val := by simpa [UScalar.lt_equiv] using h8
        omega
      simp [hl', this]
    · simp only [h8, if_false]
      have h8' : item.«end».val - item.head.val ≤ 8 := by
        have : ¬ 8 < i.val := by simpa [UScalar.lt_equiv] using h8
        omega
      by_cases hne : item.«end» > item.head
      · simp only [hne, if_true]
        have hne' : item.head.val < item.«end».val := by simpa [UScalar.lt_equiv] using hne
        have hhb : item.head.val < b.val.length := by omega
        step as ⟨i1, hi1⟩
        by_cases hz : i1 = 0#u8
        · simp only [hz, if_true, WP.spec_ok]
          have : (bs b.val)[item.head.val]? = some 0 := by
            simp [bs, hi1, hz, List.getElem?_eq_getElem hhb]
            rw [hi1] at hz
            simpa using congrArg UScalar.val hz
          simp [hl', h8', hne', this]
        · simp only [hz, if_false]
          have hz' : (bs b.val)[item.head.val]? ≠ some 0 := by
            simp [bs, List.getElem?_eq_getElem hhb]
            intro h
            apply hz
            rw [hi1]
            exact UScalar.eq_of_val_eq (by simpa using h)
          refine WP.spec_bind (number_loop_spec b item.«end» h3 item.head.val h2 (by omega) 0#u64 item.head le_rfl h2 (by simp [val])) ?_
          intro n hn
          simp [hl', h8', hz', hn]
      · simp only [hne, if_false]
        have hne' : ¬ item.head.val < item.«end».val := by simpa [UScalar.lt_equiv] using hne
        refine WP.spec_bind (number_loop_spec b item.«end» h3 item.head.val h2 (by omega) 0#u64 item.head le_rfl h2 (by simp [val])) ?_
        intro n hn
        simp [hl', h8', hne', hn]

end zk_rlp.Proof
