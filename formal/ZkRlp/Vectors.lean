-- Not trusted, and not a verdict: the vector tool. It writes sidecar/vectors/rlp.json from the definitions in OstiaRlp/Defs.lean (`lake env lean --run
-- ZkRlp/Vectors.lean`), and formal/check.sh vectors requires the committed file to be what it prints. sidecar/tests/rlp_vectors.rs replays the file
-- through the code (`rlp::is_canonical`, `rlp::read`, `rlp::list`, `rlp::string`, `rlp::list_of`; the file has no row for the trie): an encoding the definitions accept must be
-- accepted, and read as the file says; an encoding they refuse (leading zeros, lengths not in their shortest form, truncated input, trailing bytes, lists too deep) must
-- be refused.
import OstiaRlp.Defs
open OstiaRlp

def hexDigit (n : Nat) : Char := if n < 10 then Char.ofNat (48 + n) else Char.ofNat (87 + n)
def hex (b : List Nat) : String := String.ofList (b.flatMap fun x => [hexDigit (x / 16), hexDigit (x % 16)])
def js (s : String) : String := "\"" ++ s ++ "\""

/-- A byte string of `n` bytes, `v` repeated. -/
def rep (n v : Nat) : List Nat := List.replicate n v
def str (b : List Nat) : Item := .str b

/-- The items the file writes the encoding of: strings at the lengths where the header changes, and lists of them, nested to the depth limit. -/
def nested : Nat → Item
  | 0 => .list []
  | d + 1 => .list [nested d]

def goodItems : List Item :=
  [str [], str [0], str [1], str [0x7f], str [0x80], str [0xff], str [1, 2], str (rep 54 7), str (rep 55 7), str (rep 56 7), str (rep 57 7), str (rep 255 1),
   str (rep 256 2), str (rep 300 3), str (rep 1000 4), str (rep 2000 5),
   .list [], .list [str []], .list [str [0x80]], .list [str (rep 54 1)], .list [str (rep 55 1)], .list [str (rep 56 1)], .list [str (rep 300 2), str [], str [5]],
   .list [.list [], .list [str [1, 2, 3]]], .list [.list [.list [str [0x7f]]], str (rep 60 0xaa)],
   .list ((List.range 20).map fun i => str [i]), .list ((List.range 60).map fun i => str [i, i]), .list ((List.range 200).map fun i => str [i % 128]),
   nested 1, nested 7, nested 8, nested 9, nested 10]

/-- What `rlp::read` and `rlp::list` give for an encoding: for a list, the encodings of its items. -/
def childrenOf : Item → List (List Nat)
  | .str _ => []
  | .list xs => xs.map enc

/-- Encodings the definitions refuse, each with the reason. -/
def refusedCases : List (String × List Nat) :=
  [("a string of length 1 with a string header", [0x81, 0x05]), ("a string of length 1 with a string header, byte 0x7f", [0x81, 0x7f]),
   ("long form for a length under 56", [0xb8, 0x05, 1, 2, 3, 4, 5]), ("long form for 55", [0xb8, 55] ++ rep 55 1), ("long form for 1", [0xb8, 0x01, 9]),
   ("two length bytes for a length under 256", [0xb9, 0x00, 0x38] ++ rep 56 1), ("leading zero in a length of 300", [0xb9, 0x00, 0x01, 0x2c] ++ rep 300 1),
   ("a length with leading zeros", [0xba, 0x00, 0x00, 0x38] ++ rep 56 1), ("list: long form for a short length", [0xf8, 0x05, 0x81, 0x01, 0x02, 0x03, 0x04]),
   ("list: leading zero", [0xf9, 0x00, 0x38] ++ rep 56 0x80), ("list: long form for 55", [0xf8, 55] ++ rep 55 0x80), ("empty input", []),
   ("a string cut short", [0x83, 1, 2]), ("a list cut short", [0xc3, 0x01, 0x02]), ("a long length cut short", [0xb9, 0x01]), ("a long length with no length bytes", [0xb8]),
   ("a long string cut short", [0xb8, 0x38] ++ rep 55 1), ("a list whose item overruns it", [0xc2, 0x83, 0x01]), ("an item after the item", [0x01, 0x02]),
   ("trailing byte after a string", [0x82, 0x01, 0x02, 0x03]), ("trailing byte after a list", [0xc1, 0x01, 0x02]), ("a list holding a non-canonical item", [0xc2, 0x81, 0x05]),
   ("a list holding a truncated item", [0xc2, 0x81, 0x01, 0x05]), ("eight length bytes that no input holds", [0xbf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01]),
   ("eight length bytes, small length, leading zero", [0xbf, 0, 0, 0, 0, 0, 0, 0, 5, 1, 2, 3, 4, 5]), ("lists nested one past the limit", (enc (nested 10)))]

/-- The truncations of an encoding: each proper prefix of a short one, and the prefixes at the places where a header ends or is cut, the middle and the last byte of a long one. -/
def truncations (b : List Nat) : List (List Nat) :=
  if b.length ≤ 70 then (List.range b.length).map fun k => b.take k
  else [0, 1, 2, 3, 4, 5, 9, 10, b.length / 2, b.length - 1].map fun k => b.take k

def canon (b : List Nat) : Bool := match dec b with | some x => depthOk 8 x | none => false

def isListItem : Item → Bool
  | .str _ => false
  | .list _ => true

def goodJson (x : Item) : String :=
  "{\"hex\":" ++ js (hex (enc x)) ++ ",\"list\":" ++ (if isListItem x then "true" else "false") ++ ",\"children\":[" ++ ",".intercalate ((childrenOf x).map fun c => js (hex c)) ++
    "],\"canonical\":" ++ (if canon (enc x) then "true" else "false") ++ "}"

def main : IO Unit := do
  let good := goodItems.map goodJson
  let refused := refusedCases.map fun (why, b) => "{\"why\":" ++ js why ++ ",\"hex\":" ++ js (hex b) ++ ",\"canonical\":" ++ (if canon b then "true" else "false") ++ "}"
  let cut := goodItems.flatMap fun x => (truncations (enc x)).map fun b => "{\"why\":\"truncated\",\"hex\":" ++ js (hex b) ++ ",\"canonical\":" ++ (if canon b then "true" else "false") ++ "}"
  IO.println ("{\"encodings\":[" ++ ",\n".intercalate good ++ "],\n\"refused\":[" ++ ",\n".intercalate (refused ++ cut) ++ "]}")
