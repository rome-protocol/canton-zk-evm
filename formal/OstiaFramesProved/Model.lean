-- TRUSTED. An executable model of rule set 1 of the frame transactions (EIP-8141 as pinned, with Ostia's profile), written to be read: approval, the frame loop, the
-- adapter that drives it, the nonce, the fee budget, the settlement, the signature hash's preimage and the check of the two ML-DSA verifiers.
-- Plain Lean, over unbounded natural numbers and lists, with no dependency: the Rust of `guest/frames-proved` is held to it by the pinned statements of
-- `Challenge.lean` (the decisions that are proved on the translated code) and by the vector file `guest/frames/vectors/frames-model.json`, which
-- `OstiaFramesProved/Vectors.lean` writes from this model and the Rust replays (`guest/frames/tests/model_vectors.rs`).
-- Keccak and the ML-DSA checks are not defined here: they are parameters, and every theorem is about every function that fills them.
module
@[expose] public section

namespace ostia_frames_proved.Model

/-! ## Addresses, modes, frames -/

/-- An address, as the number its 20 bytes hold (below 2^160). -/
abbrev Addr := Nat

inductive Mode where
  | default | verify | sender | proof
deriving DecidableEq, Repr

/-- The mode's number in a transaction's encoding. -/
def Mode.toNat : Mode → Nat
  | .default => 0
  | .verify => 1
  | .sender => 2
  | .proof => 3

/-- One frame of a transaction. `target = none` is the empty string: the sender. -/
structure Frame where
  mode : Mode
  flags : Nat
  target : Option Addr
  execLimit : Nat
  stateLimit : Nat
  value : Nat
  data : List Nat
deriving DecidableEq, Repr

/-- The frame's target, or the sender when it has none. -/
def Frame.resolved (f : Frame) (sender : Addr) : Addr := f.target.getD sender

/-- Bit 2 of the flags: the atomic batch. -/
def atomicFlag (flags : Nat) : Bool := decide (flags &&& 4 ≠ 0)

/-! ## `APPROVE`

The approval a transaction holds so far: whether the sender is approved, and the payer once there is one. -/

structure Approval where
  senderApproved : Bool
  payer : Option Addr
deriving DecidableEq, Repr

/-- The approval moves forward: a sender that is approved stays approved, and a payer that is set stays the same. -/
def Approval.le (a b : Approval) : Prop :=
  (a.senderApproved = true → b.senderApproved = true) ∧ ∀ p, a.payer = some p → b.payer = some p

/-- What `APPROVE` is asked: the stack operand, the executing code's address, the running frame's flags and resolved target, the sender, the payer's balance now,
whether the sender is dead (EIP-161) and the transaction's `max_cost`. -/
structure ApproveIn where
  scope : Nat
  address : Addr
  frameFlags : Nat
  resolvedTarget : Addr
  sender : Addr
  payerBalance : Nat
  senderDead : Bool
  maxCost : Nat

inductive ApproveOut where
  /-- Revert the current call frame. -/
  | revert
  /-- The grant: the next approval, the extra gas to charge from the call frame first (the adapter drops the grant if it cannot), whether the sender's nonce rises by one and
  whether `max_cost` is taken from the payer. -/
  | grant (next : Approval) (extraGas : Nat) (incNonce : Bool) (collect : Bool)
deriving DecidableEq, Repr

/-- The new-account charge, in execution gas. -/
def newAccountGas : Nat := 25000

/-- Every decision of `APPROVE` (`approve::approve`): scope 2 approves execution, 1 payment, 3 both. -/
def decideApprove (cur : Approval) (i : ApproveIn) : ApproveOut :=
  if i.address ≠ i.resolvedTarget then .revert
  else if 255 < i.scope then .revert
  else if i.scope = 0 ∨ i.scope &&& (255 - (i.frameFlags &&& 3)) ≠ 0 then .revert
  else if i.scope = 2 then
    if cur.senderApproved = true ∨ i.resolvedTarget ≠ i.sender then .revert
    else .grant ⟨true, cur.payer⟩ 0 false false
  else if i.scope = 1 then
    if cur.payer ≠ none ∨ i.payerBalance < i.maxCost ∨ cur.senderApproved = false then .revert
    else .grant ⟨cur.senderApproved, some i.resolvedTarget⟩ (if i.senderDead then newAccountGas else 0) true true
  else
    if cur.senderApproved = true ∨ cur.payer ≠ none ∨ i.resolvedTarget ≠ i.sender ∨ i.payerBalance < i.maxCost then .revert
    else .grant ⟨true, some i.resolvedTarget⟩ (if i.senderDead then newAccountGas else 0) true true

/-! ## The frame loop (`frameloop::FrameLoop`)

The loop keeps the approval, the approval at the running frame's entry, the open atomic batch, whether it is skipping the rest of a failed batch, and a status and a gas use
for each frame done. It touches no state: the adapter runs each frame and reports its result. -/

inductive Status where
  | failure | success | skipped
deriving DecidableEq, Repr

structure Loop where
  approval : Approval
  entry : Approval
  batchOpen : Bool
  batchFirst : Nat
  skipping : Bool
  done : Nat
  used : List (Status × Nat)
deriving Repr

def Loop.new : Loop := ⟨⟨false, none⟩, ⟨false, none⟩, false, 0, false, 0, []⟩

/-- The errors of a transaction: each one makes it invalid (and a block that holds it). -/
inductive Err where
  | frameCount | senderBeforeApproval | verifyFailed | claimFailed | noPayer
  | wrongChainId | wrongNonce | overflow | insufficientMaxFee
deriving DecidableEq, Repr

inductive Out (α : Type) where
  | bad (e : Err)
  | good (a : α)

inductive Begin where
  /-- Do nothing: the frame is skipped, and its status is 2. -/
  | skip
  /-- Run the frame; `openBatch`: take the checkpoint now. -/
  | run (openBatch : Bool)
deriving DecidableEq, Repr

inductive End where
  | cont
  /-- Restore the checkpoint taken at `first`: the loop skips the rest of the batch. -/
  | unroll (first : Nat)
deriving DecidableEq, Repr

/-- `FrameLoop::begin_frame`. The order of the checks is fixed: a frame of a failed atomic batch is skipped and no other check applies to it; otherwise a SENDER frame while the sender
is not approved is `SenderBeforeApproval`; otherwise the frame opens a batch if it carries the flag and none is open. -/
def beginFrame (fl : List Frame) (s : Loop) (i : Nat) : Out (Begin × Loop) :=
  match fl[i]? with
  | none => .bad .frameCount
  | some f =>
    if i ≠ s.done then .bad .frameCount
    else if s.skipping = true then
      .good (.skip, { s with used := s.used ++ [(.skipped, 0)], done := s.done + 1, skipping := atomicFlag f.flags })
    else if f.mode = .sender ∧ s.approval.senderApproved = false then .bad .senderBeforeApproval
    else
      let openB := atomicFlag f.flags && !s.batchOpen
      .good (.run openB, { s with entry := s.approval, batchOpen := s.batchOpen || openB, batchFirst := if openB then i else s.batchFirst })

/-- `FrameLoop::set_approval`. -/
def Loop.setApproval (s : Loop) (a : Approval) : Loop := { s with approval := a }

/-- `FrameLoop::end_frame`: `ok` is whether the call neither reverted nor halted (for a proof frame, whether the claim holds). A failure restores the approval to its value at the frame's
entry; a proof frame records its whole limit; a failure of a proof or a VERIFY frame is an error; a failure inside an open batch unrolls it. -/
def endFrame (fl : List Frame) (s : Loop) (i : Nat) (ok : Bool) (gas : Nat) : Out (End × Loop) :=
  match fl[i]? with
  | none => .bad .frameCount
  | some f =>
    if i ≠ s.done then .bad .frameCount
    else
      let flagged := atomicFlag f.flags
      let spent := if f.mode = .proof then f.execLimit else gas
      let s1 : Loop := { s with used := s.used ++ [((if ok then Status.success else Status.failure), spent)], done := s.done + 1 }
      if ok = false then
        if f.mode = .proof then .bad .claimFailed
        else if f.mode = .verify then .bad .verifyFailed
        else if s.batchOpen = false then .good (.cont, { s1 with approval := s.entry })
        else .good (.unroll s.batchFirst, { s1 with approval := s.entry, batchOpen := false, skipping := flagged })
      else if s.batchOpen = false then .good (.cont, s1)
      else if flagged = true then .good (.cont, s1)
      else .good (.cont, { s1 with batchOpen := false })

/-- `FrameLoop::finish`: the payer, or `NoPayer`. -/
def Loop.finish (s : Loop) : Out Addr :=
  match s.approval.payer with
  | some p => .good p
  | none => .bad .noPayer

/-! ## The adapter and the transaction

The engines run each frame and report its result to the loop. `set_approval` is public in Rust; the model fixes how the adapter may call it: it commits the grant that
`APPROVE` returned (and only when the extra gas was paid), or it restores a value the approval held earlier in the same frame, when an enclosing call reverts. Beside
the approval the adapter keeps a small part of the state, which reverts with it: the sender's nonce, the number of accounts the sender created, and what was taken from the payer. -/

/-- What the adapter keeps beside the loop: the sender's nonce, the creations the sender made in this transaction (the deploy frame's CREATE2, or its own CREATE) and the payer with
the amount taken from it. -/
structure World where
  nonce : Nat
  creates : Nat
  collected : Option (Addr × Nat)
