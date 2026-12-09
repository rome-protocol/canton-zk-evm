-- TRUSTED. What the proofs of the frame rules guarantee: the theorems, each under the name it has in Proofs.lean, with `sorry` as its proof.
-- This file imports only the spec, so nothing of Proofs.lean is loaded while it is read. `lake comparator` (formal/comparator.json) builds
-- it on its own, then requires each theorem of Proofs.lean to have exactly this statement as a kernel term, to rest on no axiom but propext,
-- Classical.choice and Quot.sound, and to be accepted by the kernel (formal/README.md, "How the statements are checked").
import OstiaFramesProved.Spec
open Aeneas Aeneas.Std Result

namespace ostia_frames_proved

/-! ## 256-bit numbers: every operation of the rules returns, and returns what the arithmetic says -/

theorem u256_less_than (x y : u256.U256) :
    u256.U256.less_than x y ⦃ r => (r = true ↔ Spec.val x < Spec.val y) ⦄ := sorry

theorem u256_at_least (x y : u256.U256) :
    u256.U256.at_least x y ⦃ r => (r = true ↔ Spec.val y ≤ Spec.val x) ⦄ := sorry

theorem u256_checked_add (x y : u256.U256) :
    u256.U256.checked_add x y ⦃ r => (r = none ↔ 2 ^ 256 ≤ Spec.val x + Spec.val y) ∧
      ∀ z, r = some z → Spec.val z = Spec.val x + Spec.val y ⦄ := sorry

theorem u256_checked_sub (x y : u256.U256) :
    u256.U256.checked_sub x y ⦃ r => (r = none ↔ Spec.val x < Spec.val y) ∧
      ∀ z, r = some z → Spec.val z + Spec.val y = Spec.val x ⦄ := sorry

theorem u256_checked_mul_u64 (x : u256.U256) (n : Std.U64) :
    u256.U256.checked_mul_u64 x n ⦃ r => (r = none ↔ 2 ^ 256 ≤ Spec.val x * n.val) ∧
      ∀ z, r = some z → Spec.val z = Spec.val x * n.val ⦄ := sorry

theorem u256_min_mul_u64 (x : u256.U256) (n : Std.U64) (cap : u256.U256) :
    u256.U256.min_mul_u64 x n cap ⦃ z => Spec.val z = min (Spec.val x * n.val) (Spec.val cap) ⦄ := sorry

theorem u256_div_u64 (x : u256.U256) (d : Std.U64) :
    u256.U256.div_u64 x d ⦃ z => Spec.val z = Spec.val x / d.val ⦄ := sorry

/-! ## The fee budget

`fees` charges `max_gas * base_fee` at most as the required maximum fee: a gas of 0 is `Overflow`; a budget (`max_fee`) below that is `InsufficientMaxFee`; otherwise the
required fee, the priority fee (the smaller of the tip times the gas and what the budget leaves), their sum (the most the payer can be charged) and the price `GASPRICE`
returns are what the arithmetic says, and the most the payer can be charged is never more than `max_fee`. Every operation is checked, so nothing wraps. -/

theorem fees_budget {D : Type} (tx : types.FrameTx D) (a : anchors.Anchors) (base : u256.U256) :
    fees.fees tx a base ⦃ r =>
      (a.max_gas.val = 0 → r = core.result.Result.Err error.FrameError.Overflow) ∧
      (a.max_gas.val ≠ 0 → Spec.val tx.max_fee < Spec.val base * a.max_gas.val →
        r = core.result.Result.Err error.FrameError.InsufficientMaxFee) ∧
      (a.max_gas.val ≠ 0 → Spec.val base * a.max_gas.val ≤ Spec.val tx.max_fee →
        ∃ f, r = core.result.Result.Ok f ∧
          Spec.val f.required_max_fee = Spec.val base * a.max_gas.val ∧
          Spec.val f.max_priority_fee =
            min (Spec.val tx.max_priority_fee_per_gas * a.max_gas.val) (Spec.val tx.max_fee - Spec.val base * a.max_gas.val) ∧
          Spec.val f.max_cost = Spec.val f.required_max_fee + Spec.val f.max_priority_fee ∧
          Spec.val f.max_cost ≤ Spec.val tx.max_fee ∧
          Spec.val f.gas_price = Spec.val base + Spec.val f.max_priority_fee / a.max_gas.val) ⦄ := sorry


