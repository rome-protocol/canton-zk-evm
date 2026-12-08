-- The vector tool, run with `lake env lean --run OstiaSelect/Vectors.lean`: prints sidecar/vectors/select.json, which
-- sidecar/tests/select_vectors.rs replays. Every expected value is computed from the definitions in Spec.lean, the ones the
-- theorems in Proofs.lean are about: whether a key list is accepted (`Valid`), the place `pinned` takes, the verdict of
-- `rangeCheck`, the result of `selectFold`, and the answers of `leafGate` and `foldGate`.
import OstiaSelect.Spec
open Aeneas Aeneas.Std

namespace ostia_select.Vectors
open Spec

instance (ks : List select.Key) : Decidable (Valid ks) := by
  unfold Valid ReleaseOk UniqueOk RangesOk OverlapOk Ranged Mixed FoldOk
  infer_instance

/-! ## Keys. A 32-byte value is one byte repeated, so a key is a few small numbers. -/

def u64 (n : Nat) : Std.U64 := ⟨BitVec.ofNat 64 n⟩
def bytes32 (b : Nat) : Std.Array Std.U8 32#usize := Std.Array.repeat 32#usize ⟨BitVec.ofNat 8 b⟩
def maxU64 : Nat := 2 ^ 64 - 1

/-- A key: program key byte, root byte, release (0 is 1.3.1, 1 is 1.3.2, 2 is 1.4.0), kind (0 PLONK, 1 STARK, 2 fold with the
    fold root byte), first block and until block (none: no end). -/
structure KeyData where
  vk : Nat
  root : Nat
  release : Nat
  kind : Nat
  foldRoot : Nat
  first : Nat
  untilB : Option Nat

def KeyData.key (d : KeyData) : select.Key :=
  { program_vk := bytes32 d.vk, root_c := bytes32 d.root
    release := match d.release with | 0 => .V1_3_1 | 1 => .V1_3_2 | _ => .V1_4_0
    kind := match d.kind with | 0 => .Plonk | 1 => .Stark | _ => .Fold (bytes32 d.foldRoot)
    first_block := u64 d.first, until_block := d.untilB.map u64 }

def KeyData.json (d : KeyData) : String :=
  s!"[{d.vk}, {d.root}, {d.release}, {d.kind}, {d.foldRoot}, {d.first}, {(d.untilB.map (·.repr)).getD "null"}]"

def plonk (vk first : Nat) (untilB : Option Nat := none) (release : Nat := 0) : KeyData := ⟨vk, 1, release, 0, 0, first, untilB⟩
def stark (vk first : Nat) (untilB : Option Nat := none) (release : Nat := 2) : KeyData := ⟨vk, 1, release, 1, 0, first, untilB⟩
def fold (vk fr first : Nat) (untilB : Option Nat) : KeyData := ⟨vk, 1, 2, 2, fr, first, untilB⟩

def entry (title : String) (ks : List KeyData) : String × List KeyData := (title, ks)

/-- Hand-made lists: every rule of `Valid` broken once and kept once, the edges of the number line, the gap and the empty range
    that the rules allow, and the limits of 8 and 9 entries. -/
