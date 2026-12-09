-- Not pinned: the vector tool. It writes fold/vectors/acc-lean.json from the Lean spec (Spec.lean) and from the transcription of the circuit's two templates (Spec.Circom),
-- with a BLAKE3 of its own, written here from the BLAKE3 specification and checked against the hash of the empty text; fold/tests/lean_vectors.rs replays the file against the
-- code in use, over ZisK's BLAKE3. Nothing in the file is taken from the Rust. formal/check.sh vectors writes it again and requires the committed file.
import OstiaFold.Spec
open Aeneas Aeneas.Std
open zk_fold_acc

namespace Vectors

/-! ## BLAKE3 for a text of up to 1024 bytes (one chunk, the root) -/

namespace Blake3

def iv : Array UInt32 := #[0x6A09E667, 0xBB67AE85, 0x3C6EF372, 0xA54FF53A, 0x510E527F, 0x9B05688C, 0x1F83D9AB, 0x5BE0CD19]
def perm : Array Nat := #[2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8]

def rotr (x : UInt32) (n : UInt32) : UInt32 := (x >>> n) ||| (x <<< (32 - n))

def g (s : Array UInt32) (a b c d : Nat) (mx my : UInt32) : Array UInt32 :=
  let s := s.set! a (s[a]! + s[b]! + mx)
  let s := s.set! d (rotr (s[d]! ^^^ s[a]!) 16)
  let s := s.set! c (s[c]! + s[d]!)
  let s := s.set! b (rotr (s[b]! ^^^ s[c]!) 12)
  let s := s.set! a (s[a]! + s[b]! + my)
  let s := s.set! d (rotr (s[d]! ^^^ s[a]!) 8)
  let s := s.set! c (s[c]! + s[d]!)
  s.set! b (rotr (s[b]! ^^^ s[c]!) 7)

def round (s m : Array UInt32) : Array UInt32 :=
  let s := g s 0 4 8 12 m[0]! m[1]!
  let s := g s 1 5 9 13 m[2]! m[3]!
  let s := g s 2 6 10 14 m[4]! m[5]!
  let s := g s 3 7 11 15 m[6]! m[7]!
  let s := g s 0 5 10 15 m[8]! m[9]!
  let s := g s 1 6 11 12 m[10]! m[11]!
  let s := g s 2 7 8 13 m[12]! m[13]!
  g s 3 4 9 14 m[14]! m[15]!

def permute (m : Array UInt32) : Array UInt32 := perm.map fun i => m[i]!

/-- The compression function, the chunk counter 0: the eight words of the next chaining value. -/
def compress (cv block : Array UInt32) (len flags : UInt32) : Array UInt32 :=
  let s0 : Array UInt32 := #[cv[0]!, cv[1]!, cv[2]!, cv[3]!, cv[4]!, cv[5]!, cv[6]!, cv[7]!, iv[0]!, iv[1]!, iv[2]!, iv[3]!, 0, 0, len, flags]
  let p := (List.range 7).foldl (fun (p : Array UInt32 × Array UInt32) _ => (round p.1 p.2, permute p.2)) (s0, block)
  (Array.range 8).map fun i => p.1[i]! ^^^ p.1[i + 8]!

def words16 (bs : List Nat) : Array UInt32 :=
  (Array.range 16).map fun i =>
    (bs.getD (4 * i) 0).toUInt32 ||| ((bs.getD (4 * i + 1) 0).toUInt32 <<< 8) |||
      ((bs.getD (4 * i + 2) 0).toUInt32 <<< 16) ||| ((bs.getD (4 * i + 3) 0).toUInt32 <<< 24)

/-- The 32 bytes of BLAKE3 of a text of up to 1024 bytes. -/
def hash (msg : List Nat) : List Nat :=
  let n := msg.length
  let nb := if n = 0 then 1 else (n + 63) / 64
  let cv := (List.range nb).foldl (fun (cv : Array UInt32) i =>
      let blk := (msg.drop (64 * i)).take 64
      let flags : UInt32 := (if i = 0 then 1 else 0) ||| (if i + 1 = nb then 10 else 0)
      compress cv (words16 blk) blk.length.toUInt32 flags) iv
  (cv.toList.map fun w => [w.toNat % 256, (w.toNat / 256) % 256, (w.toNat / 65536) % 256, w.toNat / 16777216]).flatten

end Blake3

/-- The fold's hash (SPEC.md section 5): each element's canonical value as 8 little-endian bytes, BLAKE3-256, the digest as four little-endian words, each below `p` by one subtraction. -/
def blake3H (x : List Nat) : List Nat :=
  let bytes := x.flatMap fun e => (List.range 8).map fun i => (e % Spec.P) / 256 ^ i % 256
  let d := Blake3.hash bytes
  (List.range 4).map fun i =>
    let w := (List.range 8).foldl (fun a j => a + d.getD (8 * i + j) 0 * 256 ^ j) 0
    if w ≥ Spec.P then w - Spec.P else w

