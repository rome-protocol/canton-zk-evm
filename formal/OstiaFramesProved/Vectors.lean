-- The vector tool: it runs the model of OstiaFramesProved/Model.lean over fixed lists of cases and writes what the model says each one does, as the JSON file
-- guest/frames/vectors/frames-model.json. The Rust (guest/frames/tests/model_vectors.rs) replays every case through `ostia-frames-proved`; PINS records the file's SHA-256.
-- Every expected value comes from Model.lean. Keccak and the ML-DSA check of the verifier cases are two small test functions, defined here and in the Rust test the same way.
--   lean --run OstiaFramesProved/Vectors.lean        writes the file to standard output
import OstiaFramesProved.Model
open ostia_frames_proved.Model

namespace ostia_frames_proved.Vectors

/-! ## Text -/

def hexDigit (n : Nat) : Char := if n < 10 then Char.ofNat (48 + n) else Char.ofNat (87 + n)

def byteHex (b : Nat) : String := String.ofList [hexDigit (b / 16 % 16), hexDigit (b % 16)]

def hexBytes (bs : List Nat) : String := String.join (bs.map byteHex)

/-- A number as `width` bytes, big-endian, in hex. -/
def natHex (n width : Nat) : String := hexBytes ((leFixed width n).reverse)

def q (s : String) : String := "\"" ++ s ++ "\""
def arr (xs : List String) : String := "[" ++ ",".intercalate xs ++ "]"
def obj (kv : List (String × String)) : String := "{" ++ ",".intercalate (kv.map fun (k, v) => q k ++ ":" ++ v) ++ "}"
def num (n : Nat) : String := toString n
def bool (b : Bool) : String := if b then "true" else "false"
def b01 (b : Bool) : String := if b then "1" else "0"

def errName : Err → String
  | .frameCount => "FrameCount" | .senderBeforeApproval => "SenderBeforeApproval" | .verifyFailed => "VerifyFailed"
  | .claimFailed => "ClaimFailed" | .noPayer => "NoPayer" | .wrongChainId => "WrongChainId" | .wrongNonce => "WrongNonce"
  | .overflow => "Overflow" | .insufficientMaxFee => "InsufficientMaxFee"

/-- Everything is written on lines of its own, so that a difference shows. -/
def lines (xs : List String) : String := "[\n" ++ ",\n".intercalate xs ++ "\n]"

/-! ## The test functions of the verifier cases -/

/-- The test keccak: the first 32 bytes of its input, with zeros after the end. -/
def tkeccak (d : List Nat) : List Nat := d.take 32 ++ List.replicate (32 - min 32 d.length) 0

/-- The test check of a precompile: even when the signature's first byte, the message's first byte and 1 for the precompile `0x14` (0 for any other) add up to an even number. -/
def tverify (precompile : Nat) (_pk sig msg : List Nat) : Bool :=
  decide ((sig.headD 0 + msg.headD 0 + (if precompile = 20 then 1 else 0)) % 2 = 0)

def tcrypto : Crypto := ⟨tkeccak, tverify⟩

/-- The two rows of today's table (`guest/frames/vectors/verifiers.json`) and a scheme no row has. -/
def s65 : Scheme := ⟨19, 1952, 3309⟩
def s87 : Scheme := ⟨20, 2592, 4627⟩
def sNone : Scheme := ⟨21, 32, 7856⟩

/-- `len` bytes: byte `j` is `(7 j + seed) mod 256`. -/
def pat (len seed : Nat) : List Nat := (List.range len).map fun j => (7 * j + seed) % 256

/-! ## A deterministic source of numbers -/

structure Rng where
  s : Nat

def Rng.next (r : Rng) (bound : Nat) : Nat × Rng :=
  let s := (r.s * 6364136223846793005 + 1442695040888963407) % 2 ^ 64
  ((s / 2 ^ 20) % bound, ⟨s⟩)

/-! ## Approval -/

def senderA : Nat := 1
def otherA : Nat := 2
def payerP : Nat := 3

def curOf (cs cp : Nat) : Approval := ⟨decide (cs = 1), if cp = 1 then some payerP else none⟩

def payerCode (a : Approval) (resolved : Nat) : Nat :=
  match a.payer with
  | none => 0
  | some p => if p = payerP then 1 else if p = resolved then 2 else 9

