-- The vector tool, run with `lake env lean --run OstiaMldsa/Vectors.lean <command>`:
--   check <mldsa.json>   checks every entry of the crate's vector file against Spec.lean (gas, answer shape, short inputs)
--   edges                prints the edge vectors (guest/mldsa/vectors/mldsa-edges.json), computed from Spec.lean
-- Every expected value comes from the definitions in Spec.lean, the ones the theorems in Proofs.lean are about.
import OstiaMldsa.Spec
open Aeneas Aeneas.Std Lean

namespace ostia_mldsa.Vectors
open Spec

def u64 (n : Nat) : Std.U64 := ⟨BitVec.ofNat 64 n⟩

/-- `b87 = none`: settings with no ML-DSA-87 (0x14 is not served). `some b`: the level with base gas `b`
    (its time is not read by `run`, `gas` or `Spec`). -/
def settings (b44 b65 pw : Nat) (b87 : Option Nat) : Settings :=
  ⟨u64 0, u64 b44, u64 b65, u64 pw, b87.map fun b => ⟨u64 0, u64 b⟩⟩

/-- The live chain values with and without ML-DSA-87, all zero, and values next to `u64::MAX`. -/
def settingsList : List Settings :=
  [settings 39168 65720 42 (some 112000), settings 39168 65720 42 none, settings 0 0 0 (some 0),
    settings (2 ^ 64 - 6) 1 (2 ^ 64 - 1) (some (2 ^ 64 - 6))]

def addrs : List Nat := [0x00, 0x11, 0x12, 0x13, 0x14, 0x15, 0xff]

def hex2 (n : Nat) : String :=
  let d := "0123456789abcdef".toList
  String.ofList [d[n / 16 % 16]!, d[n % 16]!]

def addrStr (a : Nat) : String := "0x" ++ hex2 a

def wordHex (b : Nat) : String := String.join (List.replicate 31 "00") ++ hex2 b

def base87Json (s : Settings) : String :=
  match s.l87 with
  | some l => s!"\"{l.base87.val}\""
  | none => "null"

def settingsJson (s : Settings) : String :=
  s!"\{\"base44\": \"{s.base44.val}\", \"base65\": \"{s.base65.val}\", \"base87\": {base87Json s}, \"perWord\": \"{s.per_word.val}\"}"

def fixedOf (a : Nat) : Nat := if Known a then fixedLen a else 0

/-- Input lengths for the gas rows: around zero, around the fixed part, around a word, and up to `u64::MAX`. -/
def gasLens (a : Nat) : List Nat :=
  let f := fixedOf a
  [0, 1, 31, 32, 33, f - 1, f, f + 1, f + 31, f + 32, f + 33, f + 1024, f + 102400,
    2 ^ 32 - 1, 2 ^ 32, 2 ^ 63, 2 ^ 64 - 1]

def gasRows : List String := Id.run do
  let mut out := []
  for s in settingsList do
    for a in addrs do
      for n in (gasLens a).eraseDups do
        out := out ++ [s!"    \{\"addr\": \"{addrStr a}\", \"settings\": {settingsJson s}, \"len\": \"{n}\", \"gas\": \"{Spec.gas a s n}\"}"]
  return out

/-- The result `Spec.Run` requires when it does not depend on ML-DSA.Verify: an unknown address, a gas limit below
    the gas, or an input shorter than the fixed part. At exactly the fixed length only the gas and the answer's shape
    are fixed ("output": "word0or1"). -/
def runRow (a : Nat) (s : Settings) (n gl : Nat) : String :=
  let g := Spec.gas a s n
  let res :=
    if ¬ Served a s then "\"result\": \"UnknownAddress\""
    else if gl < g then "\"result\": \"OutOfGas\""
    else if n < fixedLen a then s!"\"result\": \"ok\", \"gas\": \"{g}\", \"output\": \"{wordHex 0}\""
    else s!"\"result\": \"ok\", \"gas\": \"{g}\", \"output\": \"word0or1\""
  s!"    \{\"addr\": \"{addrStr a}\", \"settings\": {settingsJson s}, \"len\": \"{n}\", \"gasLimit\": \"{gl}\", {res}}"

def runRows : List String := Id.run do
  let mut out := []
  for s in settingsList do
    for a in addrs do
      let f := fixedOf a
      for n in [0, 1, f - 1, f].eraseDups do
        let g := Spec.gas a s n
        for gl in ([g - 1, g, 2 ^ 64 - 1].filter (· < 2 ^ 64)).eraseDups do
          out := out ++ [runRow a s n gl]
  return out

def edges : String :=
  "{\n  \"source\": \"formal/OstiaMldsa/Spec.lean\",\n  \"gas\": [\n" ++ ",\n".intercalate gasRows ++
  "\n  ],\n  \"run\": [\n" ++ ",\n".intercalate runRows ++ "\n  ]\n}\n"

def getStr (j : Json) (k : String) : Except String String := j.getObjValAs? String k

/-- Checks one entry of vectors/mldsa.json against the spec. -/
def checkEntry (s : Settings) (j : Json) : Except String Unit := do
  let a ← getStr j "addr"
  let input ← getStr j "input"
  let output ← getStr j "output"
  let g ← j.getObjValAs? Nat "gas"
  let addr ← match a with
    | "0x12" => pure 0x12 | "0x13" => pure 0x13 | "0x14" => pure 0x14 | _ => throw s!"address {a}"
  unless input.length % 2 = 0 && input.all (fun c => c.isDigit || ('a' ≤ c && c ≤ 'f')) do throw "input is not hex"
  let n := input.length / 2
  unless g = Spec.gas addr s n do throw s!"gas {g}, spec {Spec.gas addr s n} (addr {a}, {n} bytes)"
  unless output = wordHex 0 || output = wordHex 1 do throw s!"output {output} is not word 0 or word 1"
  if n < fixedLen addr then
    unless output = wordHex 0 do throw s!"input of {n} bytes is shorter than the fixed part but the output is not word 0"

def check (path : String) : IO UInt32 := do
  let txt ← IO.FS.readFile path
  match (do
      let j ← Json.parse txt
      let st ← j.getObjVal? "settings"
      let b44 ← st.getObjValAs? Nat "base44"
      let b65 ← st.getObjValAs? Nat "base65"
      let b87 ← st.getObjValAs? Nat "base87"
      let pw ← st.getObjValAs? Nat "perWord"
      let vs ← j.getObjValAs? (Array Json) "vectors"
      let s := settings b44 b65 pw (some b87)
      for v in vs do checkEntry s v
      pure vs.size) with
  | .ok k => IO.println s!"{path}: {k} entries agree with the spec"; pure 0
  | .error e => IO.eprintln s!"{path}: {e}"; pure 1

end ostia_mldsa.Vectors

def main (args : List String) : IO UInt32 := do
  match args with
  | ["check", path] => ostia_mldsa.Vectors.check path
  | ["edges"] => IO.print ostia_mldsa.Vectors.edges; pure 0
  | _ => IO.eprintln "usage: check <mldsa.json> | edges"; pure 64
