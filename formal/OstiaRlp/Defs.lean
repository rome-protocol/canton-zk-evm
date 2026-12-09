-- TRUSTED. RLP as plain definitions over lists of natural numbers (a byte is a number below 256): the items (`Item`), their one
-- canonical encoding (`enc`), and the decoder that accepts only that encoding (`decs`, `dec`). Lean's own library only: no translation
-- and no Rust here. A reviewer reads these definitions against the Ethereum yellow paper's RLP (appendix B) and the RLP page of
-- ethereum.org; the theorems about them are stated in OstiaRlp/Challenge.lean and proved in OstiaRlp/Lemmas.lean. The MPT proof reuses this file.

module
import Mathlib.Tactic.SplitIfs
@[expose] public section

namespace OstiaRlp

/-- An RLP item: a byte string, or a list of items. -/
inductive Item where
  | str : List Nat → Item
  | list : List Item → Item

/-- 2^64: the length of every payload is below it (the eight digits of a header). -/
def limit64 : Nat := 2 ^ 64

/-- A list of bytes: every number in it is below 256. -/
abbrev Bytes (b : List Nat) : Prop := ∀ d ∈ b, d < 256

/-- The big-endian digits of `n` in base 256, no leading zero (none for 0). -/
def be (n : Nat) : List Nat :=
  if h : n = 0 then [] else be (n / 256) ++ [n % 256]
termination_by n
decreasing_by exact Nat.div_lt_self (Nat.pos_of_ne_zero h) (by decide)

/-- The number whose big-endian digits are `l`. -/
def val (l : List Nat) : Nat := l.foldl (fun n d => n * 256 + d) 0

/-- The header of a string (`short = 0x80`) or a list (`short = 0xc0`) of `n` payload bytes: one byte under 56, else the length of the
    length (after `short + 55`) and the length. -/
def lenHeader (short n : Nat) : List Nat :=
  if n < 56 then [short + n] else (short + 55 + (be n).length) :: be n

/-- The encoding of a byte string: a single byte below 0x80 is itself. -/
def encStr : List Nat → List Nat
  | [x] => if x < 128 then [x] else lenHeader 128 1 ++ [x]
  | s => lenHeader 128 s.length ++ s

mutual
/-- The encoding of an item. -/
def enc : Item → List Nat
  | .str s => encStr s
  | .list xs => lenHeader 192 (encs xs).length ++ encs xs
/-- The encodings of items, one after the other. -/
def encs : List Item → List Nat
  | [] => []
  | x :: xs => enc x ++ encs xs
end

-- Every payload is shorter than 2^64 bytes, so every length fits in the eight digits a header can give it.
mutual
def Fits : Item → Prop
  | .str s => s.length < 2 ^ 64
  | .list xs => (encs xs).length < 2 ^ 64 ∧ FitsAll xs
def FitsAll : List Item → Prop
  | [] => True
  | x :: xs => Fits x ∧ FitsAll xs
end

-- A list nested more than `d` deep is refused (a list with no items is never too deep).
mutual
def depthOk (d : Nat) : Item → Bool
  | .str _ => true
  | .list xs => xs.isEmpty || (d != 0 && allDepthOk (d - 1) xs)
def allDepthOk (d : Nat) : List Item → Bool
  | [] => true
  | x :: xs => depthOk d x && allDepthOk d xs
end

/-- The header of the item at the front of `b`, in its canonical form only: whether it is a list, the length of the header and the
    length of the payload. None for no input, and for a length that is not the shortest form (a long form for a length under 56, a
    leading zero) or is cut short. -/
def hd : List Nat → Option (Bool × Nat × Nat)
  | [] => none
  | f :: r =>
    if f < 128 then some (false, 0, 1)
    else if f ≤ 183 then some (false, 1, f - 128)
    else if f ≤ 191 then hdLong false (f - 183) r
    else if f ≤ 247 then some (true, 1, f - 192)
    else hdLong true (f - 247) r
where
  hdLong (isList : Bool) (k : Nat) (r : List Nat) : Option (Bool × Nat × Nat) :=
    if r.length < k then none
    else if (r.take k).head? = some 0 then none
    else if val (r.take k) < 56 then none
    else some (isList, 1 + k, val (r.take k))

theorem hd_pos {b : List Nat} {l : Bool} {hl n : Nat} (h : hd b = some (l, hl, n)) : 0 < hl + n ∧ (l = true → 0 < hl) := by
  cases b with
  | nil => simp [hd] at h
  | cons f r =>
    simp only [hd, hd.hdLong] at h
    split_ifs at h <;> simp at h <;> (try obtain ⟨rfl, rfl, rfl⟩ := h) <;> simp <;> omega

/-- A string header on a single byte below 0x80 (which is its own encoding). -/
def badSingle (hl : Nat) (p : List Nat) : Bool :=
  match p with
  | [x] => hl != 0 && decide (x < 128)
  | _ => false

/-- Decodes `b` as a sequence of items, each in its canonical form: none if a header is not canonical, a payload is cut short, a
    single byte below 0x80 carries a string header, or anything is left over. -/
def decs (b : List Nat) : Option (List Item) :=
  match h : hd b with
  | none => if b = [] then some [] else none
  | some (isList, hl, n) =>
    if hlt : b.length < hl + n then none
    else if hL : isList = true then
      match decs ((b.drop hl).take n) with
      | none => none
      | some xs => (decs (b.drop (hl + n))).map (fun ys => Item.list xs :: ys)
    else if badSingle hl ((b.drop hl).take n) then none
    else (decs (b.drop (hl + n))).map (fun ys => Item.str ((b.drop hl).take n) :: ys)
termination_by b.length
decreasing_by
  all_goals
    have h1 := hd_pos h
    have h2 : 0 < b.length := List.length_pos_iff.mpr (by rintro rfl; simp [hd] at h)
    simp only [List.length_take, List.length_drop]
    first
    | (have h3 := h1.2 (by assumption); omega)
    | omega

/-- Decodes `b` as exactly one item, in its canonical form. -/
def dec (b : List Nat) : Option Item :=
  match decs b with
  | some [x] => some x
  | _ => none

end OstiaRlp