def approveRow (scope flags cs cp aeq isb fund dead : Nat) : String :=
  let resolved := if isb = 1 then senderA else otherA
  let inp : ApproveIn := ⟨scope, if aeq = 1 then resolved else 9, flags, resolved, senderA, if fund = 1 then 100 else 99, decide (dead = 1), 100⟩
  let out := match decideApprove (curOf cs cp) inp with
    | .revert => q "r"
    | .grant n e inc coll => arr [b01 n.senderApproved, num (payerCode n resolved), num e, b01 inc, b01 coll]
  arr [num scope, num flags, num cs, num cp, num aeq, num isb, num fund, num dead, out]

def approveRows : List String := Id.run do
  let mut rows := []
  for scope in [0, 1, 2, 3, 4, 256] do
    for flags in [0, 1, 2, 3, 7] do
      for cs in [0, 1] do
        for cp in [0, 1] do
          for aeq in [0, 1] do
            for isb in [0, 1] do
              for fund in [0, 1] do
                for dead in [0, 1] do
                  rows := rows ++ [approveRow scope flags cs cp aeq isb fund dead]
  return rows

/-! ## The frame loop with the adapter -/

/-- A frame of a script: mode, flags, target (0 is the sender) and execution limit. -/
structure SFrame where
  mode : Nat
  flags : Nat
  target : Nat
  exec : Nat

def modeOf (n : Nat) : Mode := match n with | 0 => .default | 1 => .verify | 2 => .sender | _ => .proof

def SFrame.toFrame (f : SFrame) : Frame :=
  ⟨modeOf f.mode, f.flags, if f.target = 0 then none else some f.target, f.exec, 0, 0, []⟩

def evJson : Ev → String
  | .approve sc ad bal dead paid => arr [q "a", num sc, num ad, num bal, b01 dead, b01 paid]
  | .create => arr [q "c"]
  | .restore j => arr [q "r", num j]

def repJson (r : Rep) : String := obj [("ok", b01 r.ok), ("gas", num r.gas), ("evs", arr (r.evs.map evJson))]

def statusNum : Status → Nat | .failure => 0 | .success => 1 | .skipped => 2

/-- The observable state after a frame: approval, adapter's part, the status and gas of the frame. -/
def stateJson (rs : Run) (i : Nat) : String :=
  let (st, gas) := (rs.lp.used.getD i (.skipped, 0))
  let coll := match rs.w.collected with | none => "0" | some (p, _) => num p
  arr [b01 rs.lp.approval.senderApproved, num (match rs.lp.approval.payer with | none => 0 | some p => p), num rs.w.nonce, num rs.w.creates, coll,
    num (statusNum st), num gas]