deriving DecidableEq, Repr

/-- What happens in a frame, in order, as the adapter reports it. -/
inductive Ev where
  /-- The call ran `APPROVE` with this operand, from this code address, the payer's balance then and whether the sender was dead; `paid` is whether the new-account charge was covered. -/
  | approve (scope : Nat) (address : Addr) (balance : Nat) (dead : Bool) (paid : Bool)
  /-- The sender's account was created, or it created one: its nonce rises by one (the deploy case: 0 to 1). -/
  | create
  /-- An enclosing call reverted: back to the `j`-th state this frame has held. -/
  | restore (j : Nat)
deriving DecidableEq, Repr

/-- What the adapter reports for one frame: the events, whether the call neither reverted nor halted (for a proof frame, whether the claim holds), and the gas it used. -/
structure Rep where
  evs : List Ev
  ok : Bool
  gas : Nat

/-- What a run is about: the frames, the sender, the transaction's `max_cost` and the sender's nonce at the start. -/
structure Ctx where
  fl : List Frame
  sender : Addr
  maxCost : Nat
  start : Nat

/-- The state of a run: the loop, the adapter's part, that part at the running frame's entry and at the open batch's checkpoint, and every state the running frame has held. -/
structure Run where
  lp : Loop
  w : World
  entryW : World
  ckW : World
  held : List (Approval × World)