/-! ## Refinement: the translated Rust returns, and its result is the model's

Each theorem below is about a function of `guest/frames-proved` as `Funs.lean` translates it, and about the model of `Model.lean`. `f ⦃ r => P ⦄` says that `f` returns (no panic, no overflow, no index out of
bounds, no failed unwrap) and that `P` holds of what it returns. The Rust values are read as the model's by the definitions at the end of `Spec.lean` (`Spec.addr`, `Spec.appr`, `Spec.LoopRel`, `Spec.Rel` and the others). -/

theorem check_start_refines {D : Type} (tx : types.FrameTx D) (chain_id sender_nonce : Std.U64) :
    anchors.check_start tx chain_id sender_nonce ⦃ r =>
      Spec.Rel (fun _ _ => True) r (Model.checkStart (Spec.val tx.chain_id) tx.nonce.val chain_id.val sender_nonce.val) ⦄ := sorry

theorem approve_refines (cur : approve.Approval) (i : approve.ApproveInput) :
    approve.approve cur i ⦃ r => Spec.approveOut r = Model.decideApprove (Spec.appr cur) (Spec.approveIn i) ⦄ := sorry

theorem frame_loop_new_refines : frameloop.FrameLoop.new ⦃ s => Spec.LoopRel s Model.Loop.new ⦄ := sorry

theorem set_approval_refines (s : frameloop.FrameLoop) (m : Model.Loop) (a : approve.Approval) (hs : Spec.LoopRel s m) :
    frameloop.FrameLoop.set_approval s a ⦃ s' => Spec.LoopRel s' (m.setApproval (Spec.appr a)) ⦄ := sorry

