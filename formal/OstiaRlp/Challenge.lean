-- TRUSTED. What the RLP library guarantees: the theorems at the end of Lemmas.lean, each under the name it has there, with `sorry` as its proof.
-- This file imports only the definitions (Defs.lean), so nothing of Lemmas.lean is loaded while it is read. `lake comparator` (formal/comparator.json) builds
-- it on its own, then requires each theorem of Lemmas.lean to have exactly this statement as a kernel term, to rest on no axiom but propext,
-- Classical.choice and Quot.sound, and to be accepted by the kernel (formal/README.md, "How the statements are checked").
-- `Fits x` says that every payload of `x` is shorter than 2^64 bytes (`limit64`), `Bytes b` that every number of `b` is a byte.
import OstiaRlp.Defs

namespace OstiaRlp

/-- Decoding what was encoded gives the item back. -/
theorem dec_enc {x : Item} (hf : Fits x) : dec (enc x) = some x := sorry

/-- Two items with the same encoding are the same item: the encoding is injective. -/
theorem enc_inj {x y : Item} (hx : Fits x) (hy : Fits y) (h : enc x = enc y) : x = y := sorry

/-- The decoder accepts exactly the canonical encodings: a list of bytes decodes to `x` if and only if it is the encoding of `x`. -/
theorem dec_some_iff {b : List Nat} (hb : Bytes b) {x : Item} (hf : Fits x) : dec b = some x ↔ enc x = b := sorry

/-- A long form whose length has a leading zero is refused, for a string (first byte 0xb8 to 0xbf) and for a list (0xf8 to 0xff). -/
theorem dec_rejects_leading_zero {c k : Nat} (hc : c = 183 ∨ c = 247) (hk : 1 ≤ k) (hk8 : k ≤ 8) (r : List Nat) :
    dec ((c + k) :: 0 :: r) = none := sorry

/-- A long form for a length under 56, which the short form writes, is refused. -/
theorem dec_rejects_nonminimal {c k : Nat} (hc : c = 183 ∨ c = 247) (hk : 1 ≤ k) (hk8 : k ≤ 8) (lb r : List Nat)
    (hlb : lb.length = k) (h56 : val lb < 56) : dec ((c + k) :: (lb ++ r)) = none := sorry

/-- A string header on a single byte below 0x80, which is its own encoding, is refused. -/
theorem dec_rejects_single_byte_header {x : Nat} (hx : x < 128) (r : List Nat) : dec (129 :: x :: r) = none := sorry

/-- Every proper prefix of an encoding is refused: truncated input never decodes. -/
theorem dec_rejects_truncated {x : Item} (hl : (enc x).length < limit64) (hb : Bytes (enc x)) {k : Nat} (hk : k < (enc x).length) :
    dec ((enc x).take k) = none := sorry

/-- An encoding followed by anything else is refused. -/
theorem dec_rejects_trailing {x : Item} (hf : Fits x) {b : List Nat} (hb : Bytes b) (hne : b ≠ []) :
    dec (enc x ++ b) = none := sorry

end OstiaRlp
