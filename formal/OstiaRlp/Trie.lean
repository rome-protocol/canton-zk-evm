-- TRUSTED. The Merkle-Patricia trie of a list of key-value pairs, and the "ordered" trie the transactions root of a block is, as plain definitions over lists of
-- natural numbers (a byte is a number below 256, a nibble one below 16), written from the yellow paper's definition (appendix D) and not from any code: the
-- node of a set of pairs is empty, a leaf, an extension or a branch; a path is written in hex-prefix form (appendix C); a node whose encoding is under 32 bytes
-- stands in its parent as itself, any other by the encoding of its keccak-256 hash. Keccak-256 is a parameter (`kc`, a function of byte lists): nothing here
-- says what it computes. Lean's own library only. A reviewer reads these definitions against the yellow paper; the theorem about the code that uses them is stated in
-- ZkRlp/Challenge.lean (`ordered_root_spec`), and the MPT proof may reuse the node.

module
public import OstiaRlp.Defs
@[expose] public section

namespace OstiaRlp

/-- A key (a list of nibbles) and its value (a list of bytes). -/
abbrev Entry := List Nat × List Nat

/-- The nibbles of a byte string, the high nibble of each byte first. -/
def nibbles (b : List Nat) : List Nat := b.flatMap fun x => [x / 16, x % 16]

/-- The bytes a list of nibbles makes, two to a byte (a last odd nibble is dropped: the caller gives an even number). -/
def packNibbles : List Nat → List Nat
  | a :: b :: t => (16 * a + b) :: packNibbles t
  | _ => []

/-- The hex-prefix encoding of a path: a flag nibble (2 for a leaf, 0 for an extension, and 1 more when the path has an odd number of nibbles, whose first
    nibble then shares the first byte), then the nibbles of the path, two to a byte. -/
def hexPrefix (leaf : Bool) (path : List Nat) : List Nat :=
  let f := if leaf then 2 else 0
  if path.length % 2 = 0 then (16 * f) :: packNibbles path
  else match path with
    | [] => []
    | n :: t => (16 * (f + 1) + n) :: packNibbles t

/-- How many positions `j`, `j + 1`, ... (at most `n`) in a row `agree` holds at, counting from `j`. -/
def run (agree : Nat → Bool) : Nat → Nat → Nat
  | 0, _ => 0
  | n + 1, j => if agree j then run agree n (j + 1) + 1 else 0

/-- How many nibbles, from the nibble `i` on, all the keys of `m` have in common: the number of nibbles of the first key (after its first `i`), counted from the first, in a
    row at which every key has the same nibble as the first key. -/
def sharedLen (i : Nat) : List Entry → Nat
  | [] => 0
  | e :: es => run (fun j => (e :: es).all fun x => (x.1.drop i)[j]? == (e.1.drop i)[j]?) (e.1.drop i).length 0

/-- The value of the pair whose key ends at the nibble `i` (a branch holds it in its seventeenth slot), the empty string if there is none. -/
def valueAt (i : Nat) (m : List Entry) : List Nat :=
  match m.find? (fun e => e.1.length == i) with
  | some e => e.2
  | none => []

/-- The RLP list of items that are already encoded, one after the other. -/
def encList (p : List Nat) : List Nat := lenHeader 192 p.length ++ p

/-- How a parent holds a child node: the child's encoding itself when it is under 32 bytes, otherwise the RLP string of its hash. -/
def ref (kc : List Nat → List Nat) (c : List Nat) : List Nat := if c.length < 32 then c else enc (.str (kc c))

/-- The encoding of the node of the pairs `m`, whose keys agree on the nibbles before `i` (the yellow paper's c(m, i)), with `n` levels of nodes below it to spare:
    nothing when `m` is empty (the empty string), a leaf for one pair (the rest of its key, from the nibble `i`, in hex-prefix form with the leaf flag, and its value), an
    extension for several that share nibbles from `i` on (those nibbles in hex-prefix form with the extension flag, and the node under them), and otherwise a branch (one
    slot for each nibble: the empty string, or the reference to the node of the pairs whose nibble `i` it is; then the value of the pair whose key ends at `i`).
    Every step goes at least one nibble deeper, so `n` more than the longest key never runs out (`trieNode`). -/
def nodeF (kc : List Nat → List Nat) : Nat → Nat → List Entry → List Nat
  | 0, _, _ => []
  | n + 1, i, m =>
    match m with
    | [] => enc (.str [])
    | [(k, v)] => encList (enc (.str (hexPrefix true (k.drop i))) ++ enc (.str v))
    | e :: es =>
      if 0 < sharedLen i (e :: es) then
        encList (enc (.str (hexPrefix false ((e.1.drop i).take (sharedLen i (e :: es))))) ++
          ref kc (nodeF kc n (i + sharedLen i (e :: es)) (e :: es)))
      else
        encList (((List.range 16).flatMap fun j =>
            match (e :: es).filter (fun x => x.1[i]? == some j) with
            | [] => enc (.str [])
            | c => ref kc (nodeF kc n (i + 1) c)) ++ enc (.str (valueAt i (e :: es))))

/-- The length of the longest key. -/
def maxKeyLen (m : List Entry) : Nat := m.foldl (fun a e => max a e.1.length) 0

/-- The encoding of the root node of the trie of `m`. -/
def trieNode (kc : List Nat → List Nat) (m : List Entry) : List Nat := nodeF kc (maxKeyLen m + 1) 0 m

/-- The root of the trie of `m`: the hash of the encoding of its root node (also when that is under 32 bytes). -/
def trieRoot (kc : List Nat → List Nat) (m : List Entry) : List Nat := kc (trieNode kc m)

/-- The pairs of a list of values `v0, v1, ...` for the keys the RLP of 0, 1, ... (as a byte string: `enc (.str (be i))`), as nibbles, counted from `i`. -/
def entriesFrom : Nat → List (List Nat) → List Entry
  | _, [] => []
  | i, v :: vs => (nibbles (enc (.str (be i))), v) :: entriesFrom (i + 1) vs

/-- The root of the "ordered" trie of a list of values: the trie of the pairs (RLP of the index, the value). The root of a block's transactions is this, over the
    transactions' values. -/
def orderedRoot (kc : List Nat → List Nat) (vals : List (List Nat)) : List Nat := trieRoot kc (entriesFrom 0 vals)

end OstiaRlp