def H : Spec.Hash := ⟨blake3H, by intro x; simp [blake3H]⟩

/-! ## The inputs -/

def hexDigit (c : Char) : Nat := if c.isDigit then c.toNat - 48 else c.toNat - 87

def ofHex (s : String) : List Nat :=
  let cs := s.toList.toArray
  (List.range (cs.size / 2)).map fun i => hexDigit cs[2 * i]! * 16 + hexDigit cs[2 * i + 1]!

def toHex (l : List Nat) : String :=
  String.ofList (l.flatMap fun b => [Nat.digitChar (b / 16), Nat.digitChar (b % 16)])

/-- The test leaves of fold/SPEC.md section 12: SHA-256 of the text `ostia-fold-acc-v1 leaf <i>`, as hexadecimal text (the tool has no SHA-256). -/
def testLeafHex : List String :=
  ["b8fd9313bf3bc434703afaa9aafc38916105c5cfa97cb0e5a62d869f3facdca6", "a9683fa0efef1753a91021fdd4b48877fce700c8cf2d0874ef100d28df02f540",
   "f4f9af9b6b468d0956d99378dbb5dc818380182d3581b6ffff736cd3322e5eb6", "7598efba1679a016ba194e904d0e6b58987e896765448882cdba777929a3d568",
   "77dcc7b0242345a710ac7c3240f3df30a9ffea8acea42a473ba509d6fa19574a", "e1e548b6b9c9eeb85777e27d47b3f203f36bb5ca148e8e1d1c65975fffd8b1aa",
   "ca913c0379ed078532e295327583e2d387d32703ef382006ec7a301143d959f0", "ff478cba338e46d559c7d5f4833d604ac9599cbdc2375a7182f2199dfd15ef04"]

/-- Test leaf `i`, counted from 1. -/
def testLeaf (i : Nat) : List Nat := ofHex (testLeafHex.getD (i - 1) "")

def window (n : Nat) : List (List Nat) := (List.range n).map fun i => testLeaf (i + 1)

def zeros32 : List Nat := List.replicate 32 0
def ff32 : List Nat := List.replicate 32 255
def seq32 : List Nat := List.range 32
def seq32' : List Nat := (List.range 32).map (· + 1)

/-- The test program key of fold/SPEC.md section 12 and the root of the release's BLAKE3 final circuit. -/
def pvk : List Nat := [0xbf8e5f4fcec66811, 0x35bafb218cb0d12b, 0x065f89d51156129d, 0x891f7425c66ae338]
def root : List Nat := [0xedf3a1f810d95764, 0xe99c0db7affc5291, 0x8f3bbc7444f22289, 0x1d1675897a63cb2d]

def PP : Nat := Spec.P

/-- The accumulators `acc_0` to `acc_n` of a window. -/
def prefixes (hs : List (List Nat)) : List (List Nat) := (List.range (hs.length + 1)).map fun n => Spec.acc H (hs.take n)

/-! ## The file -/

def q (s : String) : String := "\"" ++ s ++ "\""
def nl (l : List Nat) : String := "[" ++ ",".intercalate (l.map fun x => q (toString x)) ++ "]"
def hl (l : List (List Nat)) : String := "[" ++ ",".intercalate (l.map fun h => q (toHex h)) ++ "]"
def obj (fields : List (String × String)) : String := "{" ++ ",".intercalate (fields.map fun (k, v) => q k ++ ":" ++ v) ++ "}"
def block (nm : String) (cases : List String) : String := q nm ++ ":[\n" ++ ",\n".intercalate cases ++ "\n]"

def refusalName : zk_fold_acc.Refusal → String
  | .TooFewLeaves => "TooFewLeaves" | .NotConsecutive => "NotConsecutive" | .OtherKeys => "OtherKeys" | .OtherCount => "OtherCount"
  | .NotFromStart => "NotFromStart" | .OtherBlocks => "OtherBlocks" | .OutsideLayout => "OutsideLayout"

def failIf (b : Bool) (msg : String) : IO Unit := if b then throw (IO.userError msg) else pure ()

/-- Every number below `p`: the circuit's values are field elements, and the transcription of the templates is of those. -/
def canonicalAll (l : List Nat) : Bool := l.all (· < PP)