def named : List (String × List KeyData) := [
  entry "empty" [],
  entry "one plonk key, every block" [plonk 1 0],
  entry "two plonk keys, every block" [plonk 1 0, plonk 2 0],
  entry "plonk then stark at a switch" [plonk 1 0 (some 10), stark 2 10],
  entry "stark then plonk, other way round" [stark 2 10, plonk 1 0 (some 10)],
  entry "one stark key, every block" [stark 1 0],
  entry "stark with a fold inside" [stark 1 10, fold 1 1 20 (some 30)],
  entry "stark with two folds of two roots" [stark 1 10, fold 1 1 20 (some 30), fold 1 2 30 (some 40)],
  entry "fold outside the stark range" [stark 1 10 (some 20), fold 1 1 15 (some 30)],
  entry "fold with no stark key" [fold 1 1 20 (some 30)],
  entry "fold of another program key" [stark 1 10, fold 2 1 20 (some 30)],
  entry "two folds that overlap" [stark 1 10, fold 1 1 20 (some 30), fold 1 2 25 (some 40)],
  entry "fold without a range" [stark 1 10, fold 1 1 0 none],
  entry "plonk and stark overlap" [plonk 1 0 (some 10), stark 2 5],
  entry "plonk and stark, plonk without a range" [plonk 1 0, stark 2 10],
  entry "same program key and kind twice" [stark 1 0 (some 5), stark 1 5],
  entry "same program key as plonk and stark" [plonk 1 0 (some 10), stark 1 10],
  entry "stark under an old release" [stark 1 0 none 1],
  entry "a gap between the ranges" [plonk 1 0 (some 5), stark 2 10],
  entry "an empty range" [stark 1 0 (some 5), stark 2 7 (some 7), stark 3 9],
  entry "ranges next to each other at the top of the numbers" [stark 1 0 (some maxU64), stark 2 maxU64],
  entry "ranges that overlap at the top of the numbers" [stark 1 0 (some maxU64), stark 2 (maxU64 - 1)],
  entry "eight plonk keys, every block" ((List.range 8).map fun i => plonk (i + 1) 0),
  entry "nine plonk keys, every block" ((List.range 9).map fun i => plonk (i + 1) 0),
  entry "stark, then plonk and fold in order" [stark 1 10, plonk 2 0 (some 10), fold 1 1 10 (some 12)]
]

/-- Every ordered pair, and every pair with a third key, from a few keys that cover the rules. -/
def keyPool : List KeyData := [
  plonk 1 0, plonk 2 0, plonk 1 0 (some 10), stark 2 10, stark 1 0 (some 10), fold 1 1 2 (some 8), fold 1 2 2 (some 8),
  stark 1 0 none 1, stark 2 5 (some 20), fold 2 1 12 (some 30)
]

def pairs : List (String × List KeyData) :=
  keyPool.flatMap fun a => keyPool.map fun b => ("pair", [a, b])

def allLists : List (String × List KeyData) := named ++ pairs

def listJson (l : String × List KeyData) : String :=
  let ks := ", ".intercalate (l.2.map KeyData.json)
  s!"    \{\"name\": \"{l.1}\", \"valid\": {if decide (Valid (l.2.map KeyData.key)) then "true" else "false"}, \"keys\": [{ks}]}"

/-! ## Rows of numbers (the columns are named in the file) -/

def classes : List (Nat × select.Class) := [(0, .Plonk), (1, .Stark)]
def blocks : List Nat := [0, 4, 9, 10, 15, 20, 35, maxU64]

def optNat (o : Option Nat) : String := match o with | none => "-1" | some i => toString i

def verdictCode (v : select.RangeVerdict) : Nat := match v with | .Covered => 0 | .InOther => 1 | .NotValid => 2

def boolNat (b : Bool) : Nat := if b then 1 else 0

/-- Accept rows: for each hand-made list that is accepted, each class, the pins of each listed key (and some unknown ones) and each block: the
    place `pinned` takes, whether a key of each class covers the block, and the verdict of `rangeCheck` on the key taken. -/
def selectRows : List String := Id.run do
  let mut out := []
  for (l, li) in named.zipIdx do
    let ks := l.2.map KeyData.key
    if decide (Valid ks) then
      let pins := (l.2.map fun d => (d.vk, d.root)).eraseDups ++ [(9, 1), (1, 9)]
      for (cn, c) in classes do
        for (vk, root) in pins do
          for n in blocks do
            let p := Spec.pinned ks c (bytes32 vk).val (bytes32 root).val
            let rc := match p with
              | none => (-1 : Int)
              | some i =>
                match ks[i]? with
                | none => -1
                | some k => (verdictCode (Spec.rangeCheck ks k (if cn = 0 then .Stark else .Plonk) n) : Int)
            out := out ++ [s!"    [{li}, {cn}, {vk}, {root}, {n}, {optNat p}, {boolNat (Spec.coveredBy ks .Stark n)}, {boolNat (Spec.coveredBy ks .Plonk n)}, {rc}]"]
  return out

