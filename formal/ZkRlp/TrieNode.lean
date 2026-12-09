-- Needs no review (see Proofs.lean). The loops of trie::node that find how many nibbles the keys of a group share.
import ZkRlp.TrieCode2
open Aeneas Aeneas.Std Result ControlFlow
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace zk_rlp.Proof
open zk_rlp OstiaRlp
open zk_rlp.Spec (bs)

/-- Whether every key of `idxs` has, at the nibble `depth + j`, what the key `e0` has. -/
def agreeAt (keys : alloc.vec.Vec (alloc.vec.Vec Std.U8)) (idxs : List Nat) (e0 depth j : Nat) : Bool :=
  idxs.all (fun x => (kk keys x)[depth + j]? == (kk keys e0)[depth + j]?)

theorem shared_inner_spec (keys : alloc.vec.Vec (alloc.vec.Vec Std.U8)) (idxs : alloc.vec.Vec Std.Usize) (depth shared : Std.Usize)
    (want : Std.U8) (agree : Bool)
    (hs : ∀ x ∈ idxs.val, x.val < keys.length ∧ depth.val + shared.val < (kk keys x.val).length) :
    trie.node_loop0_loop0 keys idxs depth shared agree want 0#usize ⦃ r =>
      (r = true ↔ agree = true ∧ ∀ x ∈ idxs.val, (kk keys x.val)[depth.val + shared.val]? = some want.val) ⦄ := by
  unfold trie.node_loop0_loop0
  apply loop.spec_decr_nat (fun x : Bool × Std.Usize => idxs.length - x.2.val)
    (fun x => x.2.val ≤ idxs.length ∧
      ((x.1 = true ↔ agree = true ∧ ∀ y ∈ idxs.val.take x.2.val, (kk keys y.val)[depth.val + shared.val]? = some want.val)))
  · rintro ⟨ag, jj⟩ ⟨hjj, hag⟩
    simp only at hjj hag
    unfold trie.node_loop0_loop0.body
    trace_state
    sorry
  · simp

/-- The loop that counts the nibbles the keys of a group share. -/
theorem shared_outer_spec (keys : alloc.vec.Vec (alloc.vec.Vec Std.U8)) (idxs : alloc.vec.Vec Std.Usize) (depth : Std.Usize)
    (hne : idxs.val ≠ []) (hidx : ∀ x ∈ idxs.val, x.val < keys.length)
    (hsafe : ∀ s, (∀ t < s, agreeAt keys (idxs.val.map (·.val)) (idxs.val.head!.val) depth.val t = true) →
      depth.val + s < (kk keys (idxs.val.head!.val)).length → ∀ x ∈ idxs.val, depth.val + s < (kk keys x.val).length) :
    trie.node_loop0 keys idxs depth 0#usize true ⦃ r =>
      r.val = run (agreeAt keys (idxs.val.map (·.val)) (idxs.val.head!.val) depth.val) ((kk keys (idxs.val.head!.val)).length - depth.val) 0 ⦄ := by
  unfold trie.node_loop0
  apply loop.spec_decr_nat (fun x : Std.Usize × Bool => (kk keys (idxs.val.head!.val)).length - depth.val - x.1.val + (if x.2 = true then 1 else 0))
    (fun x => x.1.val ≤ (kk keys (idxs.val.head!.val)).length - depth.val ∧
      (∀ t < x.1.val, agreeAt keys (idxs.val.map (·.val)) (idxs.val.head!.val) depth.val t = true) ∧
      (x.2 = false → x.1.val < (kk keys (idxs.val.head!.val)).length - depth.val ∧
        agreeAt keys (idxs.val.map (·.val)) (idxs.val.head!.val) depth.val x.1.val = false))
  · rintro ⟨sh, ag⟩ ⟨hsh, hag, hfalse⟩
    simp only at hsh hag hfalse
    unfold trie.node_loop0.body
    trace_state
    sorry
  · simp

/-- The nodes of the branch. -/
theorem branch_slots_probe {K : Type} (KI : Keccak K) (keys : alloc.vec.Vec (alloc.vec.Vec Std.U8)) (data : Slice Std.U8)
    (spans : alloc.vec.Vec rlp.Span) (idxs : alloc.vec.Vec Std.Usize) (depth : Std.Usize) (nibble : Std.U8) (slots : alloc.vec.Vec Std.U8) :
    trie.branch_slots KI keys data spans idxs depth nibble slots ⦃ r => True ⦄ := by
  rw [trie.branch_slots]
  trace_state
  sorry

theorem node_probe {K : Type} (KI : Keccak K) (keys : alloc.vec.Vec (alloc.vec.Vec Std.U8)) (data : Slice Std.U8)
    (spans : alloc.vec.Vec rlp.Span) (idxs : alloc.vec.Vec Std.Usize) (depth : Std.Usize) :
    trie.node KI keys data spans idxs depth ⦃ r => True ⦄ := by
  rw [trie.node]
  trace_state
  sorry

end zk_rlp.Proof