def leafSlotCases : List String :=
  [zeros32, ff32, seq32, seq32', testLeaf 1, testLeaf 2, testLeaf 3].map fun h => obj [("hash", q (toHex h)), ("slots", nl (Spec.slots h))]

def window1 : List (List Nat) := [zeros32, ff32, seq32]

/-- The 13 inputs of fold/tests/circuit.rs, which fold/tests/circuit_check.sh runs through the circuit's hash: every step of two windows, a fold's outputs, and elements near `p`. -/
def circuitInputs : List (List Nat × List Nat) :=
  let steps (hs : List (List Nat)) := (List.range hs.length).map fun i => ((prefixes hs).getD i [], Spec.slots (hs.getD i []))
  let keys := [PP - 1, PP - 2, 1, 0]
  let fold := (Spec.windowOutputs H (window 5) keys keys).getD []
  steps window1 ++ steps (window 8) ++ [([PP - 1, PP - 1, PP - 1, PP - 1], fold), ([1, 2, 3, 4], (List.range 64).map fun i => PP - 1 - i)]

def circuitCases : List String :=
  circuitInputs.map fun (a, s) => obj [("acc", nl a), ("slots", nl s), ("out", nl (Spec.step H a s))]

def windowCases : List String :=
  [window 2, window 3, window 8, [zeros32, ff32, seq32, seq32'], window 1, []].map fun hs =>
    obj [("hashes", hl hs), ("accs", "[" ++ ",".intercalate ((prefixes hs).map nl) ++ "]"), ("program_vk", nl pvk), ("root_c", nl root),
      ("outputs", match Spec.windowOutputs H hs pvk root with | some o => nl o | none => "null")]

/-- The leaf `i` (from 0) of a window, as `NormalizePublics` of the circuit makes it. -/
def leafOut (hs : List (List Nat)) (i : Nat) : List Nat :=
  Spec.normalize H (Spec.slots (hs.getD i [])) ((prefixes hs).getD i []) Spec.Circom.programVk Spec.Circom.rootC

def normalizeCases : IO (List String) := do
  let mut out : List String := []
  for (a, s) in circuitInputs ++ [([PP, PP + 1, 18446744073709551615, 7], Spec.slots seq32)] do
    let o := Spec.normalize H s a Spec.Circom.programVk Spec.Circom.rootC
    if canonicalAll a && canonicalAll s then
      failIf (Spec.Circom.normalizePublics H s a != o) "the transcription of NormalizePublics differs from the spec"
    out := out ++ [obj [("publics", nl s), ("free", nl a), ("program_vk", nl Spec.Circom.programVk), ("root_c", nl Spec.Circom.rootC), ("out", nl o)]]
  return out

def withWord (o : List Nat) (i v : Nat) : List Nat := (o.take i) ++ [v] ++ o.drop (i + 1)

def aggregateCase (a b : List Nat) : IO String := do
  let r := Spec.aggregate a b
  if canonicalAll a && canonicalAll b then
    match r, Spec.Circom.aggregatePublics a b with
    | .Ok o, some o' => failIf (o != o' ++ List.replicate 47 0) "the transcription of AggregatePublics differs from the spec"
    | .Err _, none => pure ()
    | _, _ => throw (IO.userError "the transcription of AggregatePublics and the spec disagree on a refusal")
  match r with
  | .Ok o => return obj [("a", nl a), ("b", nl b), ("result", q "ok"), ("out", nl o)]
  | .Err e => return obj [("a", nl a), ("b", nl b), ("result", q (refusalName e))]

def aggregateCases : IO (List String) := do
  let w := window 5
  let l (i : Nat) := leafOut w i
  let ok (r : core.result.Result (List Nat) zk_fold_acc.Refusal) : List Nat := match r with | .Ok o => o | .Err _ => []
  let f12 := ok (Spec.aggregate (l 0) (l 1))
  let f123 := ok (Spec.aggregate f12 (l 2))
  let f34 := ok (Spec.aggregate (l 2) (l 3))
  let f1234 := ok (Spec.aggregate f12 f34)
  let small := Spec.outputs [0, 0, 0, 0] [1, 2, 3, 4] 1 Spec.Circom.programVk Spec.Circom.rootC
  let shifted := Spec.outputs [1 + PP, 2, 3 + PP, 4] [5, 6, 7, 8] 1 Spec.Circom.programVk Spec.Circom.rootC
  let pairs : List (List Nat × List Nat) :=
    [(l 0, l 1), (f12, l 2), (f123, l 3), (f12, f34), (f1234, l 4), (l 1, l 2),
     -- not consecutive
     (l 0, l 2), (l 1, l 0), (f12, f12), (l 0, l 0),
     -- other keys, in each of the words
     (l 0, withWord (l 1) 9 1), (l 0, withWord (l 1) 12 5), (l 0, withWord (l 1) 13 0), (l 0, withWord (l 1) 16 7),
     -- the same in the field, not as written (a word and the word plus p), and a count that wraps
     (small, shifted), (small, withWord shifted 2 3), (small, withWord shifted 1 3), (withWord shifted 5 (PP + 6), Spec.outputs [5, 6, 7, 8] [9, 9, 9, 9] 1 Spec.Circom.programVk Spec.Circom.rootC),
     (withWord (l 0) 8 (PP - 1), withWord (l 1) 8 2), (withWord (l 0) 8 (PP + 3), withWord (l 1) 8 (PP - 1))]
  let mut out : List String := []
  for (a, b) in pairs do
    out := out ++ [← aggregateCase a b]
  return out

instance (H : Spec.Hash) (o : List Nat) (hs : List (List Nat)) (vk rt : List Nat) : Decidable (Spec.Accepts H o hs vk rt) := by
  unfold Spec.Accepts; infer_instance

def checkCase (nm : String) (o : List Nat) (hs : List (List Nat)) (vk rt : List Nat) : IO String := do
  let r := Spec.checkWindow H o hs vk rt
  let accepted := (match r with | .Ok _ => true | .Err _ => false)
  failIf (decide (Spec.Accepts H o hs vk rt) != accepted) s!"{nm}: Accepts and checkWindow disagree"
  let res := match r with | .Ok _ => "Ok" | .Err e => refusalName e
  return obj [("name", q nm), ("outputs", nl o), ("hashes", hl hs), ("program_vk", nl vk), ("root_c", nl rt), ("result", q res)]

def checkCases : IO (List String) := do
  let w := window 4
  let o := (Spec.windowOutputs H w pvk root).getD []
  let mut out : List String := []
  let add (nm : String) (o : List Nat) (hs : List (List Nat)) (vk rt : List Nat) : IO String := checkCase nm o hs vk rt
  out := out ++ [← add "the fold of the window" o w pvk root]
  out := out ++ [← add "accIn is not ACC_0" (withWord o 0 1) w pvk root]
  out := out ++ [← add "accIn is P, the same in the field" (withWord o 0 PP) w pvk root]
  out := out ++ [← add "accOut changed" (withWord o 6 ((o.getD 6 0) + 1)) w pvk root]
  out := out ++ [← add "count one more" (withWord o 8 5) w pvk root]
  out := out ++ [← add "count plus P, the same in the field" (withWord o 8 (4 + PP)) w pvk root]
  out := out ++ [← add "count 0" (withWord o 8 0) w pvk root]
  out := out ++ [← add "program key changed" (withWord o 11 ((o.getD 11 0) + 1)) w pvk root]
  out := out ++ [← add "root changed" (withWord o 14 0) w pvk root]
  out := out ++ [← add "a value after the layout" (withWord o 17 1) w pvk root]
  out := out ++ [← add "the last value after the layout" (withWord o 63 1) w pvk root]
  out := out ++ [← add "the last value after the layout is P, zero in the field" (withWord o 63 PP) w pvk root]
  out := out ++ [← add "the window's last block dropped" o (w.take 3) pvk root]
  out := out ++ [← add "the window's first block dropped" o (w.drop 1) pvk root]
  out := out ++ [← add "two blocks swapped" o [w.getD 1 [], w.getD 0 [], w.getD 2 [], w.getD 3 []] pvk root]
  out := out ++ [← add "one block" o (w.take 1) pvk root]
  out := out ++ [← add "no block" o [] pvk root]
  out := out ++ [← add "other keys asked for" o w (withWord pvk 0 1) root]
  out := out ++ [← add "other root asked for" o w pvk (withWord root 3 0)]
  out := out ++ [← add "the slots of a leaf" (Spec.slots (w.getD 0 [])) w pvk root]
  out := out ++ [← add "the slots of a leaf with zero keys" (Spec.slots seq32) w [0, 0, 0, 0] [0, 0, 0, 0]]
  let w2 := window 2
  out := out ++ [← add "two blocks" ((Spec.windowOutputs H w2 pvk root).getD []) w2 pvk root]
  return out

def render : IO String := do
  let n ← normalizeCases
  let a ← aggregateCases
  let c ← checkCases
  return "{\n" ++ q "family" ++ ":" ++ q "blake3" ++ ",\n" ++
    block "leaf_slots" leafSlotCases ++ ",\n" ++ block "circuit_steps" circuitCases ++ ",\n" ++ block "windows" windowCases ++ ",\n" ++
    block "normalize" n ++ ",\n" ++ block "aggregate" a ++ ",\n" ++ block "check_window" c ++ "\n}\n"

end Vectors

def main : IO Unit := do
  -- BLAKE3 of the empty text, which the BLAKE3 test vectors give.
  Vectors.failIf (Vectors.toHex (Vectors.Blake3.hash []) != "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262") "BLAKE3 of the empty text is wrong"
  IO.print (← Vectors.render)
