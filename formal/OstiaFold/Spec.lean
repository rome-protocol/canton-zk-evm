-- TRUSTED. What the fold's slots, accumulator, public values and checks must be, written to be read (fold/SPEC.md sections 2 to 9), and the circuit's two
-- templates (fold/circuits/normalize.circom and aggregate.circom) transcribed into Lean. Values are natural numbers, so nothing here can overflow; a run of
-- elements is a `List Nat`. The hash is a parameter, as it is in the code: `Hash`, a function from a run of elements to four.
module
public import OstiaFold.Funs
@[expose] public section
open Aeneas Aeneas.Std

namespace zk_fold_acc.Spec

/-- The Goldilocks prime, 2^64 - 2^32 + 1. -/
def P : Nat := 18446744069414584321

/-- The canonical element of a value: the value in the field. -/
def canon (x : Nat) : Nat := x % P

/-- A hash of the fold's family as the spec takes it: four elements for any run of elements. -/
structure Hash where
  f : List Nat → List Nat
  four : ∀ x, (f x).length = 4

/-- The family `inst`, on the value `fam`, computes `H`: for every input it returns, and the four words it returns are `H` of the input. This is a
    statement about the family (it returns, and it is a function of its input), not about collisions. -/
def Computes {F : Type} (inst : zk_fold_acc.Family F) (fam : F) (H : Hash) : Prop :=
  ∀ s : Slice Std.U64, ∃ w : Array Std.U64 4#usize, inst.linear_hash fam s = Result.ok w ∧ w.val.map (·.val) = H.f (s.val.map (·.val))

/-- The values of a run of words, outputs or other elements. -/
def nums {n : Std.Usize} (a : Array Std.U64 n) : List Nat := a.val.map (·.val)

