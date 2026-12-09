-- TRUSTED. What the proofs about `rlp/` (the crate zk-rlp) say, written to be read: the places an item has in the encoding that
-- the code reports, and what a header and its transactions must be for the check of the block to accept them. RLP itself is OstiaRlp/Defs.lean and the ordered trie
-- OstiaRlp/Trie.lean. A byte is a natural number below 256,
-- a list of bytes of the code is `bs`; lengths and places are natural numbers, so nothing here can overflow.
module
public import ZkRlp.Funs
public import OstiaRlp.Defs
public import OstiaRlp.Trie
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

/-- What a transaction of a block puts in the trie: a typed transaction (a byte string in the block's list) its bytes, an old-style one (a list) its encoding. -/
def txValue : Item → List Nat
  | .str s => s
  | .list xs => enc (.list xs)

/-- `x` is the item of a number field that holds `n`: a byte string of at most 8 bytes with no leading zero, whose big-endian value is `n`. -/
def IsNumber (x : Option Item) (n : Nat) : Prop :=
  ∃ s, x = some (.str s) ∧ s.length ≤ 8 ∧ s.head? ≠ some 0 ∧ n = val s

/-- What `header::check` accepts, in the hash function `kc` of byte lists (Keccak-256): the header `hdr` of the hash `hash`, and the list of the block's transactions `txs`
    (empty for none). The header is the canonical encoding (so that encoding what was read gives the input bytes) of a list `xs` of at least 15 items within the depth limit
    of 8 lists; its item 1 (the ommers hash) is the hash of the empty list's encoding, `kc [0xc0]`, and when it has more than 16 items its item 16 (the withdrawals root) is
    the hash of the empty string's, `kc [0x80]`; the parent hash and the state root are its items 0 and 3, and the number, gas limit, gas used and timestamp its items 8 to
    11, each a number field (`IsNumber`); its item 4, the transactions root, is the root of the ordered trie of the transactions' values. The transactions are none, or
    the canonical encoding of a non-empty list `ts` whose old-style items (the lists) are canonical within the depth limit, and `blk.tx_count` is how many there are.
    The other fields of the header (difficulty, base fee, the blob fields, the others) are not looked at. -/
def CheckOk (kc : List Nat → List Nat) (hash : Array Std.U8 32#usize) (hdr txs : Slice Std.U8) (blk : header.Block) : Prop :=
  ∃ xs ts : List Item,
    kc (bs hdr.val) = bs hash.val ∧
    bs hdr.val = enc (.list xs) ∧ depthOk 8 (.list xs) = true ∧ 15 ≤ xs.length ∧
    xs[1]? = some (.str (kc [192])) ∧
    (16 < xs.length → xs[16]? = some (.str (kc [128]))) ∧
    xs[0]? = some (.str (bs blk.parent.val)) ∧ xs[3]? = some (.str (bs blk.state_root.val)) ∧
    IsNumber xs[8]? blk.number.val ∧ IsNumber xs[9]? blk.gas_limit.val ∧ IsNumber xs[10]? blk.gas_used.val ∧ IsNumber xs[11]? blk.timestamp.val ∧
    (((bs txs.val = []) ∧ ts = []) ∨ (bs txs.val = enc (.list ts) ∧ ts ≠ [] ∧ ∀ t ∈ ts, isList t = true → depthOk 8 t = true)) ∧
    blk.tx_count.val = ts.length ∧
    xs[4]? = some (.str (orderedRoot kc (ts.map txValue)))

/-- The part of `data` that a place `sp` of it names. -/
def spanBytes (data : List Nat) (sp : rlp.Span) : List Nat := (data.drop sp.start.val).take (sp.«end».val - sp.start.val)

end zk_rlp.Spec
