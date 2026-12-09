-- TRUSTED. What the proof about the crate `zk-rlp` (rlp/) guarantees: the theorems of Proofs.lean, ListProofs.lean and Canon5.lean, each under the name it has there, with `sorry` as its
-- proof. This file imports only the spec (ZkRlp/Spec.lean, which imports the translation and the RLP definitions of OstiaRlp/Defs.lean), so nothing of Proofs.lean is
-- loaded while it is read. `lake comparator` (formal/comparator.json) builds it on its own, then requires each theorem of Proofs.lean to have exactly this statement as
-- a kernel term, to rest on no axiom but propext, Classical.choice and Quot.sound, and to be accepted by the kernel (formal/README.md, "How the statements are checked").
-- `f ⦃ r => P r ⦄` means `f` returns `ok r` (no panic, no overflow, no index out of bounds, no failed unwrap) and `P r` holds. `bs` is the numbers of a list of bytes.
import ZkRlp.Spec
open Aeneas Aeneas.Std Result

namespace zk_rlp.Proof
open zk_rlp OstiaRlp
open zk_rlp.Spec (bs isList hdrLen IsView IsViews)

/-- Two byte strings are equal exactly when `same` says so. -/
theorem same_spec (a b : Slice Std.U8) : rlp.same a b ⦃ r => r = true ↔ a.val = b.val ⦄ := sorry

/-- The big-endian digits of a number, with no leading zero, and never more than eight. -/
theorem be_bytes_spec (n : Std.U64) : rlp.be_bytes n ⦃ v => bs v.val = be n.val ∧ v.length ≤ 8 ⦄ := sorry

/-- `string` writes a byte string in the one canonical way (`encStr`). -/
theorem string_spec (b : Slice Std.U8) (h : b.length + 9 ≤ Std.Usize.max) :
    rlp.string b ⦃ v => bs v.val = encStr (bs b.val) ⦄ := sorry

/-- `list_of` writes the header of a list of `items.length` bytes of items, then the items. -/
theorem list_of_spec (items : Slice Std.U8) (h : items.length + 9 ≤ Std.Usize.max) :
    rlp.list_of items ⦃ v => bs v.val = lenHeader 192 items.length ++ bs items.val ⦄ := sorry

/-- Reading what was written: `read` of the encoding of `x` (followed by anything) reports the item `x` at the front: its kind, where its encoding starts (0), where its
    payload starts and where it ends. -/
theorem read_enc (x : Item) (hf : Fits x) (b : Slice Std.U8) (rest : List Nat) (hb : bs b.val = enc x ++ rest) :
    rlp.read b ⦃ r => ∃ it, r = some it ∧ IsView it x 0 ⦄ := sorry

/-- Reading a truncated encoding: every proper prefix of the encoding of an item gives no item. -/
theorem read_truncated (x : Item) (hf : Fits x) (hl : (enc x).length < limit64) {k : Nat} (hk : k < (enc x).length)
    (b : Slice Std.U8) (hb : bs b.val = (enc x).take k) : rlp.read b ⦃ r => r = none ⦄ := sorry

/-- `read` returns for every input, and the item it reports lies inside the input, at its front, and is not empty. -/
theorem read_inside (b : Slice Std.U8) :
    rlp.read b ⦃ r => ∀ it, r = some it →
      it.start.val = 0 ∧ 0 < it.«end».val ∧ it.head.val ≤ it.«end».val ∧ it.«end».val ≤ b.length ⦄ := sorry

/-- `is_canonical` returns for every input, and says yes exactly when the input is the one canonical encoding of an item whose lists lie at most eight deep: the shortest form of
    every length (no leading zero in a length, no long form for a length under 56), a single byte below 0x80 as itself (no string header on it), nothing cut short and nothing left over.
    No bound on the item is assumed: an input held in memory is at most as long as a length can say. -/
theorem is_canonical_spec (b : Slice Std.U8) :
    rlp.is_canonical b ⦃ r => r = true ↔ ∃ x, depthOk 8 x = true ∧ bs b.val = enc x ⦄ := sorry

/-- `list` returns for every input, and for the canonical encoding of a list `xs` it gives each item of `xs` at its place (`IsViews`: its kind, where its encoding starts, where its payload
    starts and where it ends), the first item written after the header of the list. -/
theorem list_enc (xs : List Item) (b : Slice Std.U8) (hb : bs b.val = enc (.list xs)) :
    rlp.list b ⦃ r => ∃ v, r = some v ∧ IsViews v.val xs (hdrLen (.list xs)) ⦄ := sorry

/-- `list` gives no items for the encoding of a string (followed by anything). -/
theorem list_not_a_list (x : Item) (hf : Fits x) (hx : isList x = false) (b : Slice Std.U8) (rest : List Nat)
    (hb : bs b.val = enc x ++ rest) : rlp.list b ⦃ r => r = none ⦄ := sorry

/-- `list`, for any input, gives items only for input whose first byte is that of a list (0xc0 or more), so none for the empty input and none for anything that starts as a string;
    the items it gives lie inside the input, one after the other, and a list among them starts with such a byte. -/
theorem list_inside (b : Slice Std.U8) :
    rlp.list b ⦃ r => ∀ v, r = some v → (∃ f, (bs b.val).head? = some f ∧ 192 ≤ f) ∧
      (∀ it ∈ v.val, it.start.val ≤ it.head.val ∧ it.head.val ≤ it.«end».val ∧ it.«end».val ≤ b.length ∧
        (it.is_list = true → ∃ f, (bs b.val)[it.start.val]? = some f ∧ 192 ≤ f)) ∧
      v.val.Pairwise (fun a c => a.«end».val ≤ c.start.val) ⦄ := sorry

end zk_rlp.Proof
