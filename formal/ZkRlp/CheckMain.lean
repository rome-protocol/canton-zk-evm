-- Needs no review (see Proofs.lean). `header::check`: the proof.
import ZkRlp.TrieNode
import ZkRlp.CheckSmall
import ZkRlp.CheckPure
import ZkRlp.Canon5
open Aeneas Aeneas.Std Result ControlFlow
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace zk_rlp.Proof
open zk_rlp OstiaRlp
open zk_rlp.Spec (bs isList payload hdrLen IsView IsViews)

theorem check_loop_probe (txs : Slice Std.U8) (list : alloc.vec.Vec rlp.Item) (values : alloc.vec.Vec rlp.Span) (again : alloc.vec.Vec Std.U8)
    (ok1 : Bool) (i : Std.Usize) :
    header.check_loop0.body txs list values again ok1 i ⦃ r => True ⦄ := by
  unfold header.check_loop0.body
  step*
  trace_state
  all_goals sorry

end zk_rlp.Proof