/-- One frame, in the steps of `runFrame`: what `begin_frame` said (0 skip, 1 run, 2 run and open a batch), what `end_frame` said (0 continue, k+1 unroll from frame k) and the state. The result
is checked against `runFrame`. -/
def traceFrame (c : Ctx) (rs : Run) (i : Nat) (rep : Rep) : Except String (Run × String) :=
  match beginFrame c.fl rs.lp i with
  | .bad e => .ok (rs, arr [q "err", q (errName e)])
  | .good (.skip, _) =>
    match runFrame c rs i rep with
    | .bad e => .error s!"runFrame disagrees at frame {i}: {errName e}"
    | .good rs' => .ok (rs', arr [q "ok", num 0, num 0, stateJson rs' i])
  | .good (.run openB, lp) =>
    let rs1 : Run := { rs with lp := lp, entryW := rs.w, ckW := if openB then rs.w else rs.ckW, held := [(rs.lp.approval, rs.w)] }
    let rs2 := rep.evs.foldl (applyEv c i) rs1
    match endFrame c.fl rs2.lp i rep.ok rep.gas with
    | .bad e => .ok (rs, arr [q "err", q (errName e)])
    | .good (x, _) =>
      match runFrame c rs i rep with
      | .bad e => .error s!"runFrame disagrees at frame {i}: {errName e}"
      | .good rs' => .ok (rs', arr [q "ok", num (if openB then 2 else 1), num (match x with | .cont => 0 | .unroll k => k + 1), stateJson rs' i])

def finishJson (rs : Run) : String :=
  match rs.lp.finish with
  | .good p => arr [q "payer", num p]
  | .bad e => arr [q "err", q (errName e)]

def loopCase (name : String) (fs : List SFrame) (start maxCost : Nat) (reps : List Rep) : String :=
  let frames := fs.map SFrame.toFrame
  let c : Ctx := ⟨frames, senderA, maxCost, start⟩
  let rec go (rs : Run) (i : Nat) : List Rep → List String
    | [] => [finishJson rs]
    | r :: rest =>
      match traceFrame c rs i r with
      | .error m => [q m]
      | .ok (rs', j) =>
        if j.startsWith "[\"err\"" then [j] else j :: go rs' (i + 1) rest
  let trace := go (Run.init c) 0 reps
  obj [("name", q name), ("start", num start), ("maxCost", num maxCost),
    ("frames", arr (fs.map fun f => arr [num f.mode, num f.flags, num f.target, num f.exec])),
    ("reps", arr (reps.map repJson)), ("trace", arr trace)]

def rep (ok : Bool) (gas : Nat) (evs : List Ev) : Rep := ⟨evs, ok, gas⟩

def fr (mode flags target exec : Nat) : SFrame := ⟨mode, flags, target, exec⟩

/-- The mode numbers: 0 default, 1 verify, 2 sender, 3 proof. -/
def handCases : List String :=
  let approveAll := Ev.approve 3 senderA 1000 false true
  [ loopCase "a self-paid send: proof, verify with both scopes, a sender call" [fr 3 0 0 100, fr 1 3 0 100, fr 2 0 9 100] 7 100
      [rep true 0 [], rep true 50 [approveAll], rep true 70 []],
    loopCase "the deploy case: a default frame creates the sender, verify approves both scopes (0 to 1 to 2)" [fr 0 0 8 100, fr 1 3 0 100, fr 2 0 9 100] 0 100
      [rep true 90 [.create], rep true 50 [approveAll], rep true 70 []],
    loopCase "a sponsor: the sender approves execution, another account approves payment" [fr 1 2 0 100, fr 1 1 2 100, fr 2 0 9 100] 4 100
      [rep true 10 [.approve 2 senderA 0 false true], rep true 20 [.approve 1 otherA 1000 false true], rep true 30 []],
    loopCase "a sender frame before approval" [fr 2 0 9 100, fr 1 3 0 100] 1 100 [rep true 5 [], rep true 5 [approveAll]],
    loopCase "a verify frame that fails" [fr 1 3 0 100] 1 100 [rep false 100 [approveAll]],
    loopCase "a proof frame that fails" [fr 3 0 0 100] 1 100 [rep false 100 []],
    loopCase "no payer at the end" [fr 1 2 0 100, fr 2 0 9 100] 1 100 [rep true 5 [.approve 2 senderA 0 false true], rep true 5 []],
    loopCase "a payer that cannot cover max_cost is refused" [fr 1 3 0 100, fr 2 0 9 100] 1 100 [rep true 5 [.approve 3 senderA 99 false true], rep true 5 []],
    loopCase "a dead sender pays the new-account gas, and a grant whose gas is not paid is dropped" [fr 1 3 0 100, fr 1 3 0 100, fr 2 0 9 100] 0 100
      [rep true 5 [.approve 3 senderA 1000 true false], rep true 5 [.approve 3 senderA 1000 true true], rep true 5 []],
    loopCase "an atomic batch of two that succeeds" [fr 1 3 0 100, fr 2 4 9 100, fr 2 4 9 100, fr 2 0 9 100] 2 100
      [rep true 5 [approveAll], rep true 5 [], rep true 5 [.create], rep true 5 []],
    loopCase "an atomic batch that fails in its second frame: the first is unrolled, the rest of the batch is skipped, and the creation goes back" [fr 1 3 0 100, fr 2 4 9 100, fr 2 4 9 100, fr 2 0 9 100, fr 2 0 9 100] 2 100
      [rep true 5 [approveAll], rep true 5 [.create], rep false 100 [], rep true 5 [], rep true 5 []],
    loopCase "a failed frame outside a batch takes its approval and its nonce with it" [fr 1 3 0 100, fr 2 0 9 100, fr 2 0 9 100] 2 100
      [rep true 5 [approveAll], rep false 100 [.create], rep true 5 []],
    loopCase "an enclosing call reverts: back to the state the frame had, and to the one after the grant" [fr 1 3 0 100] 2 100
      [rep true 5 [.create, approveAll, .restore 1, .restore 0, .restore 7]],
    loopCase "a batch that is open at the last frame" [fr 1 3 0 100, fr 2 4 9 100, fr 2 4 9 100] 2 100 [rep true 5 [approveAll], rep true 5 [], rep true 5 []],
    loopCase "approve is refused in a frame with no scope bit" [fr 1 0 0 100, fr 1 3 0 100] 2 100 [rep true 5 [approveAll], rep true 5 [approveAll]] ]

def randomCase (r : Rng) (k : Nat) (approved : Bool) : String × Rng := Id.run do
  let mut r := r
  let (nf, r1) := r.next 6
  r := r1
  let n := nf + 1
  let mut fs : List SFrame := []
  let mut reps : List Rep := []
  for _ in List.range n do
    let (m0, r2) := r.next 4
    let (fl0, r3) := r2.next 8
    let (tg, r4) := r3.next 3
    let (ok0, r5) := r4.next 5
    let (ne, r6) := r5.next 4
    r := r6
    let ok := if approved && fs.isEmpty then 1 else ok0
    -- when `approved`, the first frame approves the sender, and the others are default or sender frames, in batches or not
    let first := approved && fs.isEmpty
    let m := if first then 1 else if approved then (m0 % 2) * 2 else m0
    let fl := if first then 3 else if approved then (fl0 % 2) * 4 else fl0
    fs := fs ++ [fr m fl (if tg = 0 || first then 0 else tg + 7) 50]
    let mut evs : List Ev := if first then [Ev.approve 3 senderA 1000 false true] else []
    for _ in List.range (if first then 0 else ne) do
      let (kind, r7) := r.next 6
      let (sc, r8) := r7.next 5
      let (ad, r9) := r8.next 3
      let (bal, r10) := r9.next 2
      let (de, r11) := r10.next 2
      let (pd, r12) := r11.next 3
      let (rj, r13) := r12.next 4
      r := r13
      let adr := match ad with | 0 => senderA | 1 => otherA | _ => 9
      if kind < 3 then evs := evs ++ [Ev.approve sc adr (if bal = 0 then 99 else 1000) (de = 1) (pd != 0)]
      else if kind = 3 then evs := evs ++ [Ev.create]
      else evs := evs ++ [Ev.restore rj]
    reps := reps ++ [rep (ok != 0) 11 evs]
  let (st, r14) := r.next 3
  return (loopCase s!"generated {k}" fs st 100 reps, r14)

def randomCases : List String := Id.run do
  let mut r : Rng := ⟨20261209⟩
  let mut out := []
  for k in List.range 200 do
    let (c, r') := randomCase r k (decide (k ≥ 120))
    r := r'
    out := out ++ [c]
  return out

/-! ## Fees and settlement -/

structure FCase where
  name : String
  frames : List Frame
  maxFee : Nat
  prio : Nat
  base : Nat
  used : List Nat
  refund : Nat

def fcFrame (mode : Nat) (flags : Nat) (target : Option Nat) (exec value : Nat) (data : List Nat) : Frame :=
  ⟨modeOf mode, flags, target, exec, 0, value, data⟩

def frameJson (f : Frame) : String :=
  arr [num f.mode.toNat, num f.flags, (match f.target with | none => q "" | some t => q (natHex t 20)), num f.execLimit, num f.stateLimit, q (natHex f.value 32), q (hexBytes f.data)]

def anchorsJson (a : Anchors) : String := arr [num a.intrinsic, num a.floor, num a.standard, num a.maxGas]

def feeCase (c : FCase) : String :=
  let a := anchorsOf c.frames senderA
  let fees := feesOf a c.maxFee c.prio c.base
  let feesJ := match fees with
    | .bad e => arr [q "err", q (errName e)]
    | .good f => arr [q "ok", q (natHex f.required 32), q (natHex f.maxPriority 32), q (natHex f.maxCost 32), q (natHex f.gasPrice 32)]
  let settleJ := match fees with
    | .bad _ => q "-"
    | .good f =>
      match settleOf c.frames c.used a f.maxCost c.refund c.base c.prio with
      | .bad e => arr [q "err", q (errName e)]
      | .good s => arr [q "ok", num s.unused, num s.before, num s.applied, num s.gasUsed, q (natHex s.basePaid 32), q (natHex s.priorityPaid 32), q (natHex s.refund 32)]
  obj [("name", q c.name), ("sender", num senderA), ("frames", arr (c.frames.map frameJson)), ("maxFee", q (natHex c.maxFee 32)), ("prio", q (natHex c.prio 32)),
    ("base", q (natHex c.base 32)), ("used", arr (c.used.map num)), ("refund", num c.refund), ("anchors", anchorsJson a), ("fees", feesJ), ("settle", settleJ)]

def sendFrames (proofLen : Nat) (call : List Nat) : List Frame :=
  [fcFrame 3 0 (some 0x7713) 66300 0 (pat 64 1 ++ pat proofLen 2), fcFrame 1 3 none 40000 0 [], fcFrame 2 0 (some 0x33) 100000 0 call]

def feeCases : List String :=
  let send := sendFrames 5261 (pat 36 9)
  let big := 1000000000000
  [ { name := "a send, the floor binds", frames := send, maxFee := big, prio := 1, base := 7, used := [66300, 30000, 80000], refund := 0 },
    { name := "a send, nothing used but the proof", frames := send, maxFee := big, prio := 3, base := 7, used := [66300, 0, 0], refund := 0 },
    { name := "a send, the refund is capped at a fifth", frames := send, maxFee := big, prio := 3, base := 7, used := [66300, 40000, 100000], refund := 1000000 },
    { name := "a send, the fee budget exactly the required", frames := send, maxFee := 7 * (anchorsOf send senderA).maxGas, prio := 3, base := 7, used := [66300, 40000, 100000], refund := 0 },
    { name := "a send, the budget one short", frames := send, maxFee := 7 * (anchorsOf send senderA).maxGas - 1, prio := 3, base := 7, used := [66300, 40000, 100000], refund := 0 },
    { name := "a send, the tip larger than the headroom", frames := send, maxFee := 7 * (anchorsOf send senderA).maxGas + 1000, prio := 5000, base := 7, used := [66300, 40000, 100000], refund := 0 },
    { name := "a send, a zero base fee", frames := send, maxFee := big, prio := 2, base := 0, used := [66300, 40000, 100000], refund := 0 },
    { name := "a send, used lists of the wrong length", frames := send, maxFee := big, prio := 2, base := 1, used := [66300, 40000], refund := 0 },
    { name := "no frames", frames := [], maxFee := big, prio := 2, base := 1, used := [], refund := 0 },
    { name := "a value to another account costs 6,000, to the sender nothing", frames := [fcFrame 2 0 (some 5) 1000 7 [], fcFrame 2 0 (some senderA) 1000 7 [], fcFrame 2 0 none 1000 7 []],
      maxFee := big, prio := 1, base := 3, used := [900, 900, 900], refund := 0 },
    { name := "zero and non-zero bytes", frames := [fcFrame 2 0 (some 5) 1000 0 [0, 0, 1, 0, 255, 0, 0, 3]], maxFee := big, prio := 1, base := 3, used := [1000], refund := 0 },
    { name := "a proof frame priced past its claim", frames := [fcFrame 3 0 (some 0x7713) 5000 0 (pat 64 0 ++ List.replicate 100 0)], maxFee := big, prio := 1, base := 3, used := [5000], refund := 0 },
    { name := "a short proof frame", frames := [fcFrame 3 0 (some 0x7713) 5000 0 (List.replicate 40 0)], maxFee := big, prio := 1, base := 3, used := [5000], refund := 0 },
    { name := "a base fee that is a 256-bit number", frames := send, maxFee := 2 ^ 255, prio := 2 ^ 200, base := 2 ^ 200, used := [66300, 40000, 100000], refund := 5 },
    { name := "no priority fee", frames := send, maxFee := big, prio := 0, base := 11, used := [66300, 40000, 100000], refund := 7 },
    { name := "an ML-DSA-87 send", frames := sendFrames 7219 (pat 4 3), maxFee := big, prio := 1, base := 1, used := [112700, 40000, 1000], refund := 0 } ].map feeCase

/-! ## The signature hash's preimage -/

structure PCase where
  name : String
  tx : Tx

def txJson (p : PCase) : String :=
  let t := p.tx
  obj [("name", q p.name), ("chainId", q (natHex t.chainId 32)), ("nonce", num t.nonce), ("sender", q (natHex t.sender 20)),
    ("frames", arr (t.frames.map frameJson)), ("maxFee", q (natHex t.maxFee 32)), ("prio", q (natHex t.maxPriority 32)), ("blob", q (hexBytes t.blobRaw)),
    ("preimage", q (hexBytes (preimage t)))]

def mkTx (chain nonce : Nat) (frames : List Frame) (maxFee prio : Nat) (blob : List Nat) : Tx := ⟨chain, nonce, 0x1111111111111111111111111111111111111111, frames, maxFee, prio, blob⟩

def preimageCases : List String :=
  let d (n : Nat) := pat n 5
  [ { name := "no frames", tx := mkTx 770101 0 [] 0 0 [] },
    { name := "one default frame", tx := mkTx 770101 5 [fcFrame 0 0 (some 0x33) 21000 0 []] 1000000000 1 [] },
    { name := "data of one byte below 0x80, and of one byte at 0x80", tx := mkTx 1 1 [fcFrame 2 0 none 100 0 [0x7f], fcFrame 2 0 none 100 0 [0x80], fcFrame 2 0 none 100 0 [0]] 1 1 [] },
    { name := "data of 55 and 56 bytes", tx := mkTx 1 1 [fcFrame 2 0 none 100 0 (d 55), fcFrame 2 0 none 100 0 (d 56)] 1 1 [] },
    { name := "data of 255, 256 and 300 bytes", tx := mkTx 1 1 [fcFrame 2 0 none 100 0 (d 255), fcFrame 2 0 none 100 0 (d 256), fcFrame 2 0 none 100 0 (d 300)] 1 1 [] },
    { name := "a proof frame: the preimage carries its claim and the length of the proof", tx := mkTx 770101 0 [fcFrame 3 0 (some 0x7713) 66300 0 (pat 64 1 ++ pat 5261 2)] 5 6 [] },
    { name := "a proof frame of exactly 64 bytes", tx := mkTx 770101 0 [fcFrame 3 0 (some 0x7713) 66300 0 (pat 64 1)] 5 6 [] },
    { name := "a proof frame shorter than its claim", tx := mkTx 770101 0 [fcFrame 3 0 (some 0x7713) 66300 0 (pat 10 1)] 5 6 [] },
    { name := "a proof frame with a proof of one byte", tx := mkTx 770101 0 [fcFrame 3 0 (some 0x7713) 66300 0 (pat 65 1)] 5 6 [] },
    { name := "a send", tx := mkTx 770101 9 (sendFrames 5261 (pat 36 9)) 1000000000000 1 [] },
    { name := "an ML-DSA-87 send", tx := mkTx 770101 9 (sendFrames 7219 (pat 36 9)) 1000000000000 1 [] },
    { name := "values, flags and a state limit", tx := mkTx 5 2 [⟨.sender, 7, some 0x44, 300, 17, 12345, [1, 2, 3]⟩, ⟨.verify, 3, none, 70000, 0, 2 ^ 200, []⟩] (2 ^ 130) (2 ^ 70) [] },
    { name := "numbers at their largest", tx := ⟨2 ^ 256 - 1, 2 ^ 64 - 2, 2 ^ 160 - 1, [⟨.sender, 255, some (2 ^ 160 - 1), 2 ^ 64 - 1, 2 ^ 64 - 1, 2 ^ 256 - 1, [0x80]⟩], 2 ^ 256 - 1, 2 ^ 256 - 1, []⟩ },
    { name := "a blob list is fed unchanged", tx := mkTx 1 1 [fcFrame 2 0 none 100 0 [1]] 1 1 (d 70) },
    { name := "two proof frames and a verify", tx := mkTx 770101 3 [fcFrame 3 0 (some 0x7713) 66300 0 (pat 64 3 ++ pat 5261 4), fcFrame 3 0 (some 0x7714) 112700 0 (pat 64 7 ++ pat 7219 8),
      fcFrame 1 3 none 40000 0 []] 7 3 [] },
    { name := "twenty frames of growing data", tx := mkTx 9 9 ((List.range 20).map fun k => fcFrame (k % 3) (k % 8) (if k % 2 = 0 then some (k + 1) else none) (100 + k) 0 (d (k * 7))) 11 3 [] } ].map txJson

/-! ## The verifiers -/

def verifyCase (name : String) (v : Scheme) (keyOk : Bool) (msgSeed : Nat) (len seed ga g : Nat) : String :=
  let proof := pat len seed
  let pk := proof.take v.keyLen
  let key0 := tkeccak pk
  let key := if keyOk then key0 else (key0.headD 0 + 1) % 256 :: key0.tail
  let msg := pat 32 msgSeed
  let input := key ++ msg ++ proof
  obj [("name", q name), ("precompile", num v.precompile), ("keyLen", num v.keyLen), ("sigLen", num v.sigLen), ("key", q (hexBytes key)), ("msg", q (hexBytes msg)), ("len", num len),
    ("seed", num seed), ("ga", num ga), ("g", num g), ("check", bool (checkClaim tcrypto v key msg proof ga g)), ("verify", bool (verifyClaim tcrypto v input ga g))]

def shortCase (name : String) (v : Scheme) (input : List Nat) (ga g : Nat) : String :=
  obj [("name", q name), ("precompile", num v.precompile), ("keyLen", num v.keyLen), ("sigLen", num v.sigLen), ("input", q (hexBytes input)), ("ga", num ga), ("g", num g),
    ("verify", bool (verifyClaim tcrypto v input ga g))]

def verifierCases : List String :=
  let lvls := [(s65, 5261), (s87, 7219)]
  (lvls.flatMap fun (v, n) =>
    [ verifyCase "a proof that holds (even)" v true 0 n 0 66200 66200,
      verifyCase "a proof that holds (odd message)" v true 1 n 1 66200 66200,
      verifyCase "the check refuses, the key matches" v true 1 n 0 66200 66200,
      verifyCase "the key does not match" v false 0 n 0 66200 66200,
      verifyCase "the gas after the entry access is one short" v true 0 n 0 66199 66200,
      verifyCase "the gas after the entry access is far above" v true 0 n 0 10000000 66200,
      verifyCase "the proof is one byte short" v true 0 (n - 1) 0 66200 66200,
      verifyCase "the proof is one byte long" v true 0 (n + 1) 0 66200 66200,
      verifyCase "the proof is empty" v true 0 0 0 66200 66200,
      verifyCase "the other level's proof" v true 0 (if v = s65 then 7219 else 5261) 0 66200 66200,
      verifyCase "no gas is configured" v true 0 n 0 0 0 ]) ++
  [ shortCase "an input of 63 bytes" s65 (pat 63 1) 100 0, shortCase "an empty input" s65 [] 100 0, shortCase "exactly 64 bytes" s87 (pat 64 1) 100 0,
    shortCase "64 bytes and a proof of one byte" s65 (pat 65 1) 100 0,
    verifyCase "a scheme no row has: a proof that holds" sNone true 0 7888 0 66200 66200,
    verifyCase "a scheme no row has: the proof is one byte short" sNone true 0 7887 0 66200 66200 ]

/-! ## The file -/

def file : String :=
  "{\n\"doc\":" ++ q "Written by formal/OstiaFramesProved/Vectors.lean from formal/OstiaFramesProved/Model.lean; replayed by guest/frames/tests/model_vectors.rs" ++
  ",\n\"approve\":" ++ lines approveRows ++
  ",\n\"loop\":" ++ lines (handCases ++ randomCases) ++
  ",\n\"fees\":" ++ lines feeCases ++
  ",\n\"preimage\":" ++ lines preimageCases ++
  ",\n\"verifier\":" ++ lines verifierCases ++ "\n}\n"

end ostia_frames_proved.Vectors

def main : IO Unit := IO.print ostia_frames_proved.Vectors.file