def Run.init (c : Ctx) : Run :=
  ⟨Loop.new, ⟨c.start, 0, none⟩, ⟨c.start, 0, none⟩, ⟨c.start, 0, none⟩, []⟩

/-- One event of frame `i`. -/
def applyEv (c : Ctx) (i : Nat) (rs : Run) : Ev → Run
  | .approve scope address balance dead paid =>
    match c.fl[i]? with
    | none => rs
    | some f =>
      match decideApprove rs.lp.approval
          { scope := scope, address := address, frameFlags := f.flags, resolvedTarget := f.resolved c.sender, sender := c.sender,
            payerBalance := balance, senderDead := dead, maxCost := c.maxCost } with
      | .revert => rs
      | .grant next extra inc coll =>
        if extra = 0 ∨ paid = true then
          let w' : World := { rs.w with nonce := rs.w.nonce + (if inc then 1 else 0),
                                        collected := if coll then some (f.resolved c.sender, c.maxCost) else rs.w.collected }
          { rs with lp := rs.lp.setApproval next, w := w', held := rs.held ++ [(next, w')] }
        else rs
  | .create =>
    let w' : World := { rs.w with nonce := rs.w.nonce + 1, creates := rs.w.creates + 1 }
    { rs with w := w', held := rs.held ++ [(rs.lp.approval, w')] }
  | .restore j =>
    match rs.held[j]? with
    | none => rs
    | some (a, w') => { rs with lp := rs.lp.setApproval a, w := w' }