def foldCode (r : core.result.Result Nat select.FoldRefusal) : Int :=
  match r with | .Ok i => i | .Err .NoKey => -1 | .Err .CrossesSwitch => -2

/-- Fold rows: for each hand-made list that is accepted, the fold root and pins of each listed key (and some unknown ones) and windows of blocks:
    the place `selectFold` takes, -1 for no key and -2 for a window that crosses a switch. -/
def foldRows : List String := Id.run do
  let mut out := []
  for (l, li) in named.zipIdx do
    let ks := l.2.map KeyData.key
    if decide (Valid ks) then
      let pins := (l.2.map fun d => (d.foldRoot, d.vk, d.root)).eraseDups ++ [(9, 1, 1)]
      for (fr, vk, root) in pins do
        for (a, b) in [(0, 1), (4, 9), (10, 12), (20, 25), (20, 29), (20, 30), (25, 31), (30, 39), (30, 40), (35, 36), (maxU64 - 1, maxU64)] do
          let r := Spec.selectFold ks (bytes32 fr).val (bytes32 vk).val (bytes32 root).val a b
          out := out ++ [s!"    [{li}, {fr}, {vk}, {root}, {a}, {b}, {foldCode r}]"]
  return out

def gateCode (g : select.Gate) : Nat := match g with | .Go => 0 | .WrongKind => 1 | .NotVerified => 2

/-- Gate rows: compressed, right family, the first public value (-1 for none), and the answers of the two gates, with the leaf
    flag 1 (ZisK's `IS_VADCOP_FINAL_PROOF`). -/
def gateRows : List String := Id.run do
  let mut out := []
  for c in [false, true] do
    for f in [false, true] do
      for first in [none, some 0, some 1, some 2, some maxU64] do
        let fv : Option Std.U64 := first.map u64
        out := out ++ [s!"    [{boolNat c}, {boolNat f}, {optNat first}, {gateCode (Spec.leafGate c f fv 1)}, {gateCode (Spec.foldGate c f fv 1)}]"]
  return out

def file : String :=
  "{\n  \"source\": \"formal/OstiaSelect/Spec.lean\",\n" ++
  "  \"keyColumns\": [\"programVk byte\", \"root byte\", \"release (0 1.3.1, 1 1.3.2, 2 1.4.0)\", \"kind (0 plonk, 1 stark, 2 fold)\", \"fold root byte\", \"first block\", \"until block or null\"],\n" ++
  "  \"lists\": [\n" ++ ",\n".intercalate (allLists.map listJson) ++ "\n  ],\n" ++
  "  \"selectColumns\": [\"list\", \"class (0 plonk, 1 stark)\", \"vk byte\", \"root byte\", \"block\", \"place pinned takes or -1\", \"a stark key covers the block\", \"a plonk key covers the block\", \"range check of the key taken: 0 covered, 1 in the other class's range, 2 not valid; -1 no key\"],\n" ++
  "  \"select\": [\n" ++ ",\n".intercalate selectRows ++ "\n  ],\n" ++
  "  \"foldColumns\": [\"list\", \"fold root byte\", \"vk byte\", \"root byte\", \"first block\", \"last block\", \"place taken, -1 no key, -2 crosses a switch\"],\n" ++
  "  \"fold\": [\n" ++ ",\n".intercalate foldRows ++ "\n  ],\n" ++
  "  \"gateColumns\": [\"compressed\", \"family ok\", \"first public value or -1\", \"leaf gate (0 go, 1 wrong kind, 2 not verified)\", \"fold gate\"],\n" ++
  "  \"gates\": [\n" ++ ",\n".intercalate gateRows ++ "\n  ]\n}\n"

end ostia_select.Vectors

def main (_ : List String) : IO UInt32 := do
  IO.print ostia_select.Vectors.file
  pure 0
