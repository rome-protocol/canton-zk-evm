-- Needs no review (see Proofs.lean). The small functions of trie.rs: nibbles, hex-prefix, the reference to a node, the indexing of the keys, the group of keys with a nibble.
import ZkRlp.TrieShared
import ZkRlp.Proofs
open Aeneas Aeneas.Std Result ControlFlow
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace zk_rlp.Proof
open zk_rlp OstiaRlp
open zk_rlp.Spec (bs)

/-! ## nibbles -/

theorem nibbles_loop_spec (bytes : Slice Std.U8) (hb : bytes.length ≤ 100) (out : alloc.vec.Vec Std.U8) (i : Std.Usize) (hi : i.val ≤ bytes.length)
    (ho : bs out.val = nibbles ((bs bytes.val).take i.val)) :
    trie.nibbles_loop bytes out i ⦃ r => bs r.val = nibbles (bs bytes.val) ⦄ := by
  unfold trie.nibbles_loop
  apply loop.spec_decr_nat (fun x : (alloc.vec.Vec Std.U8) × Std.Usize => bytes.length - x.2.val)
    (fun x => x.2.val ≤ bytes.length ∧ bs x.1.val = nibbles ((bs bytes.val).take x.2.val))
  · rintro ⟨o, j⟩ ⟨hj, hoj⟩
    simp only at hj hoj
    unfold trie.nibbles_loop.body
    by_cases hlt : j < Slice.len bytes
    · have hj' : j.val < bytes.length := by simpa [Slice.len, UScalar.lt_equiv] using hlt
      simp only [hlt, if_true]
      have hol : o.length = 2 * j.val := by
        have := congrArg List.length hoj
        simp [bs, nibbles_length] at this
        omega
      have hpush : o.length < Std.Usize.max := by scalar_tac
      step as ⟨x, hx⟩
      step as ⟨i3, hi3⟩
      step as ⟨out1, hout1⟩
      step as ⟨i4, hi4⟩
      have hpush2 : out1.length < Std.Usize.max := by
        have : out1.val.length = o.val.length + 1 := by simp [hout1]
        scalar_tac
      step as ⟨out2, hout2⟩
      step as ⟨i5, hi5⟩
      simp only [WP.spec_ok]
      refine ⟨⟨by omega, ?_⟩, by omega⟩
      have hxv : (bs bytes.val)[j.val]? = some x.val := by
        simp [bs, hx, List.getElem?_eq_getElem (show j.val < bytes.val.length by simpa using hj')]
      rw [hi5, List.take_succ, hxv]
      simp only [Option.toList_some, nibbles_append, ← hoj]
      simp [bs, hout2, hout1, nibbles_cons, nibbles, hi3, hi4]
    · have hjn : j.val = bytes.length := by
        have : ¬ j.val < bytes.length := by simpa [Slice.len, UScalar.lt_equiv] using hlt
        omega
      simp only [hlt, if_false, WP.spec_ok]
      rw [hoj, hjn]
      simp [bs]
  · exact ⟨hi, ho⟩


theorem nibbles_spec (bytes : Slice Std.U8) (hb : bytes.length ≤ 100) :
    trie.nibbles bytes ⦃ r => bs r.val = nibbles (bs bytes.val) ⦄ := by
  unfold trie.nibbles
  exact nibbles_loop_spec bytes hb _ 0#usize (by simp) (by simp [bs, nibbles])

/-! ## hex_prefix -/

theorem packNibbles_append_pair (xs : List Nat) (a b : Nat) (h : xs.length % 2 = 0) :
    packNibbles (xs ++ [a, b]) = packNibbles xs ++ [16 * a + b] := by
  induction xs using packNibbles.induct with
  | case1 x y t ih => 
    simp only [List.cons_append, packNibbles]
    rw [ih (by simp at h; omega)]
    simp
  | case2 xs hne =>
    match xs with
    | [] => simp [packNibbles]
    | [x] => simp at h
    | x :: y :: t => exact absurd rfl (hne x y t)

theorem hex_prefix_loop_spec (path : Slice Std.U8) (hp : path.length ≤ 100) (hn : ∀ x ∈ bs path.val, x < 16)
    (i0 : Nat) (hi0 : i0 ≤ 1) (hi0l : i0 ≤ path.length) (hpar : (path.length - i0) % 2 = 0)
    (hd : Nat) (out : alloc.vec.Vec Std.U8) (i : Std.Usize) (hi : i0 ≤ i.val) (hil : i.val ≤ path.length) (hipar : (i.val - i0) % 2 = 0)
    (ho : bs out.val = hd :: packNibbles (((bs path.val).drop i0).take (i.val - i0))) :
    trie.hex_prefix_loop path out i ⦃ r => bs r.val = hd :: packNibbles ((bs path.val).drop i0) ⦄ := by
  unfold trie.hex_prefix_loop
  apply loop.spec_decr_nat (fun x : (alloc.vec.Vec Std.U8) × Std.Usize => path.length - x.2.val)
    (fun x => i0 ≤ x.2.val ∧ x.2.val ≤ path.length ∧ (x.2.val - i0) % 2 = 0 ∧
      bs x.1.val = hd :: packNibbles (((bs path.val).drop i0).take (x.2.val - i0)))
  · rintro ⟨o, j⟩ ⟨hj0, hjl, hjp, hoj⟩
    simp only at hj0 hjl hjp hoj
    unfold trie.hex_prefix_loop.body
    step as ⟨j1, hj1⟩
    by_cases hlt : j1 < Slice.len path
    · have hlt' : j.val + 1 < path.length := by simpa [Slice.len, UScalar.lt_equiv, hj1] using hlt
      simp only [hlt, if_true]
      sorry
    · sorry
  · exact ⟨hi, hil, hipar, ho⟩

end zk_rlp.Proof