/-- One frame: `begin_frame`, the frame's events, `end_frame`; the frame's state reverts with its failure, a batch's with its unroll. -/
def runFrame (c : Ctx) (rs : Run) (i : Nat) (rep : Rep) : Out Run :=
  match beginFrame c.fl rs.lp i with
  | .bad e => .bad e
  | .good (.skip, lp) => .good { rs with lp := lp }
  | .good (.run openB, lp) =>
    let rs1 : Run := { rs with lp := lp, entryW := rs.w, ckW := if openB then rs.w else rs.ckW, held := [(rs.lp.approval, rs.w)] }
    let rs2 := rep.evs.foldl (applyEv c i) rs1
    match endFrame c.fl rs2.lp i rep.ok rep.gas with
    | .bad e => .bad e
    | .good (.cont, lp') => .good { rs2 with lp := lp', w := if rep.ok then rs2.w else rs2.entryW }
    | .good (.unroll _, lp') => .good { rs2 with lp := lp', w := rs2.ckW }

/-- The static rule `ApproveScopeInBatch`: a frame inside an atomic batch (one that carries the flag, or follows one that does) has no approval scope bit, so it can never run `APPROVE`. -/
def NoScopeInBatch (fl : List Frame) : Prop :=
  ∀ i f, fl[i]? = some f →
    (atomicFlag f.flags = true ∨ ∃ j g, i = j + 1 ∧ fl[j]? = some g ∧ atomicFlag g.flags = true) → f.flags &&& 3 = 0

/-- The frames in order, frame `i` first. -/
def runFrames (c : Ctx) (rs : Run) (i : Nat) : List Rep → Out Run
  | [] => .good rs
  | r :: rest =>
    match runFrame c rs i r with
    | .bad e => .bad e
    | .good rs' => runFrames c rs' (i + 1) rest

/-- `check_start`: the chain id equals CHAINID and the nonce equals the sender's nonce at the start. -/
def checkStart (txChain txNonce chain senderNonce : Nat) : Out Unit :=
  if txChain ≠ chain then .bad .wrongChainId
  else if txNonce ≠ senderNonce then .bad .wrongNonce
  else .good ()

/-- A transaction: the start checks, every frame, then the payer. It ends invalid, or with the run that has exactly one payer. -/
def runTx (c : Ctx) (txChain txNonce chain : Nat) (reps : List Rep) : Out (Addr × Run) :=
  match checkStart txChain txNonce chain c.start with
  | .bad e => .bad e
  | .good _ =>
    match runFrames c (Run.init c) 0 reps with
    | .bad e => .bad e
    | .good rs =>
      match rs.lp.finish with
      | .bad e => .bad e
      | .good p => .good (p, rs)

/-- Fits 64 bits (the gas anchors) and 256 bits (the fee fields): the sizes the Rust gives these numbers. -/
def fitsU64 (n : Nat) : Prop := n < 2 ^ 64

def fitsU256 (n : Nat) : Prop := n < 2 ^ 256

/-! ## Gas anchors, the fee budget and the settlement (one gas dimension) -/

/-- A zero byte counts 1 token, any other 4. -/
def tokens (d : List Nat) : Nat := (d.map fun b => if b = 0 then 1 else 4).sum

/-- The tokens a frame's `data` is priced at: a proof is priced as if all non-zero past its 64-byte claim (a function of its length alone). -/
def weight (f : Frame) : Nat :=
  if f.mode = .proof then tokens (f.data.take 64) + 4 * (f.data.length - 64) else tokens f.data

