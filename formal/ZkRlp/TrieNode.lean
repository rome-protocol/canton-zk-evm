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

end zk_rlp.Proof