theorem finish_refines (s : frameloop.FrameLoop) (m : Model.Loop) (hs : Spec.appr s.approval = m.approval) :
    frameloop.FrameLoop.finish s ⦃ r =>
      Spec.Rel (fun (p : Array Std.U8 20#usize) (q : Model.Addr) => Spec.addr p = q) r (Model.Loop.finish m) ⦄ := sorry

theorem begin_frame_refines {D : Type} (s : frameloop.FrameLoop) (m : Model.Loop) (tx : types.FrameTx D) (fl : List Model.Frame)
    (i : Std.Usize) (hs : Spec.LoopRel s m) (hf : Spec.FramesRel tx fl) :
    frameloop.FrameLoop.begin_frame s tx i ⦃ r =>
      Spec.Rel (fun b (q : Model.Begin × Model.Loop) => Spec.beginOf b = q.1 ∧ Spec.LoopRel r.2 q.2) r.1 (Model.beginFrame fl m i.val) ⦄ := sorry

theorem end_frame_refines {D : Type} (s : frameloop.FrameLoop) (m : Model.Loop) (tx : types.FrameTx D) (fl : List Model.Frame)
    (i : Std.Usize) (result : frameloop.FrameResult) (gas : Std.U64) (hs : Spec.LoopRel s m) (hf : Spec.FramesRel tx fl) :
    frameloop.FrameLoop.end_frame s tx i result gas ⦃ r =>
      Spec.Rel (fun e (q : Model.End × Model.Loop) => Spec.endOf e = q.1 ∧ Spec.LoopRel r.2 q.2) r.1
        (Model.endFrame fl m i.val (Spec.resultOk result) gas.val) ⦄ := sorry

theorem verifier_check_refines {E : Type} (inst : verifier.Crypto E) (e : E) (k : Model.Crypto)
    (hk : ∀ d : Slice Std.U8, inst.keccak e d ⦃ w => Spec.bytes w.val = k.keccak (Spec.bytes d.val) ⦄)
    (hm : ∀ (v : verifier.Verifier) (pk sg : Slice Std.U8) (msg : Array Std.U8 32#usize),
      inst.mldsa e v pk sg msg ⦃ b => b = k.mldsa (Spec.level v) (Spec.bytes pk.val) (Spec.bytes sg.val) (Spec.bytes msg.val) ⦄)
    (v : verifier.Verifier) (key msg : Array Std.U8 32#usize) (proof : Slice Std.U8) (ga g : Std.U64) :
    verifier.check inst e v key msg proof ga g ⦃ r =>
      r = Model.checkClaim k (Spec.level v) (Spec.bytes key.val) (Spec.bytes msg.val) (Spec.bytes proof.val) ga.val g.val ⦄ := sorry

end ostia_frames_proved

/-! ## The model of rule set 1 (Model.lean): L2a to L2e

Each theorem is about the executable model, which is in the plain definitions of `Model.lean` that a reviewer reads against EIP-8141 as pinned. The decisions that are proved on the translated Rust
are the first theorems of this file (256-bit arithmetic and the fee budget); the model is held to the Rust by the vector file the model writes and the Rust replays (formal/README.md). -/

namespace ostia_frames_proved.Model

/-- L2a. A frame in SENDER mode runs only when the sender is approved: `begin_frame` returns `Run` for it only then. -/
theorem sender_frame_needs_approval {fl : List Frame} {s s' : Loop} {i : Nat} {b : Bool}
    (h : beginFrame fl s i = .good (.run b, s')) (f : Frame) (hf : fl[i]? = some f) (hm : f.mode = .sender) :
    s.approval.senderApproved = true := sorry

/-- L2a. A frame that the adapter runs through `begin_frame` and `end_frame` is skipped, or its sender was approved when it began. -/
theorem sender_frame_runs_only_after_approval (c : Ctx) (rs : Run) (i : Nat) (rep : Rep) (rs' : Run) (h : runFrame c rs i rep = .good rs')
    (f : Frame) (hf : c.fl[i]? = some f) (hm : f.mode = .sender) : rs.lp.skipping = true ∨ rs.lp.approval.senderApproved = true := sorry

/-- L2a. Every grant of `APPROVE` moves the approval forward: an approved sender stays approved, a payer stays the payer. -/
theorem approve_grant_moves_forward {cur : Approval} {i : ApproveIn} {n : Approval} {e : Nat} {inc coll : Bool}
    (h : decideApprove cur i = .grant n e inc coll) : cur.le n := sorry

/-- L2a. A frame whose flags have no approval scope bit (every frame inside an atomic batch, by the static rules) can never be approved: `APPROVE` reverts. -/
theorem approve_needs_a_scope_bit (cur : Approval) (i : ApproveIn) (h : i.frameFlags &&& 3 = 0) : decideApprove cur i = .revert := sorry

/-- L2a, L2c. A grant that raises the sender's nonce is one that sets the payer, and only when there was none; the sender is approved then. -/
theorem payment_grant_sets_payer_once {cur : Approval} {i : ApproveIn} {n : Approval} {e : Nat} {coll : Bool}
    (h : decideApprove cur i = .grant n e true coll) : cur.payer = none ∧ n.payer = some i.resolvedTarget ∧ n.senderApproved = true := sorry

/-- L2a, L2c. A grant that does not raise the nonce keeps the payer. -/
theorem other_grants_keep_payer {cur : Approval} {i : ApproveIn} {n : Approval} {e : Nat} {coll : Bool}
    (h : decideApprove cur i = .grant n e false coll) : n.payer = cur.payer := sorry

/-- L2c. An `APPROVE` event raises the sender's nonce by one exactly when it sets the payer from none, and by nothing otherwise. -/
theorem approve_event_nonce (c : Ctx) (i : Nat) (rs rs' : Run) (scope address balance : Nat) (dead paid : Bool)
    (h : rs' = applyEv c i rs (.approve scope address balance dead paid)) :
    (rs'.w.nonce = rs.w.nonce ∧ rs'.lp.approval.payer = rs.lp.approval.payer) ∨
    (rs'.w.nonce = rs.w.nonce + 1 ∧ rs.lp.approval.payer = none ∧ rs'.lp.approval.payer ≠ none) := sorry

/-- L2a. The loop ends with a payer exactly when the approval holds one. -/
theorem finish_ok_iff (s : Loop) (p : Addr) : s.finish = .good p ↔ s.approval.payer = some p := sorry

/-- L2a. A transaction that ends with no payer is invalid: `NoPayer`. -/
theorem finish_bad_iff (s : Loop) : s.finish = .bad .noPayer ↔ s.approval.payer = none := sorry

/-- L2a. After any frame of a run, the approval is at least what it was before it. -/
theorem approval_moves_forward (c : Ctx) (hns : NoScopeInBatch c.fl) (pre : List Rep) (rs : Run)
    (hpre : runFrames c (Run.init c) 0 pre = .good rs) (rep : Rep) (rs' : Run) (h : runFrame c rs pre.length rep = .good rs') :
    rs.lp.approval.le rs'.lp.approval := sorry

/-- L2a. A payer, once set, is the payer for the rest of the transaction. -/
theorem payer_never_changes (c : Ctx) (hns : NoScopeInBatch c.fl) (pre : List Rep) (rs : Run)
    (hpre : runFrames c (Run.init c) 0 pre = .good rs) (rep : Rep) (rs' : Run) (h : runFrame c rs pre.length rep = .good rs')
    (p : Addr) (hp : rs.lp.approval.payer = some p) : rs'.lp.approval.payer = some p := sorry

/-- L2a. A frame that ran and failed leaves the approval as it was when the frame began. -/
theorem failed_frame_takes_its_approval (c : Ctx) (hns : NoScopeInBatch c.fl) (pre : List Rep) (rs : Run)
    (hpre : runFrames c (Run.init c) 0 pre = .good rs) (rep : Rep) (rs' : Run) (h : runFrame c rs pre.length rep = .good rs')
    (hok : rep.ok = false) (hrun : ∃ b lp, beginFrame c.fl rs.lp pre.length = .good (.run b, lp)) :
    rs'.lp.approval = rs.lp.approval := sorry

/-- L2a. A skipped frame changes neither the approval nor the adapter's state. -/
theorem skipped_frame_changes_nothing (c : Ctx) (hns : NoScopeInBatch c.fl) (pre : List Rep) (rs : Run)
    (hpre : runFrames c (Run.init c) 0 pre = .good rs) (rep : Rep) (rs' : Run) (h : runFrame c rs pre.length rep = .good rs')
    (lp : Loop) (hs : beginFrame c.fl rs.lp pre.length = .good (.skip, lp)) :
    rs'.lp.approval = rs.lp.approval ∧ rs'.w = rs.w := sorry

/-- L2a, L2c. A transaction the run accepts has passed the start checks and has exactly one payer, an approved sender, `max_cost` taken from that payer and no other, and a nonce that is the start nonce plus one for the payment plus the accounts the sender created. -/
theorem valid_tx_has_exactly_one_payer (c : Ctx) (txChain txNonce chain : Nat) (reps : List Rep) (p : Addr) (rs : Run)
    (hns : NoScopeInBatch c.fl) (h : runTx c txChain txNonce chain reps = .good (p, rs)) :
    txChain = chain ∧ txNonce = c.start ∧ rs.lp.approval.payer = some p ∧ rs.lp.approval.senderApproved = true ∧
      rs.w.collected = some (p, c.maxCost) ∧ rs.w.nonce = c.start + 1 + rs.w.creates := sorry

/-- L2c. The deploy case: signed at 0, the sender's CREATE2 makes it 1 and the payment makes it 2. -/
theorem deploy_nonce_zero_one_two (c : Ctx) (txChain txNonce chain : Nat) (reps : List Rep) (p : Addr) (rs : Run)
    (hns : NoScopeInBatch c.fl) (h : runTx c txChain txNonce chain reps = .good (p, rs)) (hs : c.start = 0) (hc : rs.w.creates = 1) :
    txNonce = 0 ∧ rs.w.nonce = 2 := sorry

/-- L2c. After a valid transaction, the same signed transaction fails the start check on every chain: the sender's nonce is no longer its nonce. -/
theorem signed_transaction_is_included_once (c : Ctx) (txChain txNonce chain : Nat) (reps : List Rep) (p : Addr) (rs : Run)
    (hns : NoScopeInBatch c.fl) (h : runTx c txChain txNonce chain reps = .good (p, rs)) (chain' : Nat) :
    ∃ e, checkStart txChain txNonce chain' rs.w.nonce = .bad e := sorry

/-- L2c. The sender's nonce is never below its start value, at any point of a run. -/
theorem nonce_never_below_start (c : Ctx) (hns : NoScopeInBatch c.fl) (reps : List Rep) (rs : Run)
    (h : runFrames c (Run.init c) 0 reps = .good rs) : c.start ≤ rs.w.nonce := sorry

/-- L2c. Between frames with no batch open, the sender's nonce does not fall (inside a batch, a failure returns it to the batch's start, which is not below the nonce at that start). -/
theorem nonce_does_not_fall_outside_a_batch (c : Ctx) (hns : NoScopeInBatch c.fl) (pre : List Rep) (rs : Run)
    (hpre : runFrames c (Run.init c) 0 pre = .good rs) (rep : Rep) (rs' : Run) (h : runFrame c rs pre.length rep = .good rs')
    (hb : rs.lp.batchOpen = false) : rs.w.nonce ≤ rs'.w.nonce := sorry

/-- L2c. The start check accepts exactly when the chain id and the nonce are the expected ones. -/
theorem start_check_iff (a b c d : Nat) : checkStart a b c d = .good () ↔ a = c ∧ b = d := sorry

/-- L2d. The required fee is `max_gas * base_fee`, `max_cost` is that and the priority fee, and `max_cost` is never above `max_fee`. -/
theorem fee_budget_adds_up (a : Anchors) (mf pr b : Nat) (f : Fees) (h : feesOf a mf pr b = .good f) :
    f.required = b * a.maxGas ∧ f.maxCost = f.required + f.maxPriority ∧ f.maxCost ≤ mf := sorry

/-- L2d. The settlement adds up: base fee paid, priority fee paid and the refund are exactly `max_cost`. -/
theorem settle_adds_up (fs : List Frame) (used : List Nat) (a : Anchors) (mc rc base prio : Nat) (s : Settle)
    (h : settleOf fs used a mc rc base prio = .good s) : s.basePaid + s.priorityPaid + s.refund = mc := sorry

/-- L2d. A transaction pays at least its intrinsic cost, and at most `max_gas`. -/
theorem gas_used_at_least_intrinsic (fs : List Frame) (sender : Addr) (used : List Nat) (mc rc base prio : Nat) (s : Settle)
    (h : settleOf fs used (anchorsOf fs sender) mc rc base prio = .good s) :
    intrinsic fs sender ≤ s.gasUsed ∧ s.gasUsed ≤ (anchorsOf fs sender).maxGas := sorry

/-- L2d. After the fee budget has been accepted, the settlement is never an `Overflow`. -/
theorem settle_never_overflows (fs : List Frame) (sender : Addr) (used : List Nat) (mf pr base rc : Nat) (f : Fees)
    (hl : used.length = fs.length) (hf : feesOf (anchorsOf fs sender) mf pr base = .good f) :
    ∃ s, settleOf fs used (anchorsOf fs sender) f.maxCost rc base pr = .good s := sorry

/-- L2d. Once the anchors fit 64 bits and the fee fields 256, every amount of the settlement does: nothing wraps. -/
theorem settle_fits_machine_words (fs : List Frame) (sender : Addr) (used : List Nat) (mf pr base rc : Nat) (f : Fees) (s : Settle)
    (hg : fitsU64 (anchorsOf fs sender).maxGas) (hmf : fitsU256 mf)
    (hf : feesOf (anchorsOf fs sender) mf pr base = .good f)
    (hs : settleOf fs used (anchorsOf fs sender) f.maxCost rc base pr = .good s) :
    fitsU64 s.gasUsed ∧ fitsU64 s.unused ∧ fitsU256 f.maxCost ∧ fitsU256 s.basePaid ∧ fitsU256 s.priorityPaid ∧ fitsU256 s.refund := sorry

/-- L2d. Only the payer is charged: no other account, and the payer pays the base fee and the priority fee paid, never more than `max_fee`. -/
theorem only_the_payer_is_charged (fs : List Frame) (sender : Addr) (start txChain txNonce chain maxFee prio base rc : Nat) (reps : List Rep)
    (p : Addr) (rs : Run) (s : Settle) (hns : NoScopeInBatch fs)
    (h : runWhole fs sender start txChain txNonce chain maxFee prio base rc reps = .good (p, rs, s)) :
    (∀ a, a ≠ p → ledger (.good (p, rs, s)) a = 0) ∧ ledger (.good (p, rs, s)) p = s.basePaid + s.priorityPaid ∧
      s.basePaid + s.priorityPaid ≤ maxFee := sorry

/-- L2d. An invalid transaction has an all-zero ledger. This holds by the model's definition of `ledger`, which is `0` for every `.bad` result (the proof is `rfl` after a rewrite): it is not a property of a run, and it
makes no claim about the engines. What holds the engines to it is a rule outside this crate and outside this proof: an `Err` of these rules means the transaction is invalid, and an invalid transaction makes its block invalid (`error.rs`), so it is never applied and moves no value. -/
theorem invalid_moves_no_value (fs : List Frame) (sender : Addr) (start txChain txNonce chain maxFee prio base rc : Nat) (reps : List Rep) (e : Err)
    (h : runWhole fs sender start txChain txNonce chain maxFee prio base rc reps = .bad e) :
    ledger (runWhole fs sender start txChain txNonce chain maxFee prio base rc reps) = fun _ => 0 := sorry

/-- L2e. A claim to `0x7713` or `0x7714` holds exactly when the proof has the level's length, the gas after the entry access covers the configured gas, the keccak of the proof's first `key_len` bytes is the key, and the ML-DSA check of the level accepts the message under that key and the rest of the proof. -/
theorem check_claim_iff (k : Crypto) (v : Level) (key msg proof : List Nat) (ga g : Nat) :
    checkClaim k v key msg proof ga g = true ↔
      proof.length = v.proofLen ∧ g ≤ ga ∧ k.keccak (proof.take v.keyLen) = key ∧
        k.mldsa v (proof.take v.keyLen) (proof.drop v.keyLen) msg = true := sorry

/-- L2e. The same on the input `key || msg || proof`. -/
theorem verify_claim_iff (k : Crypto) (v : Level) (input : List Nat) (ga g : Nat) :
    verifyClaim k v input ga g = true ↔
      input.length = 64 + v.proofLen ∧ g ≤ ga ∧ k.keccak ((input.drop 64).take v.keyLen) = input.take 32 ∧
        k.mldsa v ((input.drop 64).take v.keyLen) ((input.drop 64).drop v.keyLen) ((input.drop 32).take 32) = true := sorry

/-- L2b. The preimage reads every covered field: two transactions with the same preimage (the pieces joined in order) have the same chain id, nonce, sender, frames (mode, flags, target, limits, value, and the data or a proof frame's claim and the length of its proof), fees and blob list. -/
theorem preimage_is_injective_on_covered_fields (t t' : Tx) (hw : t.covered.Wf) (hw' : t'.covered.Wf) (h : preimage t = preimage t') :
    t.covered = t'.covered := sorry

/-- L2b. Only the covered fields matter: the proof's bytes past its claim are not in the preimage. -/
theorem preimage_ignores_proof_bytes (t t' : Tx) (h : t.covered = t'.covered) : preimage t = preimage t' := sorry

/-- L2b. If two transactions have the same signature hash, they agree on every covered field, unless keccak maps these two preimages, different, to one value (collision resistance as a premise about these two inputs, never injectivity of the hash). -/
theorem sig_hash_binds_every_covered_field (H : List Nat → List Nat) (t t' : Tx) (hw : t.covered.Wf) (hw' : t'.covered.Wf)
    (h : sigHash H t = sigHash H t') : t.covered = t'.covered ∨ CollisionIn H (preimage t) (preimage t') := sorry

/-- L2b. The collision premise is a real statement about two inputs: it fails for an injective hash and holds for a constant one. -/
theorem collision_premise_is_neither_empty_nor_always_true :
    (∃ H : List Nat → List Nat, ∀ a b, ¬ CollisionIn H a b) ∧ (∃ (H : List Nat → List Nat) (a b : List Nat), CollisionIn H a b) := sorry

end ostia_frames_proved.Model