/-- 6,000 for a frame that sends value to an account other than the sender. -/
def valueCost (f : Frame) (sender : Addr) : Nat :=
  if f.value = 0 then 0 else match f.target with | some t => if t ≠ sender then 6000 else 0 | none => 0

/-- Everything the intrinsic cost and the floor share: 12,000, 475 per frame and the value costs. -/
def baseCost (fs : List Frame) (sender : Addr) : Nat := 12000 + fs.length * 475 + (fs.map (valueCost · sender)).sum

/-- The intrinsic cost: the base and 4 gas per token. -/
def intrinsic (fs : List Frame) (sender : Addr) : Nat := baseCost fs sender + 4 * (fs.map weight).sum

/-- The calldata floor: the base and Osaka's 10 gas per token, every byte counted as 4 tokens. -/
def floorCost (fs : List Frame) (sender : Addr) : Nat := baseCost fs sender + 10 * 4 * (fs.map (·.data.length)).sum

structure Anchors where
  intrinsic : Nat
  floor : Nat
  /-- The intrinsic cost and the sum of the execution limits. -/
  standard : Nat
  /-- What the transaction must fit in a block, and what its fees are priced over: the larger of `standard` and `floor`. -/
  maxGas : Nat
deriving DecidableEq, Repr

def anchorsOf (fs : List Frame) (sender : Addr) : Anchors :=
  let i := intrinsic fs sender
  let st := i + (fs.map (·.execLimit)).sum
  let fl := floorCost fs sender
  ⟨i, fl, st, max st fl⟩

structure Fees where
  required : Nat
  maxPriority : Nat
  maxCost : Nat
  gasPrice : Nat
deriving DecidableEq, Repr

/-- `fees::fees`: `max_gas * base_fee` at most as the required `max_fee`; the priority fee is the smaller of the tip times the gas and what the budget leaves; `max_cost` is their sum. -/
def feesOf (a : Anchors) (maxFee prio base : Nat) : Out Fees :=
  if a.maxGas = 0 then .bad .overflow
  else if maxFee < base * a.maxGas then .bad .insufficientMaxFee
  else
    let required := base * a.maxGas
    let p := min (prio * a.maxGas) (maxFee - required)
    .good ⟨required, p, required + p, base + p / a.maxGas⟩

structure Settle where
  unused : Nat
  before : Nat
  applied : Nat
  gasUsed : Nat
  basePaid : Nat
  priorityPaid : Nat
  refund : Nat
deriving DecidableEq, Repr

/-- What each frame left of its limit, added up. -/
def leftOver : List Frame → List Nat → Nat
  | f :: fs, u :: us => (f.execLimit - u) + leftOver fs us
  | _, _ => 0

/-- `fees::settle`: `used` is each frame's gas use (a proof frame's is its limit, a skipped frame's is 0). -/
def settleOf (fs : List Frame) (used : List Nat) (a : Anchors) (maxCost refundCounter base prio : Nat) : Out Settle :=
  if used.length ≠ fs.length then .bad .frameCount
  else
    let unused := leftOver fs used
    if a.standard < unused then .bad .overflow
    else
      let before := a.standard - unused
      let applied := min refundCounter (before / 5)
      let net := before - applied
      let gasUsed := max net a.floor
      let basePaid := base * gasUsed
      if maxCost < basePaid then .bad .overflow
      else
        let room := maxCost - basePaid
        let tip := min (prio * gasUsed) room
        .good ⟨unused, before, applied, gasUsed, basePaid, tip, room - tip⟩

/-- What the payer has been charged at the end, for each account: `max_cost` was taken at the payment `APPROVE`, and the refund is paid back at the settlement. -/
def charged (collected : Option (Addr × Nat)) (refund : Nat) : Addr → Nat :=
  fun a => match collected with
    | some (p, mc) => if a = p then mc - refund else 0
    | none => 0

/-- What a transaction does to the fee ledger: an invalid one does nothing. -/
def ledger (r : Out (Addr × Run × Settle)) : Addr → Nat :=
  match r with
  | .bad _ => fun _ => 0
  | .good (_, rs, s) => charged rs.w.collected s.refund

