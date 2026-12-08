-- TRUSTED. What the sidecar's choice of a key must be, written to be read. Block numbers and lengths are natural numbers, so
-- nothing here can overflow. A key list is a `List select.Key` (the slice's elements, in order).
module
public import OstiaSelect.Funs
@[expose] public section
open Aeneas Aeneas.Std

namespace ostia_select.Spec

/-! ## The keys -/

def isPlonk (k : select.Key) : Bool := match k.kind with | .Plonk => true | _ => false
def isStark (k : select.Key) : Bool := match k.kind with | .Stark => true | _ => false
def isFold (k : select.Key) : Bool := match k.kind with | .Fold _ => true | _ => false
/-- The leaf kinds: a block's proof, wrapped (PLONK) or a STARK. -/
def isLeaf (k : select.Key) : Bool := !isFold k
def isV140 (k : select.Key) : Bool := match k.release with | .V1_4_0 => true | _ => false

/-- The fold root of a fold key; nothing for the other kinds. -/
def foldRoot (k : select.Key) : List Std.U8 := match k.kind with | .Fold r => r.val | _ => []

/-- A key is of a class when its kind is (a fold key whatever its fold root). -/
def inClass (k : select.Key) (c : select.Class) : Bool :=
  match k.kind, c with
  | .Plonk, .Plonk => true
  | .Stark, .Stark => true
  | .Fold _, .Fold => true
  | _, _ => false

/-- Two keys of the same kind; a fold kind includes its fold root. -/
def sameKind (a b : select.Key) : Bool :=
  (isPlonk a && isPlonk b) || (isStark a && isStark b) ||
    (isFold a && isFold b && decide (foldRoot a = foldRoot b))

/-- The entry rule: two entries with the same program key and the same kind are one entry listed twice. -/
def sameEntry (a b : select.Key) : Bool := decide (a.program_vk.val = b.program_vk.val) && sameKind a b

/-- The key carries these pins: its program key and the root of the release's final circuit. -/
def carries (k : select.Key) (vk root : List Std.U8) : Bool :=
  decide (k.program_vk.val = vk) && decide (k.root_c.val = root)

/-! ## Ranges. A key is valid for the blocks `first_block <= n < until_block`; no `until_block` is no end. -/

def hasRange (k : select.Key) : Bool := decide (k.first_block.val ≠ 0) || k.until_block.isSome

def covers (k : select.Key) (n : Nat) : Bool :=
  decide (k.first_block.val ≤ n) && (match k.until_block with | none => true | some u => decide (n < u.val))

/-- The blocks from `f` on reach before the end `u`. -/
def beforeEnd (f : Nat) (u : Option Std.U64) : Bool := match u with | none => true | some e => decide (f < e.val)

/-- The ranges of two keys overlap: each starts before the other ends. -/
def overlap (a b : select.Key) : Bool := beforeEnd a.first_block.val b.until_block && beforeEnd b.first_block.val a.until_block

/-- The end `f` is no later than the end `s`. -/
def endsWithin (f s : Option Std.U64) : Bool :=
  match s with
  | none => true
  | some b => match f with | none => false | some a => decide (a.val ≤ b.val)

/-- The STARK key `s` holds the fold key `f`: the same program key and root, and the range of `f` inside the range of `s`. -/
def holds (s f : select.Key) : Bool :=
  isStark s && decide (s.program_vk.val = f.program_vk.val) && decide (s.root_c.val = f.root_c.val) &&
    decide (s.first_block.val ≤ f.first_block.val) && endsWithin f.until_block s.until_block

/-! ## Which key lists the sidecar accepts (`Config::with_keys`) -/

/-- Some entry has a range, in the group of the leaf kinds (`leaf`) or the group of the fold keys. -/
def Ranged (leaf : Bool) (ks : List select.Key) : Prop := ∃ k ∈ ks, isLeaf k = leaf ∧ hasRange k = true

/-- The list mixes the PLONK and STARK kinds, or has a fold key. -/
def Mixed (ks : List select.Key) : Prop :=
  (∃ k ∈ ks, isFold k = true) ∨ ((∃ k ∈ ks, isPlonk k = true) ∧ ∃ k ∈ ks, isStark k = true)

/-- A STARK or fold entry names ZisK 1.4.0, the only release with a STARK check. -/
def ReleaseOk (ks : List select.Key) : Prop := ∀ k ∈ ks, isPlonk k = false → isV140 k = true

/-- No two entries have the same program key and kind (a fold's kind includes its fold root). -/
def UniqueOk (ks : List select.Key) : Prop := ks.Pairwise fun a b => sameEntry a b = false

/-- A list that mixes the PLONK and STARK kinds, or has a fold entry, gives every entry a range. -/
def RangesOk (ks : List select.Key) : Prop := Mixed ks → ∀ k ∈ ks, hasRange k = true

/-- Among the entries of a group (the leaf kinds, or the fold entries) no two ranges overlap, when any entry of the group has a
    range. An entry without a range is every block; a group where none has one is one leaf kind, each entry valid for every block. -/
def OverlapOk (leaf : Bool) (ks : List select.Key) : Prop :=
  Ranged leaf ks → ks.Pairwise fun a b => isLeaf a = leaf → isLeaf b = leaf → overlap a b = false

/-- Every fold entry's range lies inside the range of one STARK entry with the same program key and root. -/
def FoldOk (ks : List select.Key) : Prop := ∀ f ∈ ks, isFold f = true → ∃ s ∈ ks, holds s f = true

/-- A key list is accepted (`Config::with_keys`) exactly when it has between 1 and 8 entries and satisfies the five rules above. -/
def Valid (ks : List select.Key) : Prop :=
  (0 < ks.length ∧ ks.length ≤ 8) ∧ ReleaseOk ks ∧ UniqueOk ks ∧ RangesOk ks ∧ OverlapOk true ks ∧ OverlapOk false ks ∧ FoldOk ks

/-! ## Which key a proof is accepted under -/

/-- Some listed key of the class covers block `n`. -/
def coveredBy (ks : List select.Key) (c : select.Class) (n : Nat) : Bool := ks.any fun k => inClass k c && covers k n

/-- The place of the first listed key of the class that carries the pins, if there is one. -/
def pinned (ks : List select.Key) (c : select.Class) (vk root : List Std.U8) : Option Nat :=
  ks.findIdx? fun k => inClass k c && carries k vk root

/-- The proof of block `n` with these pins is accepted under the key at place `i`: the key is of the proof's class, carries
    the pins and covers the block. -/
def AcceptedAt (ks : List select.Key) (c : select.Class) (vk root : List Std.U8) (n i : Nat) : Prop :=
  ∃ k, ks[i]? = some k ∧ inClass k c = true ∧ carries k vk root = true ∧ covers k n = true

/-- What the key a proof was accepted under says about the block: it covers it; or it does not, and a key of the other class
    does (the proof is of the wrong kind for the block); or no key of either class does. -/
def rangeCheck (ks : List select.Key) (key : select.Key) (other : select.Class) (n : Nat) : select.RangeVerdict :=
  if covers key n then .Covered else if coveredBy ks other n then .InOther else .NotValid

/-- The fold key that takes the window of blocks `first` to `last` under this fold root and these pins. -/
def takesFold (k : select.Key) (fold_root vk root : List Std.U8) : Bool :=
  isFold k && decide (foldRoot k = fold_root) && carries k vk root

/-- The first listed fold key with the fold root and the pins that covers `first`, which must cover `last` too. -/
def selectFold (ks : List select.Key) (fold_root vk root : List Std.U8) (first last : Nat) :
    core.result.Result Nat select.FoldRefusal :=
  match ks.findIdx? fun k => takesFold k fold_root vk root && covers k first with
  | none => .Err .NoKey
  | some i => if (ks[i]?.map fun k => covers k last) = some true then .Ok i else .Err .CrossesSwitch

/-- The fold key at place `i` takes the window of blocks `first` to `last`: it is a fold key with this fold root, carries the
    pins and covers both ends. -/
def FoldAcceptedAt (ks : List select.Key) (fold_root vk root : List Std.U8) (first last i : Nat) : Prop :=
  ∃ k, ks[i]? = some k ∧ takesFold k fold_root vk root = true ∧ covers k first = true ∧ covers k last = true

/-! ## What a proof's first public value makes of it -/

/-- The first public value, if there is one, is `v`. -/
def firstIs (first : Option Std.U64) (v : Nat) : Bool := match first with | none => false | some f => decide (f.val = v)

/-- Where a block's proof is wanted: a fold (first public value 0, not compressed) is the wrong kind; only a plain proof of the
    right family whose first public value is the leaf flag goes on. -/
def leafGate (compressed familyOk : Bool) (first : Option Std.U64) (leafFlag : Nat) : select.Gate :=
  if !compressed && firstIs first 0 then .WrongKind
  else if compressed || !familyOk || !firstIs first leafFlag then .NotVerified
  else .Go

/-- Where a fold is wanted: the same with the two flags the other way round. -/
def foldGate (compressed familyOk : Bool) (first : Option Std.U64) (leafFlag : Nat) : select.Gate :=
  if !compressed && firstIs first leafFlag then .WrongKind
  else if compressed || !familyOk || !firstIs first 0 then .NotVerified
  else .Go

end ostia_select.Spec
