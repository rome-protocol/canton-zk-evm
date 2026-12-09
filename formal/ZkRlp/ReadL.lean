-- Needs no review (see Proofs.lean). What reading an item at a place of a buffer gives: lemmas shared by the proofs about `is_canonical` and `list`.
import ZkRlp.Proofs
open Aeneas Aeneas.Std Result ControlFlow
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace zk_rlp.Proof
open zk_rlp OstiaRlp
open zk_rlp.Spec (bs isList payload hdrLen IsView IsViews)

theorem read_spec (b : Slice Std.U8) : rlp.read b ⦃ r => r.map viewOf = readL (bs b.val) 0 b.length ⦄ := by
  unfold rlp.read
  generalize hlen_def : Slice.len b = len
  have hlen : len.val = b.length := by rw [← hlen_def]; exact Slice.len_val b
  refine WP.spec_mono (read_at_spec b 0#usize len (by simp [hlen])) ?_
  intro r hr
  simpa [show (0#usize).val = 0 from rfl, hlen] using hr

theorem enc_len_eq (x : Item) : (enc x).length = hdrLen x + (payload x).length := by
  have : (payload x).length ≤ (enc x).length := by
    rcases enc_cases x with ⟨c, rfl, hc, he⟩ | he
    · simp [he, payload]
    · rw [he]; simp
  simp [hdrLen]; omega

theorem readL_enc (x : Item) (hf : Fits x) (q rest : List Nat) (hq : q = enc x ++ rest) (p limit : Nat) (hlim : (enc x).length ≤ limit - p) :
    readL q p limit = some (isList x, p, p + hdrLen x, p + (enc x).length) := by
  unfold readL
  rw [hq, hdl_enc x hf rest (limit - p) hlim]
  simp only
  have h := enc_len_eq x
  rw [if_pos (by omega)]
  simp only [Option.some.injEq, Prod.mk.injEq, true_and]
  omega

/-- A list's first byte is at least 0xc0. -/
theorem hdl_list_head {q : List Nat} {avail hl n : Nat} (h : hdl q avail = some (true, hl, n)) : ∃ f, q.head? = some f ∧ 192 ≤ f := by
  cases q with
  | nil => simp [hdl] at h
  | cons f r =>
    refine ⟨f, rfl, ?_⟩
    simp only [hdl] at h
    split_ifs at h <;> simp_all <;> omega

theorem readL_some {q : List Nat} {p limit a b c : Nat} {l : Bool} (h : readL q p limit = some (l, a, b, c)) :
    ∃ hl n, hdl q (limit - p) = some (l, hl, n) ∧ n ≤ limit - p - hl ∧ a = p ∧ b = p + hl ∧ c = p + hl + n := by
  unfold readL at h
  cases hh : hdl q (limit - p) with
  | none => rw [hh] at h; simp at h
  | some t =>
    obtain ⟨l', hl, n⟩ := t
    rw [hh] at h
    simp only at h
    by_cases hn : n ≤ limit - p - hl
    · rw [if_pos hn] at h
      simp only [Option.some.injEq, Prod.mk.injEq] at h
      obtain ⟨rfl, rfl, rfl, rfl⟩ := h
      exact ⟨hl, n, rfl, hn, rfl, rfl, rfl⟩
    · rw [if_neg hn] at h
      cases h

theorem readL_of {q : List Nat} {p limit hl n : Nat} {l' : Bool} (h : hdl q (limit - p) = some (l', hl, n)) (hn : n ≤ limit - p - hl) :
    readL q p limit = some (l', p, p + hl, p + hl + n) := by
  unfold readL
  rw [h]
  simp only
  rw [if_pos hn]

theorem usize_max_big : 2 ^ 32 - 1 ≤ Std.Usize.max := by
  rcases System.Platform.numBits_eq with h | h
  all_goals first
    | (simp [Std.Usize.max, Std.Usize.numBits, h]; done)
    | (simp [Std.Usize.max, Usize.numBits, h]; done)
    | (simp [Std.Usize.max, UScalar.max, UScalarTy.numBits, Std.Usize.numBits, h]; done)
    | (unfold Std.Usize.max; simp [Std.Usize.numBits, h]; done)
    | scalar_tac

theorem bs_bytes (l : List Std.U8) : Bytes (bs l) := by
  intro d hd
  simp only [bs, List.mem_map] at hd
  obtain ⟨x, _, rfl⟩ := hd
  have := UScalar.hBounds x
  simpa using this

/-- A list's header is at least one byte. -/
theorem hdl_list_hl_pos {q : List Nat} {avail hl n : Nat} (h : hdl q avail = some (true, hl, n)) : 1 ≤ hl := by
  cases q with
  | nil => simp [hdl] at h
  | cons f r =>
    simp only [hdl] at h
    split_ifs at h <;> simp_all <;> omega

end zk_rlp.Proof