/-- A whole transaction as the adapter runs it: the fee budget first (the loop needs `max_cost`), then the start checks and the frames, then the settlement over what each frame used. Any error
makes the transaction invalid, and an invalid transaction has no effect. -/
def runWhole (fs : List Frame) (sender : Addr) (start txChain txNonce chain maxFee prio base refundCounter : Nat) (reps : List Rep) : Out (Addr × Run × Settle) :=
  match feesOf (anchorsOf fs sender) maxFee prio base with
  | .bad e => .bad e
  | .good f =>
    match runTx ⟨fs, sender, f.maxCost, start⟩ txChain txNonce chain reps with
    | .bad e => .bad e
    | .good (p, rs) =>
      match settleOf fs (rs.lp.used.map (·.2)) (anchorsOf fs sender) f.maxCost refundCounter base prio with
      | .bad e => .bad e
      | .good s => .good (p, rs, s)

/-! ## The two ML-DSA protocol verifiers, `0x7713` and `0x7714`

Keccak and the ML-DSA check of each level are parameters. A claim holds exactly when the proof has the level's length, the frame's gas after its entry access covers the configured gas,
the keccak of the proof's first `keyLen` bytes is the key, and the ML-DSA check of the level accepts the message under that key and the rest of the proof (the empty context). -/

inductive Level where
  | l65 | l87
deriving DecidableEq, Repr

/-- The public key's length in a proof: 1,952 for ML-DSA-65, 2,592 for ML-DSA-87. -/
def Level.keyLen : Level → Nat
  | .l65 => 1952
  | .l87 => 2592

/-- A proof's length, the key and then the signature: 5,261 (1,952 and 3,309) and 7,219 (2,592 and 4,627). -/
def Level.proofLen : Level → Nat
  | .l65 => 5261
  | .l87 => 7219

/-- The engine's side of a claim: its keccak (on bytes, 32 bytes out), and the ML-DSA check of a level on a key, a signature and a message. -/
structure Crypto where
  keccak : List Nat → List Nat
  mldsa : Level → List Nat → List Nat → List Nat → Bool

/-- `verifier::check`. -/
def checkClaim (k : Crypto) (v : Level) (key msg proof : List Nat) (gasAfterAccess gas : Nat) : Bool :=
  decide (proof.length = v.proofLen ∧ gas ≤ gasAfterAccess) &&
    decide (k.keccak (proof.take v.keyLen) = key) &&
    k.mldsa v (proof.take v.keyLen) (proof.drop v.keyLen) msg

/-- `word_at`: the 32 bytes of `data` from `at`, with zeros after its end. -/
def wordAt (data : List Nat) (at_ : Nat) : List Nat :=
  let w := (data.drop at_).take 32
  w ++ List.replicate (32 - w.length) 0

/-- `verifier::verify_claim`: the input is `key || msg || proof`. -/
def verifyClaim (k : Crypto) (v : Level) (input : List Nat) (gasAfterAccess gas : Nat) : Bool :=
  decide (64 ≤ input.length) && checkClaim k v (wordAt input 0) (wordAt input 32) (input.drop 64) gasAfterAccess gas

/-- A hash is collision resistant on two inputs: it does not map them, different, to one value. The hypothesis is about the two inputs a theorem is about, never about all
inputs (`∃ a b, a ≠ b ∧ H a = H b` always holds: there are 2^256 outputs and infinitely many inputs, so a clause that ended in it would prove nothing). -/
def CollisionIn (H : List Nat → List Nat) (a b : List Nat) : Prop := a ≠ b ∧ H a = H b

/-! ## The signature hash's preimage

`sig_hash = keccak(0x06 || rlp(tx'))`, where `tx'` is the transaction with each proof frame's `data` replaced by `[claim, len(proof)]`, the claim being its first 64 bytes. The model writes
the preimage as the pieces the Rust hashes (`preimage::build`): the first piece, each frame's head, data and tail, and the last piece; the preimage is the pieces joined in order. Bytes are
natural numbers; a number is written big-endian with no leading zero, as RLP writes it. -/

