-- TRUSTED. The specification the proofs of the frame rules are about, in plain definitions over unbounded natural numbers and lists. A reviewer reads it
-- against the rules of EIP-8141 as pinned and Ostia's profile (docs of the rules crate), and against `guest/frames-proved/src`.
module
public import OstiaFramesProved.Funs
public import OstiaFramesProved.Model
@[expose] public section
open Aeneas Aeneas.Std Result

namespace ostia_frames_proved.Spec

/-! ## Numbers -/

/-- The number a list of little-endian 64-bit limbs holds. -/
def limbs : List Std.U64 → Nat
  | [] => 0
  | x :: xs => x.val + 2 ^ 64 * limbs xs

/-- The number a `U256` holds. -/
def val (u : u256.U256) : Nat := limbs u.val

end ostia_frames_proved.Spec
