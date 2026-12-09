-- Needs no review (see Proofs.lean). The small functions of trie.rs: nibbles, hex-prefix, the reference to a node, the indexing of the keys, the group of keys with a nibble.
import ZkRlp.TrieShared
import ZkRlp.ReadL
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
      have hbl : bytes.val.length = bytes.length := rfl
      have hol : o.length = 2 * j.val := by
        have h := congrArg List.length hoj
        rw [nibbles_length, List.length_take] at h
        simp only [bs, List.length_map] at h
        have ho' : o.val.length = o.length := rfl
        omega
      have hpush : o.length < Std.Usize.max := by
        have := usize_max_big
        omega
      step as ⟨x, hx⟩
      step as ⟨i3, hi3⟩
      step as ⟨out1, hout1⟩
      step as ⟨i4, hi4⟩
      have hpush2 : out1.length < Std.Usize.max := by
        have : out1.val.length = o.val.length + 1 := by simp [hout1]
        have := usize_max_big
        have h2 : o.val.length = o.length := rfl
        have h3 : out1.val.length = out1.length := rfl
        omega
      step as ⟨out2, hout2⟩
      step as ⟨i5, hi5⟩
      try simp only [WP.spec_ok]
      refine ⟨by omega, ?_, by omega⟩
      have hxv : (bs bytes.val)[j.val]? = some x.val := by
        simp [bs, hx, List.getElem?_eq_getElem (show j.val < bytes.val.length by simpa using hj')]
      rw [hi5, List.take_succ, hxv]
      simp only [Option.toList_some, nibbles_append, ← hoj]
      simp [bs, hout2, hout1, nibbles_cons, nibbles, hi3, hi4]
    · have hjn : j.val = bytes.length := by
        have : ¬ j.val < bytes.length := by simpa [Slice.len, UScalar.lt_equiv] using hlt
        omega
      simp only [hlt, if_false, WP.spec_ok]
      have hbl : bytes.val.length = bytes.length := rfl
      have htl : (bs bytes.val).take bytes.val.length = bs bytes.val := by
        apply List.take_of_length_le; simp [bs]
      rw [hoj, hjn, ← hbl, htl]
  · exact ⟨hi, ho⟩


theorem nibbles_spec (bytes : Slice Std.U8) (hb : bytes.length ≤ 100) :
    trie.nibbles bytes ⦃ r => bs r.val = nibbles (bs bytes.val) ⦄ := by
  unfold trie.nibbles
  exact nibbles_loop_spec bytes hb _ 0#usize (by simp) (by simp [bs, nibbles])

end zk_rlp.Proof