/-- The digits of `n` in base 256, least significant first. -/
def leDigits (n : Nat) : List Nat :=
  if h : n = 0 then [] else (n % 256) :: leDigits (n / 256)
termination_by n
decreasing_by omega

/-- The number a little-endian list of digits holds. -/
def ofLE : List Nat → Nat
  | [] => 0
  | d :: ds => d + 256 * ofLE ds

/-- A number's big-endian bytes with no leading zero: zero is the empty string. -/
def be (n : Nat) : List Nat := (leDigits n).reverse

/-- A number's little-endian digits, exactly `k` of them. -/
def leFixed : Nat → Nat → List Nat
  | 0, _ => []
  | k + 1, n => (n % 256) :: leFixed k (n / 256)

/-- An address as its 20 big-endian bytes. -/
def addrBytes (a : Addr) : List Nat := (leFixed 20 a).reverse

/-- The header of an RLP string (`base` 0x80) or list (`base` 0xc0) whose payload has `len` bytes. -/
def header (base len : Nat) : List Nat :=
  if len < 56 then [base + len] else (base + 55 + (be len).length) :: be len

/-- A string of one byte below 0x80 is its own encoding. -/
def isSingle : List Nat → Bool
  | [x] => decide (x < 128)
  | _ => false

/-- What goes before the bytes of a string: nothing for one byte below 0x80, else the header. -/
def bytesHead (b : List Nat) : List Nat := if isSingle b then [] else header 128 b.length

/-- An RLP string. -/
def rlpStr (b : List Nat) : List Nat := bytesHead b ++ b

/-- An RLP list over its payload. -/
def rlpList (payload : List Nat) : List Nat := header 192 payload.length ++ payload

/-- An unsigned integer as an RLP string: no leading zero, zero is the empty string. -/
def uint (n : Nat) : List Nat := rlpStr (be n)

/-- An optional address: the empty string, or 0x94 and its 20 bytes. -/
def targetBytes : Option Addr → List Nat
  | none => [0x80]
  | some a => 0x94 :: addrBytes a

/-- What a frame's `data` is in the signature hash: itself, or for a proof frame its claim and the length of the rest. -/
inductive Covered where
  | plain (d : List Nat)
  | claim (c : List Nat) (rest : Nat)
deriving DecidableEq, Repr

def Frame.covered (f : Frame) : Covered :=
  if f.mode = .proof then .claim (f.data.take 64) (f.data.length - 64) else .plain f.data

/-- Every field of a frame that the signature hash covers: mode, flags, target, the two limits, value and what its data is. -/
abbrev CFrame := Nat × Nat × Option Addr × Nat × Nat × Nat × Covered

def Frame.cfr (f : Frame) : CFrame := (f.mode.toNat, f.flags, f.target, f.execLimit, f.stateLimit, f.value, f.covered)

/-- What comes before a frame's data: mode, flags, target, the two limits (a list) and value. -/
def CFrame.front (f : CFrame) : List Nat :=
  uint f.1 ++ uint f.2.1 ++ targetBytes f.2.2.1 ++ rlpList (uint f.2.2.2.1 ++ uint f.2.2.2.2.1) ++ uint f.2.2.2.2.2.1

/-- A proof frame's `[claim, len(proof)]`: the payload of its inner list. -/
def CFrame.inner (f : CFrame) : Nat :=
  match f.2.2.2.2.2.2 with
  | .plain _ => 0
  | .claim c r => (bytesHead c).length + c.length + (uint r).length

/-- The payload of the frame's list. -/
def CFrame.payload (f : CFrame) : Nat :=
  match f.2.2.2.2.2.2 with
  | .plain d => f.front.length + (bytesHead d).length + d.length
  | .claim _ _ => f.front.length + (header 192 f.inner).length + f.inner

