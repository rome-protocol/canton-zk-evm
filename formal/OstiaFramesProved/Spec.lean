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

/-- The relation between the Rust loop, which keeps the frames' statuses and gas in 64 fixed slots, and the model's `Loop`, which keeps them in a list: every field is the same, `done` is at most 64, and the model's list is
the first `done` slots, each read as a status and a gas use. -/
structure LoopRel (s : frameloop.FrameLoop) (m : Model.Loop) : Prop where
  hApproval : appr s.approval = m.approval
  hEntry : appr s.entry_approval = m.entry
  hOpen : s.batch_open = m.batchOpen
  hFirst : s.batch_first.val = m.batchFirst
  hSkipping : s.skipping = m.skipping
  hDone : s.done.val = m.done
  hLe : s.done.val ≤ 64
  hUsed : m.used = (s.used.val.take s.done.val).map fun u => (statusOf u.status, u.gas_used.val)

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

/-- A verifier's scheme as the model's. -/
def scheme {I : Type} (s : verifier.Scheme I) : Model.Scheme I := ⟨s.id, s.key_len.val, s.sig_len.val⟩

/-- What `settle` returns, as the model reads it. -/
def settleOut (s : fees.Settlement) : Model.Settle :=
  ⟨s.tx_unused_gas.val, s.gas_used_before_refund.val, s.applied_refund.val, s.gas_used.val, val s.base_fee_paid, val s.priority_fee_paid, val s.payer_refund⟩

/-- The gas anchors as the model reads them. -/
def anchorsOut (a : anchors.Anchors) : Model.Anchors :=
  ⟨a.intrinsic.val, a.calldata_floor.val, a.standard_gas_limit.val, a.max_gas.val⟩

/-- An implementation of `Data` reads a value `d` as the bytes `toL d`: its three functions return, and what they return is what `toL` says (`&[u8]` reads itself, and its
three functions are one line each). The rules read a frame's `data` and the blob list only through it. -/
structure DataLaws {D : Type} (inst : types.Data D) (toL : D → List Nat) : Prop where
  hLen : ∀ d : D, inst.len d ⦃ n => n.val = (toL d).length ⦄
  hByte : ∀ (d : D) (j : Std.Usize), j.val < (toL d).length → inst.byte d j ⦃ b => (toL d)[j.val]? = some b.val ⦄
  hPrefix : ∀ (d : D) (n : Std.Usize), n.val ≤ (toL d).length → inst.prefix d n ⦃ d' => toL d' = (toL d).take n.val ⦄

/-- The relation between a Rust frame and the model's, every field read as a number or as bytes (`data` through `toL`). -/
structure FrameRel {D : Type} (toL : D → List Nat) (f : types.Frame D) (g : Model.Frame) : Prop where
  hMode : modeOf f.mode = g.mode
  hFlags : f.flags.val = g.flags
  hTarget : f.target.map addr = g.target
  hExec : f.exec_limit.val = g.execLimit
  hState : f.state_limit.val = g.stateLimit
  hValue : val f.value = g.value
  hData : toL f.data = g.data

/-- The relation between a transaction's frames and the model's frame list, with every field of each frame: the list is the first `min n_frames 64` frames. -/
structure FullFramesRel {D : Type} (toL : D → List Nat) (tx : types.FrameTx D) (fl : List Model.Frame) : Prop where
  hLen : fl.length = min tx.n_frames.val 64
  hFrames : ∀ (j : Nat) (g : Model.Frame), fl[j]? = some g → ∃ f : types.Frame D, tx.frames.val[j]? = some f ∧ FrameRel toL f g


end ostia_frames_proved.Spec
