-- TRUSTED. The specification the proofs of the frame rules are about, in plain definitions over unbounded natural numbers and lists. A reviewer reads it
-- against the rules of EIP-8141 as pinned and Ostia's profile (docs of the rules crate), and against `guest/frames-proved/src`.
module
public import OstiaFramesProved.Funs
public import OstiaFramesProved.Model
@[expose] public section
open Aeneas Aeneas.Std Result

namespace ostia_frames_proved.Spec

/-! ## Numbers -/

/-- The number a list of little-endian 64-bit limbs holds. -/
def limbs : List Std.U64 → Nat
  | [] => 0
  | x :: xs => x.val + 2 ^ 64 * limbs xs

/-- The number a `U256` holds. -/
def val (u : u256.U256) : Nat := limbs u.val

/-! ## The values of the Rust code, read as the model's

The refinement theorems of `Challenge.lean` say that a function of `guest/frames-proved` returns, and that its result is what the model (`Model.lean`) says for the same inputs. These
definitions are how a Rust value is read as the model's: bytes and addresses as numbers, the approval, the frame loop, the frames, and a Rust result as the model's `Out`. -/

/-- A list of bytes as numbers. -/
def bytes (l : List Std.U8) : List Nat := l.map fun b => b.val

/-- The number that 20 big-endian bytes hold: the model's `Addr`. -/
def addr (a : Array Std.U8 20#usize) : Nat := Model.ofLE (bytes a.val).reverse

/-- The approval of the Rust code as the model's. -/
def appr (a : approve.Approval) : Model.Approval := ⟨a.sender_approved, a.payer.map addr⟩

/-- What `APPROVE` is asked, as the model reads it. -/
def approveIn (i : approve.ApproveInput) : Model.ApproveIn :=
  ⟨val i.scope, addr i.address, i.frame_flags.val, addr i.resolved_target, addr i.sender, val i.payer_balance, i.sender_dead, val i.max_cost⟩

/-- What `APPROVE` answers, as the model reads it. -/
def approveOut : approve.ApproveOutcome → Model.ApproveOut
  | .Revert => .revert
  | .Grant next extra inc coll => .grant (appr next) extra.val inc coll

/-- The errors that the model has, and the Rust error each one is. -/
def errOf : error.FrameError → Option Model.Err
  | .FrameCount => some .frameCount
  | .SenderBeforeApproval => some .senderBeforeApproval
  | .VerifyFailed => some .verifyFailed
  | .ClaimFailed => some .claimFailed
  | .NoPayer => some .noPayer
  | .WrongChainId => some .wrongChainId
  | .WrongNonce => some .wrongNonce
  | .Overflow => some .overflow
  | .InsufficientMaxFee => some .insufficientMaxFee
  | _ => none

/-- A Rust result and a model result agree: both are `Ok`/`good` with values that `R` relates, or both are an error and it is the same error. -/
inductive Rel {α β : Type} (R : α → β → Prop) : core.result.Result α error.FrameError → Model.Out β → Prop
  | ok {a : α} {b : β} : R a b → Rel R (core.result.Result.Ok a) (Model.Out.good b)
  | err {e : error.FrameError} {m : Model.Err} : errOf e = some m → Rel R (core.result.Result.Err e) (Model.Out.bad m)

/-- A frame's status as the model's. -/
def statusOf : frameloop.Status → Model.Status
  | .Failure => .failure
  | .Success => .success
  | .Skipped => .skipped

/-- A frame's mode as the model's. -/
def modeOf : types.Mode → Model.Mode
  | .Default => .default
  | .Verify => .verify
  | .Sender => .sender
  | .Proof => .proof

/-- The relation between the Rust loop, which keeps the frames' statuses and gas in 64 fixed slots, and the model's `Loop`, which keeps them in a list: every field is the same, the model's list is
the first `done` slots, `done` is at most 64, and a slot below `done` holds what the list holds at that place. -/
structure LoopRel (s : frameloop.FrameLoop) (m : Model.Loop) : Prop where
  hApproval : appr s.approval = m.approval
  hEntry : appr s.entry_approval = m.entry
  hOpen : s.batch_open = m.batchOpen
  hFirst : s.batch_first.val = m.batchFirst
  hSkipping : s.skipping = m.skipping
  hDone : s.done.val = m.done
  hLe : s.done.val ≤ 64
  hLen : m.used.length = s.done.val
  hUsed : ∀ (j : Nat) (u : frameloop.FrameUsed), s.used.val[j]? = some u → j < s.done.val → m.used[j]? = some (statusOf u.status, u.gas_used.val)

/-- The relation between a transaction's frames and the model's frame list: the list is the first `min n_frames 64` frames, and each frame has the mode, the flags and the execution limit
of the Rust frame at its place (the frame loop reads no other field). -/
structure FramesRel {D : Type} (tx : types.FrameTx D) (fl : List Model.Frame) : Prop where
  hLen : fl.length = min tx.n_frames.val 64
  hFrames : ∀ (j : Nat) (g : Model.Frame), fl[j]? = some g → ∃ f : types.Frame D, tx.frames.val[j]? = some f ∧ modeOf f.mode = g.mode ∧ f.flags.val = g.flags ∧ f.exec_limit.val = g.execLimit

/-- What `begin_frame` answers, as the model reads it. -/
def beginOf : frameloop.Begin → Model.Begin
  | .Skip => .skip
  | .Run b => .run b

/-- What `end_frame` answers, as the model reads it. -/
def endOf : frameloop.End → Model.End
  | .Continue => .cont
  | .Unroll k => .unroll k.val

/-- What the adapter reports of a frame's result: the call neither reverted nor halted (for a proof frame, the claim holds). -/
def resultOk : frameloop.FrameResult → Bool
  | .Success => true
  | .Failure => false

/-- A verifier's level as the model's. -/
def level : verifier.Verifier → Model.Level
  | .MlDsa65 => .l65
  | .MlDsa87 => .l87

end ostia_frames_proved.Spec
