-- The vector tool: it runs the model of OstiaChain/Spec.lean, with the real hash (SHA-256 of the ASCII text, as `T.sha256` in Daml), over a list of traces
-- of choices against the Daml test chain, and writes what the model says each step does. Every expected value comes from `Spec.lean`.
--   lean --run OstiaChain/Vectors.lean json         the vector file daml/vectors/zk-chain-v1.json
--   lean --run OstiaChain/Vectors.lean daml         the same traces as Daml data, daml/test/src/Zk/ChainModelVectors.daml
--   lean --run OstiaChain/Vectors.lean check FILE   check daml/vectors/hash-chain-v1.json (a seed and three links) against the model
import Lean.Data.Json
import OstiaChain.Spec
open OstiaChain

/-! ## SHA-256, over text. The constants are computed, from the first primes, as FIPS 180-4 defines them. -/

namespace OstiaChain.Vectors

def iroot (k n : Nat) : Nat := Id.run do
  let mut lo := 0
  let mut hi := n + 1
  while hi - lo > 1 do
    let mid := (lo + hi) / 2
    if mid ^ k ≤ n then lo := mid else hi := mid
  return lo

def primes (count : Nat) : List Nat := Id.run do
  let mut ps : List Nat := []
  let mut n := 2
  while ps.length < count do
    if ps.all (fun p => n % p != 0) then ps := ps ++ [n]
    n := n + 1
  return ps

def kConst : Array UInt32 := (primes 64).toArray.map fun p => UInt32.ofNat (iroot 3 (p * 2 ^ 96) % 2 ^ 32)
def h0Const : Array UInt32 := (primes 8).toArray.map fun p => UInt32.ofNat (iroot 2 (p * 2 ^ 64) % 2 ^ 32)

def rotr (x : UInt32) (n : UInt32) : UInt32 := (x >>> n) ||| (x <<< (32 - n))

def compress (h : Array UInt32) (blk : Array UInt8) : Array UInt32 := Id.run do
  let mut w : Array UInt32 := #[]
  for i in [0:16] do
    let b := fun (j : Nat) => (blk[4 * i + j]!).toUInt32
    w := w.push ((b 0 <<< 24) ||| (b 1 <<< 16) ||| (b 2 <<< 8) ||| b 3)
  for i in [16:64] do
    let s0 := rotr w[i - 15]! 7 ^^^ rotr w[i - 15]! 18 ^^^ (w[i - 15]! >>> 3)
    let s1 := rotr w[i - 2]! 17 ^^^ rotr w[i - 2]! 19 ^^^ (w[i - 2]! >>> 10)
    w := w.push (w[i - 16]! + s0 + w[i - 7]! + s1)
  let mut a := h[0]!
  let mut b := h[1]!
  let mut c := h[2]!
  let mut d := h[3]!
  let mut e := h[4]!
  let mut f := h[5]!
  let mut g := h[6]!
  let mut hh := h[7]!
  for i in [0:64] do
    let bigS1 := rotr e 6 ^^^ rotr e 11 ^^^ rotr e 25
    let ch := (e &&& f) ^^^ ((~~~e) &&& g)
    let t1 := hh + bigS1 + ch + kConst[i]! + w[i]!
    let bigS0 := rotr a 2 ^^^ rotr a 13 ^^^ rotr a 22
    let maj := (a &&& b) ^^^ (a &&& c) ^^^ (b &&& c)
    let t2 := bigS0 + maj
    hh := g
    g := f
    f := e
    e := d + t1
    d := c
    c := b
    b := a
    a := t1 + t2
  return #[h[0]! + a, h[1]! + b, h[2]! + c, h[3]! + d, h[4]! + e, h[5]! + f, h[6]! + g, h[7]! + hh]

def pad (msg : Array UInt8) : Array UInt8 := Id.run do
  let l := msg.size
  let mut m := msg.push 0x80
  for _ in [0:(64 - (l + 9) % 64) % 64] do
    m := m.push 0
  for i in [0:8] do
    m := m.push (UInt8.ofNat ((l * 8 / 2 ^ (8 * (7 - i))) % 256))
  return m

