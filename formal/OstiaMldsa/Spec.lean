-- TRUSTED. The property the ML-DSA precompile core must have, written to be read.
-- Everything is over unbounded natural numbers, so nothing here can overflow.
module
public import OstiaMldsa.Funs
@[expose] public section
open Aeneas Aeneas.Std

namespace ostia_mldsa.Spec

/-- `u64::MAX`. -/
def u64Max : Nat := 2 ^ 64 - 1

/-- The two served addresses (last byte): 0x12 is ML-DSA-44, 0x13 is ML-DSA-65. -/
def Served (addr : Nat) : Prop := addr = 0x12 ∨ addr = 0x13

instance (addr : Nat) : Decidable (Served addr) := inferInstanceAs (Decidable (_ ∨ _))

/-- Key size (FIPS 204): 1312 bytes for ML-DSA-44, 1952 for ML-DSA-65. -/
def pkLen (addr : Nat) : Nat := if addr = 0x12 then 1312 else 1952

/-- Signature size (FIPS 204): 2420 bytes for ML-DSA-44, 3309 for ML-DSA-65. -/
def sigLen (addr : Nat) : Nat := if addr = 0x12 then 2420 else 3309

/-- The fixed part of the input, key then signature: 3732 bytes at 0x12, 5261 at 0x13. -/
def fixedLen (addr : Nat) : Nat := pkLen addr + sigLen addr

/-- Base gas of the address, from the chain's settings. -/
def base (addr : Nat) (s : Settings) : Nat := if addr = 0x12 then s.base44.val else s.base65.val

/-- Gas of a call with `n` input bytes:
    `min(u64::MAX, base + per_word * ceil(max(0, n - fixed) / 32))` at a served address,
    `u64::MAX` at any other address. -/
def gas (addr : Nat) (s : Settings) (n : Nat) : Nat :=
  if Served addr then min u64Max (base addr s + s.per_word.val * ((n - fixedLen addr + 31) / 32))
  else u64Max

/-- The 32-byte answer: 31 zero bytes, then `b`. -/
def word (b : Std.U8) : List Std.U8 := List.replicate 31 0#u8 ++ [b]

/-- ML-DSA.Verify (libcrux-ml-dsa 0.0.12, empty context) accepts the input read as
    `public key || signature || message`, with the key and the signature of exactly their sizes. -/
def Accepts (addr : Nat) (input : Slice Std.U8) : Prop :=
  if addr = 0x12 then
    ∃ (pk : Std.Array Std.U8 1312#usize) (sig : Std.Array Std.U8 2420#usize) (msg ctx : Slice Std.U8),
      input.val = pk.val ++ sig.val ++ msg.val ∧ ctx.val = [] ∧
      Libcrux.verify44 pk msg ctx sig = core.result.Result.Ok ()
  else
    ∃ (pk : Std.Array Std.U8 1952#usize) (sig : Std.Array Std.U8 3309#usize) (msg ctx : Slice Std.U8),
      input.val = pk.val ++ sig.val ++ msg.val ∧ ctx.val = [] ∧
      Libcrux.verify65 pk msg ctx sig = core.result.Result.Ok ()

/-- Everything `run addr s input gasLimit` must return:
    * an address other than 0x12 and 0x13 is `UnknownAddress`;
    * a gas limit below the gas is `OutOfGas` (charged first: no check decides it);
    * otherwise `Ok (g, out)`: `g` is exactly the gas, and `out` is word 1 when the input holds at least
      the fixed part and ML-DSA.Verify accepts it, and word 0 in every other case. -/
def Run (addr : Std.U8) (s : Settings) (input : Slice Std.U8) (gasLimit : Std.U64)
    (r : core.result.Result (Std.U64 × Std.Array Std.U8 32#usize) Error) : Prop :=
  if ¬ Served addr.val then r = core.result.Result.Err Error.UnknownAddress
  else if gasLimit.val < gas addr.val s input.length then r = core.result.Result.Err Error.OutOfGas
  else ∃ g out, r = core.result.Result.Ok (g, out) ∧
    g.val = gas addr.val s input.length ∧
    (out.val = word 0#u8 ∨ out.val = word 1#u8) ∧
    (out.val = word 1#u8 ↔ fixedLen addr.val ≤ input.length ∧ Accepts addr.val input)

/-- The precompiles exist at block time `t` exactly when there are settings and `t ≥ time`. -/
def Active (s : Option Settings) (t : Std.U64) : Prop := ∃ s', s = some s' ∧ s'.time.val ≤ t.val

end ostia_mldsa.Spec