/-- The bytes of a block hash. -/
def hashBytes (h : Array Std.U8 32#usize) : List Nat := h.val.map (·.val)

/-- The bytes of each hash of a window. -/
def windowBytes (hs : Slice (Array Std.U8 32#usize)) : List (List Nat) := hs.val.map hashBytes

/-! ## A leaf's slots (SPEC.md section 3) -/

/-- The 256 bytes a block proof commits: the byte 0x20, the 32 bytes of the hash, and zeros. -/
def leafBytes (h : List Nat) : List Nat := 0x20 :: (h ++ List.replicate 223 0)

/-- The little-endian word of the four bytes from `i`. -/
def le4 (bs : List Nat) (i : Nat) : Nat :=
  bs.getD i 0 + 256 * bs.getD (i + 1) 0 + 65536 * bs.getD (i + 2) 0 + 16777216 * bs.getD (i + 3) 0

/-- The 64 slots of the leaf of the block with hash `h`: `0x20 ‖ h ‖ zeros`, four bytes to a slot, little-endian. -/
def slots (h : List Nat) : List Nat := (List.range 64).map fun k => le4 (leafBytes h) (4 * k)

/-! ## The accumulator (SPEC.md section 6) -/

/-- The accumulator before the first leaf. -/
def acc0 : List Nat := [0, 0, 0, 0]

/-- The elements one step hashes: the accumulator and the slots, 68 elements, each as its canonical element. -/
def stepInput (acc sl : List Nat) : List Nat := (acc ++ sl).map canon

/-- One step: `H(acc ‖ slots)`. -/
def step (H : Hash) (acc sl : List Nat) : List Nat := H.f (stepInput acc sl)

/-- The accumulator of a window of block hashes: `acc_i = H(acc_(i-1) ‖ s(h_i))` from `acc_0 = ACC_0`. -/
def acc (H : Hash) (hs : List (List Nat)) : List Nat := hs.foldl (fun a h => step H a (slots h)) acc0

/-- The inputs the steps of a window hash, in order, from the accumulator `a`. -/
def inputsFrom (H : Hash) : List (List Nat) → List Nat → List (List Nat)
  | [], _ => []
  | h :: t, a => stepInput a (slots h) :: inputsFrom H t (step H a (slots h))

/-- The inputs the steps of a window hash, in order. -/
def stepInputs (H : Hash) (hs : List (List Nat)) : List (List Nat) := inputsFrom H hs acc0

/-- No two different inputs of `A` and `B` have the same hash in the field. This is the collision resistance the accumulator's binding rests on, stated about the
    inputs the two windows actually hash (a hash with 256-bit outputs has collisions among all inputs, so no statement about all inputs could be true of it). -/
def NoCollision (H : Hash) (A B : List (List Nat)) : Prop := ∀ x ∈ A, ∀ y ∈ B, x ≠ y → (H.f x).map canon ≠ (H.f y).map canon

/-- No input of `A` hashes to the first accumulator in the field. -/
def NoZeroPreimage (H : Hash) (A : List (List Nat)) : Prop := ∀ x ∈ A, (H.f x).map canon ≠ acc0

/-! ## The outputs of a proof (SPEC.md section 7) -/

/-- The 64 outputs with these values and zeros after them: `accIn` 0 to 3, `accOut` 4 to 7, `count` 8, `programVK` 9 to 12, `rootC` 13 to 16, zeros 17 to 63. -/
def outputs (accIn accOut : List Nat) (count : Nat) (vk root : List Nat) : List Nat :=
  accIn ++ accOut ++ [count] ++ vk ++ root ++ List.replicate 47 0

/-- The outputs of a fold of the window `hs`: none below two blocks, which no fold proves. -/
def windowOutputs (H : Hash) (hs : List (List Nat)) (vk root : List Nat) : Option (List Nat) :=
  if 2 ≤ hs.length then some (outputs acc0 (acc H hs) hs.length vk root) else none

/-- `NormalizePublics`: a leaf with these public slots, given the accumulator before it, as a window of one. -/
def normalize (H : Hash) (publics accIn vk root : List Nat) : List Nat :=
  outputs (accIn.map canon) (step H (accIn.map canon) publics) 1 vk root

/-! ## What a verifier checks (SPEC.md section 9) -/

/-- The four elements of the outputs from `i`. -/
def seg (o : List Nat) (i : Nat) : List Nat := (List.range 4).map fun k => o.getD (i + k) 0

/-- The outputs equal, in the field, the fold of exactly this window under these keys: at least two blocks; every output after the layout is zero; the program key and the
    root are the keys given; the count is the number of blocks (below `p`); the first accumulator is `ACC_0`; the last is the window's accumulator. -/
def Accepts (H : Hash) (o : List Nat) (hs : List (List Nat)) (vk root : List Nat) : Prop :=
  2 ≤ hs.length ∧ (∀ x ∈ o.drop 17, canon x = 0) ∧ (seg o 9).map canon = vk.map canon ∧ (seg o 13).map canon = root.map canon ∧
    canon (o.getD 8 0) = hs.length ∧ (seg o 0).map canon = acc0 ∧ (seg o 4).map canon = (acc H hs).map canon

/-- The six checks, in order, with the refusal of the first that fails. -/
def checkWindow (H : Hash) (o : List Nat) (hs : List (List Nat)) (vk root : List Nat) :
    core.result.Result Unit zk_fold_acc.Refusal :=
  if hs.length < 2 then .Err .TooFewLeaves
  else if ¬ (∀ x ∈ o.drop 17, canon x = 0) then .Err .OutsideLayout
  else if (seg o 9).map canon ≠ vk.map canon ∨ (seg o 13).map canon ≠ root.map canon then .Err .OtherKeys
  else if canon (o.getD 8 0) ≠ hs.length then .Err .OtherCount
  else if (seg o 0).map canon ≠ acc0 then .Err .NotFromStart
  else if (seg o 4).map canon ≠ (acc H hs).map canon then .Err .OtherBlocks
  else .Ok ()

/-! ## What `AggregatePublics` makes of two proofs (SPEC.md section 8) -/

/-- `b` starts where `a` ends, and the two have the same program key and root, in the field. -/
def Joins (a b : List Nat) : Prop :=
  (seg a 4).map canon = (seg b 0).map canon ∧ (seg a 9).map canon = (seg b 9).map canon ∧ (seg a 13).map canon = (seg b 13).map canon

/-- `a` then `b` as one: it starts where `a` starts, ends where `b` ends, counts the leaves of both (in the field) and has `a`'s keys; or the refusal. -/
def aggregate (a b : List Nat) : core.result.Result (List Nat) zk_fold_acc.Refusal :=
  if (seg a 4).map canon ≠ (seg b 0).map canon then .Err .NotConsecutive
  else if (seg a 9).map canon ≠ (seg b 9).map canon ∨ (seg a 13).map canon ≠ (seg b 13).map canon then .Err .OtherKeys
  else .Ok (outputs ((seg a 0).map canon) ((seg b 4).map canon) ((canon (a.getD 8 0) + canon (b.getD 8 0)) % P)
    ((seg a 9).map canon) ((seg a 13).map canon))

/-- The code's `Result<Outputs, Refusal>` with the outputs as natural numbers. -/
def mapNums : core.result.Result (Array Std.U64 64#usize) zk_fold_acc.Refusal → core.result.Result (List Nat) zk_fold_acc.Refusal
  | .Ok o => .Ok (nums o)
  | .Err e => .Err e

/-! ## The circuit's two templates, as written in circom

Field elements are the canonical values below `p`. The recurser's inputs of a template are 64 public slots and four free inputs. -/

namespace Circom

/-- `PROGRAM_VK` of `NormalizePublics` (fold/circuits/normalize.circom), four elements. -/
def programVk : List Nat := [370857447299442985, 8242914788735805591, 17048545573118486147, 18343014878869722409]

/-- `ROOT_C` of `NormalizePublics`, four elements. -/
def rootC : List Nat := [17146226293136250724, 16833344589786796689, 10321050178608571017, 2095991909911874349]

/-- `NormalizePublics`: `H` over the 68 elements `free_inputs ‖ publics` (`LinearHash(68, 2, 1)`, the four inputs first), then the outputs
    `recurser_publics`: `free_inputs`, the four of `h.out`, 1, `PROGRAM_VK`, `ROOT_C`, and zeros. -/
def normalizePublics (H : Hash) (publics free : List Nat) : List Nat :=
  free ++ H.f (free ++ publics) ++ [1] ++ programVk ++ rootC ++ List.replicate 47 0

/-- `AggregatePublics`: the constraints `a_publics[4 + i] === b_publics[i]`, `a_publics[9 + i] === b_publics[9 + i]` and `a_publics[13 + i] === b_publics[13 + i]` for
    `i` below 4 (none: no witness satisfies them), then the 17 `aggregated_publics`: `a_publics[i]`, `b_publics[4 + i]`, `a_publics[8] + b_publics[8]` in the field,
    `a_publics[9 + i]`, `a_publics[13 + i]`. -/
def aggregatePublics (a b : List Nat) : Option (List Nat) :=
  if (∀ i, i < 4 → a.getD (4 + i) 0 = b.getD i 0 ∧ a.getD (9 + i) 0 = b.getD (9 + i) 0 ∧ a.getD (13 + i) 0 = b.getD (13 + i) 0) then
    some ((List.range 4).map (fun i => a.getD i 0) ++ (List.range 4).map (fun i => b.getD (4 + i) 0) ++ [(a.getD 8 0 + b.getD 8 0) % P] ++
      (List.range 4).map (fun i => a.getD (9 + i) 0) ++ (List.range 4).map (fun i => a.getD (13 + i) 0))
  else none

end Circom

end zk_fold_acc.Spec