def hexDigits : List Char := ['0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'a', 'b', 'c', 'd', 'e', 'f']
def hexWord (x : UInt32) : List Char :=
  (List.range 8).map fun i => hexDigits[((x.toNat / 16 ^ (7 - i)) % 16)]!

/-- SHA-256 of the bytes, as 64 lowercase hex digits. -/
def sha256 (msg : Array UInt8) : List Char := Id.run do
  let m := pad msg
  let mut h := h0Const
  for i in [0:m.size / 64] do
    h := compress h (m.extract (64 * i) (64 * i + 64))
  return h.toList.flatMap hexWord

/-- The hash of the model: SHA-256 of the ASCII text. -/
def H (t : Txt) : Txt := sha256 (t.toArray.map fun c => UInt8.ofNat c.toNat)

def selfTest : IO Unit := do
  let abc := "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
  unless String.ofList (H "abc".toList) == abc do throw (IO.userError "sha256 self-test failed on \"abc\"")
  let long := "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
  unless String.ofList (H long.toList) == "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1" do
    throw (IO.userError "sha256 self-test failed on the two-block message")

/-! ## The traces, against the Daml test chain: its sidecar stub (daml/sidecar/stub.daml) knows these blocks. -/

abbrev Str := String

def rep (c : Char) : Str := String.ofList (List.replicate 64 c)
def digitChar (n : Nat) : Char := Char.ofNat (48 + n)
def hashOf (n : Nat) : Str := rep (digitChar n)
def stubVK : Str := rep 'a'
def stubRoot : Str := rep 'b'
def shaA : Str := rep 'a'
def shaB : Str := rep 'd'
/-- A proof hash the stub sidecar refuses. -/
def shaBad : Str := rep 'b'

/-- The block a header names in the stub, and whether the checks outside the model pass (the gas cap is 30,000,000). -/
def stubBlock (header : Str) : Block × Bool :=
  let blk (n : Nat) (hash parent vk root : Str) : Block :=
    { number := n, blockHash := hash.toList, parentHash := parent.toList, programVK := vk.toList, rootC := root.toList }
  match header with
  | "01" => (blk 1 (hashOf 1) (hashOf 0) stubVK stubRoot, true)
  | "11" => (blk 2 (hashOf 2) (hashOf 1) stubVK stubRoot, true)
  | "02" => (blk 1 (hashOf 1) (hashOf 2) stubVK stubRoot, true)
  | "03" => (blk 2 (hashOf 1) (hashOf 0) stubVK stubRoot, true)
  | "04" => (blk 1 (hashOf 1) (hashOf 0) stubVK stubRoot, false)
  | "05" => (blk 1 (hashOf 1) (hashOf 0) stubRoot stubRoot, true)
  | "06" => (blk 1 (hashOf 1) (hashOf 0) stubVK stubVK, true)
  -- block hashes that are not 64 lowercase hex digits: block 1 with 64 upper-case digits, block 1 with 63 digits, block 2 on the first of them,
  -- and block 2 with 64 upper-case digits on block 1
  | "0b" => (blk 1 (rep 'A') (hashOf 0) stubVK stubRoot, true)
  | "0c" => (blk 1 (String.ofList (List.replicate 63 '1')) (hashOf 0) stubVK stubRoot, true)
  | "0d" => (blk 2 (hashOf 2) (rep 'A') stubVK stubRoot, true)
  | "0e" => (blk 2 (rep 'A') (hashOf 1) stubVK stubRoot, true)
  | _ =>
    match header.toList with
    | ['c', d] =>
      let n := d.toNat - 48
      if 3 ≤ n && n ≤ 9 then (blk n (hashOf n) (hashOf (n - 1)) stubVK stubRoot, true) else (blk 0 "" "" "" "", false)
    | _ => (blk 0 "" "" "" "", false)

inductive VOp
  | advance (header : Str) (proofHash : Option Str) (proofHex : Str)
  | addSeat (seat : Nat) (named : Bool)
  | removeSeat (seat : Nat) (named : Bool)
  | setProgram (vk root : Str)
  | setParties (new : Nat) (named : Bool)
  | checkpoint (count : Nat) (hashes : List Str) (recordNumber : Nat)
  | setChangeDelay (named : Bool) (viaProposal : Bool)
  | addFoldKey (fromBlock : Nat) (viaProposal : Bool)
  | pause
  | unpause

/-- What the model says of a state, which the Daml test reads off the real contracts. -/
structure Snap where
  head : Nat
  hashChain : Option Str
  log : Option (Nat × Nat × Str)
  seats : Option (List Nat)

def snap (s : State) : Snap :=
  { head := s.headNumber, hashChain := s.hashChain.map String.ofList,
    log := s.log.map fun lg => (lg.startNumber, lg.lastNumber, String.ofList lg.lastLink), seats := s.seats }

structure Step where
  op : VOp
  ok : Bool
  after : Snap

structure Case where
  name : Str
  steps : List Step

def start : State := initState 770101 (hashOf 0).toList stubVK.toList stubRoot.toList 0

def toChoice (s : State) (op : VOp) : Except Str Choice :=
  match op with
  | .advance header ph px =>
    let (b, ok) := stubBlock header
    .ok (.advance { block := b, proofHash := ph.map String.toList, proofHexEmpty := px == "", rest := ok && ph != some shaBad })
  | .addSeat seat named => .ok (.addSeat seat named)
  | .removeSeat seat named => .ok (.removeSeat seat named)
  | .setProgram vk root => .ok (.setProgram vk.toList root.toList)
  | .setParties new named => .ok (.setParties new named true)
  | .checkpoint count hashes n =>
    match s.records.find? (·.number == n) with
    | some r => .ok (.checkpoint count (hashes.map String.toList) r true)
    | none => .error s!"no record of block {n}"
  | .setChangeDelay named _ => .ok (.setChangeDelay named)
  | .addFoldKey fromBlock _ => .ok (.addFoldKey fromBlock)
  | .pause => .ok .other
  | .unpause => .ok .other

def runCase (name : Str) (ops : List VOp) : Except Str Case := do
  let mut s := start
  let mut out : Array Step := #[]
  for op in ops do
    let c ← toChoice s op
    let r := step H s c
    s := r.getD s
    out := out.push { op, ok := r.isSome, after := snap s }
  return { name, steps := out.toList }

/-! ## The traces -/

def adv (header : Str) (ph : Str) : VOp := .advance header (some ph) ""
def plonk (header : Str) : VOp := .advance header none "aa"
def hs (a b : Nat) : List Str := (List.range (b + 1 - a)).map fun i => hashOf (a + i)

def handCases : List (Str × List VOp) := [
  ("chain from block 1", [adv "01" shaA, adv "11" shaB, adv "c3" shaA, adv "c4" shaB, adv "c5" shaA]),
  ("plonk blocks, then the chain at block 3",
    [plonk "01", plonk "11", adv "c3" shaA, adv "c4" shaB, plonk "c5", adv "c5" shaB]),
  ("the ratchet",
    [adv "01" shaA, plonk "11", .advance "11" (some shaA) "aa", .advance "11" (some "aaaa") "", .advance "11" (some (rep 'A')) "",
     adv "11" shaBad, .advance "11" (some (rep 'g')) "", adv "11" shaB, plonk "c3", adv "c3" shaA]),
  ("blocks the chain refuses, with the chain started",
    [adv "01" shaA, adv "02" shaB, adv "03" shaB, adv "04" shaB, adv "05" shaB, adv "06" shaB, adv "11" shaB, adv "11" shaB]),
  ("blocks the chain refuses, before block N",
    [plonk "02", plonk "03", plonk "04", plonk "05", plonk "06", plonk "01", plonk "01", adv "11" shaA]),
  ("seats",
    [.addSeat 1 false, plonk "01", .addSeat 2 false, adv "11" shaA, .addSeat 1 false, .addSeat 1 true, .addSeat 1 true, .addSeat 2 true,
     .removeSeat 3 true, .removeSeat 1 false, .removeSeat 1 true, .removeSeat 1 true, adv "c3" shaB, .addSeat 3 true, adv "c4" shaA]),
  ("at most eight seats",
    [adv "01" shaA] ++ (List.range 9).map (fun i => VOp.addSeat (i + 1) true) ++ [.removeSeat 5 true, .addSeat 9 true, adv "11" shaB]),
  ("the program keys",
    [adv "01" shaA, .setProgram (rep 'c') (rep 'd'), adv "11" shaB, .setProgram "abc" (rep 'd'), .setProgram (rep 'A') (rep 'd'),
     .setProgram stubVK stubRoot, adv "11" shaB]),
  ("checkpoints",
    [adv "01" shaA, adv "11" shaB, adv "c3" shaA, adv "c4" shaB, adv "c5" shaA,
     .checkpoint 3 (hs 1 3) 3, .checkpoint 2 (hs 4 5) 5, adv "c6" shaB, adv "c7" shaA, .checkpoint 2 (hs 6 7) 7]),
  ("checkpoints the chain refuses",
    [adv "01" shaA, adv "11" shaB, adv "c3" shaA, adv "c4" shaB, adv "c5" shaA, adv "c6" shaB,
     .checkpoint 3 [hashOf 2, hashOf 1, hashOf 3] 3, .checkpoint 3 [hashOf 1, hashOf 2, hashOf 9] 3, .checkpoint 3 [hashOf 1, hashOf 2, rep 'e'] 3,
     .checkpoint 3 (hs 1 2) 3, .checkpoint 3 (hs 1 3) 4, .checkpoint 2 (hs 1 3) 3, .checkpoint 4 (hs 1 3 ++ [hashOf 4]) 3, .checkpoint 1 [hashOf 1] 1,
     .checkpoint 3 [hashOf 1, hashOf 2, rep 'F'] 3, .checkpoint 3 (hs 2 4) 3, .checkpoint 3 (hs 1 3) 3, .checkpoint 3 (hs 1 3) 3,
     .checkpoint 2 [hashOf 5, hashOf 4] 5, .checkpoint 2 (hs 4 5) 5, .checkpoint 2 (hs 6 7) 6]),
  ("checkpoints over blocks before block N",
    [plonk "01", adv "11" shaA, adv "c3" shaB, adv "c4" shaA, adv "c5" shaB, .checkpoint 2 (hs 1 2) 2, .checkpoint 2 (hs 2 3) 3,
     .checkpoint 2 (hs 2 3) 1, .checkpoint 1 [hashOf 4] 4, .checkpoint 2 (hs 4 5) 4, .checkpoint 2 (hs 4 5) 5]),
  ("a party change",
    [.setParties 1 false, plonk "01", adv "11" shaA, .setParties 1 false, .setParties 2 true, adv "c3" shaB]),
  ("a party change needs a log that reaches the head",
    [adv "01" shaA, adv "11" shaB, adv "c3" shaA, .setParties 1 true, .checkpoint 3 (hs 1 3) 3, .setParties 1 false, .setParties 0 true,
     .setParties 1 true, adv "c4" shaB, .checkpoint 2 [hashOf 4] 4]),
  ("a party change needs no seat",
    [adv "01" shaA, adv "11" shaB, .addSeat 1 true, .checkpoint 2 (hs 1 2) 2, .setParties 1 true, .removeSeat 1 true, .setParties 1 true, adv "c3" shaA]),
  ("choices that change none of the fields",
    [adv "01" shaA, .pause, adv "11" shaB, .unpause, adv "c3" shaA]),
  -- a block hash that is not 64 lowercase hex digits: a block with a proof hash is refused (the chain's link needs a hash of 64 digits), a block before block N carries it
  ("a block hash that is not lowercase hex, with a proof hash",
    [adv "0b" shaA, adv "0c" shaA, adv "01" shaA, adv "0e" shaB, adv "11" shaB, adv "c3" shaA]),
  ("a block hash that is not lowercase hex, before block N",
    [plonk "0b", adv "0d" shaA, adv "c3" shaB, .checkpoint 2 (hs 2 3) 3]),
  ("a block hash of 63 digits, before block N",
    [adv "0c" shaA, plonk "0c"]),
  -- SetChangeDelay, directly and through the proposal the confirmer accepts (AcceptChangeDelay): the log is named from block N and not before
  ("the change delay, before block N",
    [.setChangeDelay false false, .setChangeDelay true false, .setChangeDelay false true, .setChangeDelay true true,
     plonk "01", .setChangeDelay false false, .setChangeDelay true true, plonk "11", .setChangeDelay false true, adv "c3" shaA]),
  ("the change delay, from block N",
    [adv "01" shaA, .setChangeDelay false false, .setChangeDelay false true, .setChangeDelay true false, .setChangeDelay true true,
     adv "11" shaB, .setChangeDelay true true, adv "c3" shaA, .checkpoint 3 (hs 1 3) 3, .setChangeDelay false false, .setChangeDelay true false,
     adv "c4" shaB, adv "c5" shaA, .checkpoint 2 (hs 4 5) 5, .setChangeDelay true true, .setChangeDelay false true, adv "c6" shaB]),
  ("the change delay, from block 3 after blocks without a proof hash",
    [plonk "01", plonk "11", .setChangeDelay true false, adv "c3" shaA, .setChangeDelay true false, .setChangeDelay false false, adv "c4" shaB,
     .setChangeDelay true true, .checkpoint 2 (hs 3 4) 4]),
  -- AddFoldKey, directly and through the proposal (AcceptFoldKey): a key starts above the log's last block, and there is no log before block N
  ("a fold key",
    [.addFoldKey 1 false, plonk "01", .addFoldKey 1 true, adv "11" shaA, adv "c3" shaB, .addFoldKey 0 false, .addFoldKey 1 false, .addFoldKey 1 true,
     .addFoldKey 2 false, .addFoldKey 2 true, .checkpoint 2 (hs 2 3) 3, .addFoldKey 3 false, .addFoldKey 3 true, .addFoldKey 4 false, adv "c4" shaA,
     adv "c5" shaB, .checkpoint 2 (hs 4 5) 5, .addFoldKey 5 false, .addFoldKey 5 true, .addFoldKey 40 true, adv "c6" shaA, adv "c7" shaB,
     .checkpoint 2 (hs 6 7) 7]),
  ("a fold key on a log that has checkpointed",
    [adv "01" shaA, adv "11" shaB, .addFoldKey 1 true, .checkpoint 2 (hs 1 2) 2, .addFoldKey 2 true, .addFoldKey 2 false, .addFoldKey 1 false,
     .addFoldKey 3 true, adv "c3" shaA, adv "c4" shaB, .setChangeDelay true false, .checkpoint 2 (hs 3 4) 4, .addFoldKey 4 true, .addFoldKey 5 false])
]

/-! ## Pseudo-random traces: a fixed generator, choosing from what the model says is possible -/

def lcg (x : Nat) : Nat := (x * 6364136223846793005 + 1442695040888963407) % 2 ^ 64
def pick (x n : Nat) : Nat := (x / 65536) % n

def headerFor (n : Nat) : Str := if n == 1 then "01" else if n == 2 then "11" else "c" ++ toString n

def anyHeaders : List Str := ["01", "11", "02", "03", "04", "05", "06", "c3", "c4", "c5", "c6", "c9"]

def genOps (seed len : Nat) : List VOp := Id.run do
  let mut r := seed
  let mut s := start
  let mut ops : Array VOp := #[]
  let mut paused := false
  let mut pausedOnce := false
  for _ in [0:len] do
    r := lcg r; let k := pick r 10
    r := lcg r; let v := pick r 100
    r := lcg r; let w := pick r 100
    let named := s.log.isSome && v % 5 != 0
    let hasLog := s.log.isSome
    let op : VOp :=
      if k ≤ 4 then
        let header := if v < 80 then headerFor (s.headNumber + 1) else anyHeaders[w % 12]!
        let ph : Option Str := if w < 55 then some shaA else if w < 70 then some shaB else if w < 82 then none
          else if w < 90 then some shaBad else if w < 95 then some (rep 'A') else some "aa"
        .advance header ph (if w % 11 == 0 then "aa" else if ph.isNone then "aa" else "")
      else if k == 5 then .addSeat (1 + v % 3) named
      else if k == 6 then .removeSeat (1 + v % 3) named
      else if k == 7 then
        match s.log with
        | some lg =>
          let count := 2 + v % 3
          let target := lg.lastNumber + count
          let real := (s.records.filter fun r => lg.lastNumber < r.number && r.number ≤ target).map fun r => String.ofList r.blockHash
          let hashes := if w % 5 == 0 && !real.isEmpty then real.set (w % real.length) (rep 'e') else real
          let n := if w % 7 == 0 then target + 1 else target
          if s.records.any (·.number == n) then .checkpoint count hashes n else .advance (headerFor (s.headNumber + 1)) (some shaA) ""
        | none => .advance (headerFor (s.headNumber + 1)) (some shaB) ""
      else if k == 8 then
        if v % 3 == 0 then .setProgram (rep 'c') (rep 'd') else if v % 3 == 1 then .setProgram stubVK stubRoot else .setProgram "abc" stubRoot
      else if paused then .unpause else if pausedOnce then .advance (headerFor (s.headNumber + 1)) none "aa" else .pause
    -- `hasLog` guards the seat and checkpoint choices that name a log
    let op := match op with
      | .addSeat a nm => .addSeat a (nm && hasLog)
      | .removeSeat a nm => .removeSeat a (nm && hasLog)
      | o => o
    match op with
    | .pause => paused := true; pausedOnce := true
    | .unpause => paused := false
    | _ => pure ()
    match toChoice s op with
    | .ok c => s := (step H s c).getD s
    | .error _ => pure ()
    ops := ops.push op
  return ops.toList

def randomCases : List (Str × List VOp) :=
  (List.range 8).map fun i => (s!"pseudo-random trace {i + 1}", genOps (1000 + 7919 * i) 14)

def allCases : Except Str (List Case) :=
  (handCases ++ randomCases).mapM fun (n, ops) => runCase n ops

/-! ## Writing -/

def jstr (x : Str) : Str := "\"" ++ x ++ "\""
def jopt (o : Option Str) : Str := match o with | none => "null" | some x => jstr x
def jbool (b : Bool) : Str := if b then "true" else "false"
def jlist (xs : List Str) : Str := "[" ++ ", ".intercalate xs ++ "]"

def jsnap (a : Snap) : Str :=
  "{\"head\": " ++ toString a.head ++ ", \"hashChain\": " ++ jopt a.hashChain ++ ", \"log\": " ++
    (match a.log with
      | none => "null"
      | some (st, l, k) => "{\"start\": " ++ toString st ++ ", \"last\": " ++ toString l ++ ", \"link\": " ++ jstr k ++ "}") ++
    ", \"seats\": " ++ (match a.seats with | none => "null" | some l => jlist (l.map toString)) ++ "}"

def jop : VOp → Str
  | .advance h ph px => "{\"op\": \"advance\", \"header\": " ++ jstr h ++ ", \"proofHash\": " ++ jopt ph ++ ", \"proofHex\": " ++ jstr px
  | .addSeat n nm => "{\"op\": \"addSeat\", \"seat\": " ++ toString n ++ ", \"named\": " ++ jbool nm
  | .removeSeat n nm => "{\"op\": \"removeSeat\", \"seat\": " ++ toString n ++ ", \"named\": " ++ jbool nm
  | .setProgram vk root => "{\"op\": \"setProgram\", \"programVK\": " ++ jstr vk ++ ", \"rootC\": " ++ jstr root
  | .setParties n nm => "{\"op\": \"setParties\", \"parties\": " ++ toString n ++ ", \"named\": " ++ jbool nm
  | .checkpoint c hashes n => "{\"op\": \"checkpoint\", \"count\": " ++ toString c ++ ", \"hashes\": " ++ jlist (hashes.map jstr) ++ ", \"record\": " ++ toString n
  | .setChangeDelay nm via => "{\"op\": \"setChangeDelay\", \"named\": " ++ jbool nm ++ ", \"viaProposal\": " ++ jbool via
  | .addFoldKey n via => "{\"op\": \"addFoldKey\", \"fromBlock\": " ++ toString n ++ ", \"viaProposal\": " ++ jbool via
  | .pause => "{\"op\": \"pause\""
  | .unpause => "{\"op\": \"unpause\""

def jstep (st : Step) : Str := jop st.op ++ ", \"ok\": " ++ jbool st.ok ++ ", \"after\": " ++ jsnap st.after ++ "}"

def jcase (c : Case) : Str :=
  "    {\"name\": " ++ jstr c.name ++ ", \"steps\": [\n" ++ ",\n".intercalate (c.steps.map fun st => "      " ++ jstep st) ++ "\n    ]}"

def note : Str :=
  "Made by formal/OstiaChain/Vectors.lean from the model of formal/OstiaChain/Spec.lean, with SHA-256 over the ASCII text as the hash (T.sha256 in Daml). " ++
  "Each case is a fresh chain of the Daml test fixture (chain id 770101, genesis hash 64 zeros, program key 64 a, ZisK root 64 b; block hashes are 64 times the block's digit, " ++
  "as the stub sidecar answers); each step is one choice, whether the chain accepts it (ok), and what the chain holds after it: the head, the hash chain, the checkpoint log " ++
  "(first block, last checkpointed block, last link) and the seat list (the numbers name the test's seats). A refused step leaves everything as it was. " ++
  "A step that names a log (named) names the chain's own log; before block N there is none, and the replay names the log of another chain. A step with viaProposal goes through the proposal that the confirmer accepts (AcceptChangeDelay, AcceptFoldKey). " ++
  "The Daml tests replay every step against the real templates (daml/test/src/Zk/ChainModelTest.daml, whose data is daml/test/src/Zk/ChainModelVectors.daml, made from this file)."

def renderJson (cs : List Case) : Str :=
  "{\n  \"name\": \"zk-chain-v1\",\n  \"note\": " ++ jstr note ++ ",\n  \"chainId\": 770101,\n  \"genesisHash\": " ++ jstr (hashOf 0) ++
  ",\n  \"programVK\": " ++ jstr stubVK ++ ",\n  \"rootC\": " ++ jstr stubRoot ++ ",\n  \"cases\": [\n" ++ ",\n".intercalate (cs.map jcase) ++ "\n  ]\n}\n"

/-! ### The same traces as Daml data -/

def dopt (o : Option Str) : Str := match o with | none => "None" | some x => "Some " ++ jstr x
def dint (n : Nat) : Str := toString n
def dbool (b : Bool) : Str := if b then "True" else "False"

def dsnap (a : Snap) : Str :=
  "(VState { head = " ++ dint a.head ++ ", hashChain = " ++ dopt a.hashChain ++ ", logStart = " ++
    (match a.log with | none => "None" | some (st, _, _) => "Some " ++ dint st) ++ ", logLast = " ++
    (match a.log with | none => "None" | some (_, l, _) => "Some " ++ dint l) ++ ", logLink = " ++
    (match a.log with | none => "None" | some (_, _, k) => "Some " ++ jstr k) ++ ", seats = " ++
    (match a.seats with | none => "None" | some l => "Some " ++ jlist (l.map dint)) ++ " })"

def dop : VOp → Str
  | .advance h ph px => "(VAdvance { header = " ++ jstr h ++ ", proofHash = " ++ (match ph with | none => "None" | some x => "Some " ++ jstr x) ++ ", proofHex = " ++ jstr px ++ " })"
  | .addSeat n nm => "(VAddSeat { seat = " ++ dint n ++ ", named = " ++ dbool nm ++ " })"
  | .removeSeat n nm => "(VRemoveSeat { seat = " ++ dint n ++ ", named = " ++ dbool nm ++ " })"
  | .setProgram vk root => "(VSetProgram { programVK = " ++ jstr vk ++ ", rootC = " ++ jstr root ++ " })"
  | .setParties n nm => "(VSetParties { parties = " ++ dint n ++ ", named = " ++ dbool nm ++ " })"
  | .checkpoint c hashes n => "(VCheckpoint { count = " ++ dint c ++ ", hashes = " ++ jlist (hashes.map jstr) ++ ", record = " ++ dint n ++ " })"
  | .setChangeDelay nm via => "(VSetChangeDelay { named = " ++ dbool nm ++ ", viaProposal = " ++ dbool via ++ " })"
  | .addFoldKey n via => "(VAddFoldKey { fromBlock = " ++ dint n ++ ", viaProposal = " ++ dbool via ++ " })"
  | .pause => "VPause"
  | .unpause => "VUnpause"

def dstep (st : Step) : Str := "(VStep { op = " ++ dop st.op ++ ", ok = " ++ dbool st.ok ++ ", after = " ++ dsnap st.after ++ " })"

def dcase (c : Case) : Str :=
  "(VCase { name = " ++ jstr c.name ++ ", steps =\n    [ " ++ "\n    , ".intercalate (c.steps.map dstep) ++ "\n    ] })"

def renderDaml (cs : List Case) : Str :=
  "-- Made by formal/OstiaChain/Vectors.lean from the model of formal/OstiaChain/Spec.lean: do not edit. The data of daml/vectors/zk-chain-v1.json, whose SHA-256 is below\n" ++
  "-- (tests/static.sh checks that it is the one PINS records, ZK_CHAIN_VECTORS_SHA256). Daml cannot read a file, so the test holds the traces as data.\n" ++
  "module Zk.ChainModelVectors where\n\n" ++
  "data VOp\n  = VAdvance with header : Text; proofHash : Optional Text; proofHex : Text\n  | VAddSeat with seat : Int; named : Bool\n" ++
  "  | VRemoveSeat with seat : Int; named : Bool\n  | VSetProgram with programVK : Text; rootC : Text\n  | VSetParties with parties : Int; named : Bool\n" ++
  "  | VCheckpoint with count : Int; hashes : [Text]; record : Int\n  | VSetChangeDelay with named : Bool; viaProposal : Bool\n  | VAddFoldKey with fromBlock : Int; viaProposal : Bool\n  | VPause\n  | VUnpause\n  deriving (Eq, Show)\n\n" ++
  "data VState = VState with\n    head : Int\n    hashChain : Optional Text\n    logStart : Optional Int\n    logLast : Optional Int\n    logLink : Optional Text\n    seats : Optional [Int]\n  deriving (Eq, Show)\n\n" ++
  "data VStep = VStep with op : VOp; ok : Bool; after : VState\n  deriving (Eq, Show)\n\n" ++
  "data VCase = VCase with name : Text; steps : [VStep]\n  deriving (Eq, Show)\n\n" ++
  "vectorsSha256 : Text\nvectorsSha256 = " ++ jstr (String.ofList (sha256 (renderJson cs).toUTF8.toList.toArray)) ++ "\n\n" ++
  "vectorCases : [VCase]\nvectorCases =\n  [ " ++ "\n  , ".intercalate (cs.map dcase) ++ "\n  ]\n"

/-! ## The check of daml/vectors/hash-chain-v1.json: a seed and three links, made outside Daml, against the model -/

def checkHashChain (path : Str) : IO Unit := do
  let j ← IO.ofExcept (Lean.Json.parse (← IO.FS.readFile path))
  let seed ← IO.ofExcept (j.getObjVal? "seed")
  let cid ← IO.ofExcept (seed.getObjValAs? Nat "chainId")
  let parent ← IO.ofExcept (seed.getObjValAs? Str "parentHash")
  let result ← IO.ofExcept (seed.getObjValAs? Str "result")
  let mut prev := seedOf H cid parent.toList
  unless String.ofList prev == result do throw (IO.userError "the seed of hash-chain-v1.json is not the model's")
  let links ← IO.ofExcept (j.getObjValAs? (Array Lean.Json) "links")
  for l in links do
    let before ← IO.ofExcept (l.getObjValAs? Str "previous")
    let bh ← IO.ofExcept (l.getObjValAs? Str "blockHash")
    let res ← IO.ofExcept (l.getObjValAs? Str "result")
    unless String.ofList prev == before do throw (IO.userError "a link of hash-chain-v1.json does not follow the one before")
    prev := link H prev bh.toList
    unless String.ofList prev == res do throw (IO.userError "a link of hash-chain-v1.json is not the model's")
  IO.eprintln s!"hash-chain-v1.json: the seed and {links.size} links are the model's"

end OstiaChain.Vectors

open OstiaChain.Vectors in
def main (args : List String) : IO UInt32 := do
  selfTest
  match args with
  | ["check", path] => checkHashChain path; return 0
  | [mode] =>
    match allCases with
    | .error e => IO.eprintln e; return 1
    | .ok cs =>
      if mode == "json" then IO.print (renderJson cs); return 0
      else if mode == "daml" then IO.print (renderDaml cs); return 0
      else IO.eprintln "usage: Vectors.lean json | daml | check FILE"; return 2
  | _ => IO.eprintln "usage: Vectors.lean json | daml | check FILE"; return 2