/-- The three pieces of a frame's encoding in the signature hash: head, data, tail (`preimage::frame_enc` with `elide`). -/
def framePieces (f : CFrame) : List Nat × List Nat × List Nat :=
  match f.2.2.2.2.2.2 with
  | .plain d => (header 192 f.payload ++ f.front ++ bytesHead d, d, [])
  | .claim c r => (header 192 f.payload ++ f.front ++ header 192 f.inner ++ bytesHead c, c, uint r)

def piecesBytes (p : List Nat × List Nat × List Nat) : List Nat := p.1 ++ p.2.1 ++ p.2.2

/-- A transaction. -/
structure Tx where
  chainId : Nat
  nonce : Nat
  sender : Addr
  frames : List Frame
  maxFee : Nat
  maxPriority : Nat
  /-- The blob list's payload as received (it must be empty, and is fed to the hashes unchanged). -/
  blobRaw : List Nat

/-- Every field the signature hash covers: the chain id, the nonce, the sender, each frame's mode, flags, target, limits, value and data (a proof frame's claim and the length of its proof), and the
fees and the blob list. `nonce_keys` is empty and is not kept. The proof's bytes are not here. -/
structure CoveredTx where
  chainId : Nat
  nonce : Nat
  sender : Addr
  frames : List CFrame
  maxFee : Nat
  maxPriority : Nat
  blobRaw : List Nat

def Tx.covered (t : Tx) : CoveredTx :=
  ⟨t.chainId, t.nonce, t.sender, t.frames.map Frame.cfr, t.maxFee, t.maxPriority, t.blobRaw⟩

/-- The length of every frame's encoding, together. -/
def CoveredTx.framesLen (t : CoveredTx) : Nat := (t.frames.map fun f => (piecesBytes (framePieces f)).length).sum

def CoveredTx.feesLen (t : CoveredTx) : Nat := (uint t.maxFee).length + (uint t.maxPriority).length

/-- The payload of the transaction's list. -/
def CoveredTx.payload (t : CoveredTx) : Nat :=
  (uint t.chainId).length + 1 + (uint t.nonce).length + 21 + (header 192 t.framesLen).length + t.framesLen +
    (header 192 t.feesLen).length + t.feesLen + (header 192 t.blobRaw.length).length + t.blobRaw.length

/-- The pieces of the preimage, in order, written from the covered fields alone: the first piece, each frame's head, data and tail, and the last piece. -/
def sigPiecesC (t : CoveredTx) : List (List Nat) :=
  let first := [6] ++ header 192 t.payload ++ uint t.chainId ++ [0xc0] ++ uint t.nonce ++ (0x94 :: addrBytes t.sender) ++ header 192 t.framesLen
  let mids := t.frames.flatMap fun f => let p := framePieces f; [p.1, p.2.1, p.2.2]
  let last := header 192 t.feesLen ++ uint t.maxFee ++ uint t.maxPriority ++ header 192 t.blobRaw.length
  [first] ++ mids ++ [last, t.blobRaw]

/-- The pieces of a transaction's preimage. -/
def sigPieces (t : Tx) : List (List Nat) := sigPiecesC t.covered

/-- The preimage: the pieces joined in order. -/
def preimage (t : Tx) : List Nat := (sigPieces t).flatten

/-- The signature hash, for a keccak. -/
def sigHash (H : List Nat → List Nat) (t : Tx) : List Nat := H (preimage t)

/-- What the encoding needs of a frame: an address is 20 bytes (below 2^160), and a string that is data is shorter than 2^64 bytes (so that its header names its length in at most 8 bytes, and a string is never taken for a
list). Every number is below 2^256 and every length is below 2^64 in the Rust (a preimage longer than that is `BufferTooSmall`), which is more than this needs. -/
def CFrame.Wf (f : CFrame) : Prop :=
  (∀ a, f.2.2.1 = some a → a < 2 ^ 160) ∧ (match f.2.2.2.2.2.2 with | .plain d => d.length < 2 ^ 64 | .claim _ _ => True)

def CoveredTx.Wf (t : CoveredTx) : Prop :=
  t.sender < 2 ^ 160 ∧ ∀ f ∈ t.frames, f.Wf

end ostia_frames_proved.Model
