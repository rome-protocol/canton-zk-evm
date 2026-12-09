-- TRUSTED. What the proofs about `rlp/` (the crate zk-rlp) say, written to be read: the places an item has in the encoding that
-- the code reports. RLP itself is OstiaRlp/Defs.lean. A byte is a natural number below 256,
-- a list of bytes of the code is `bs`; lengths and places are natural numbers, so nothing here can overflow.
module
public import ZkRlp.Funs
public import OstiaRlp.Defs
@[expose] public section
open Aeneas Aeneas.Std

namespace zk_rlp.Spec
open OstiaRlp

/-- The byte values of a list of bytes of the code. -/
def bs (l : List Std.U8) : List Nat := l.map (·.val)

def isList : Item → Bool
  | .str _ => false
  | .list _ => true

/-- What an item holds: a string's bytes, or the encodings of a list's items. -/
def payload : Item → List Nat
  | .str s => s
  | .list xs => encs xs

/-- The length of an item's header (none for a single byte below 0x80, which is its own encoding). -/
def hdrLen (x : Item) : Nat := (enc x).length - (payload x).length

/-- The place `it` the code reports for the item `x` written at `off` in a buffer: its kind, where its encoding starts, where its payload starts
    and where it ends. -/
def IsView (it : rlp.Item) (x : Item) (off : Nat) : Prop :=
  it.is_list = isList x ∧ it.start.val = off ∧ it.head.val = off + hdrLen x ∧ it.«end».val = off + (enc x).length

/-- The places `v` reports for the items of a list `xs` whose first item is written at `off`: one place for each item, each as `IsView` says, the next item written
    where the encoding of the one before ends. -/
def IsViews : List rlp.Item → List Item → Nat → Prop
  | [], [], _ => True
  | it :: v, x :: xs, off => IsView it x off ∧ IsViews v xs (off + (enc x).length)
  | _, _, _ => False

end zk_rlp.Spec
