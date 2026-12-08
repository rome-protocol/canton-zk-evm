-- TRUSTED. The property the ML-DSA precompile core must have, written to be read.
-- Everything is over unbounded natural numbers, so nothing here can overflow.
module
public import OstiaMldsa.Funs
@[expose] public section
open Aeneas Aeneas.Std

namespace ostia_mldsa.Spec

/-- `u64::MAX`. -/
def u64Max : Nat := 2 ^ 64 - 1

/-- The three addresses of the crate (last byte): 0x12 is ML-DSA-44, 0x13 is ML-DSA-65, 0x14 is ML-DSA-87. -/
def Known (addr : Nat) : Prop := addr = 0x12 ∨ addr = 0x13 ∨ addr = 0x14

instance (addr : Nat) : Decidable (Known addr) := inferInstanceAs (Decidable (_ ∨ _ ∨ _))

/-- The addresses the settings serve: 0x12 and 0x13 always, 0x14 only when the settings carry ML-DSA-87. -/
def Served (addr : Nat) (s : Settings) : Prop :=
  addr = 0x12 ∨ addr = 0x13 ∨ (addr = 0x14 ∧ s.l87.isSome = true)

instance (addr : Nat) (s : Settings) : Decidable (Served addr s) := inferInstanceAs (Decidable (_ ∨ _ ∨ _))

/-- Key size (FIPS 204): 1312 bytes for ML-DSA-44, 1952 for ML-DSA-65, 2592 for ML-DSA-87. -/
def pkLen (addr : Nat) : Nat := if addr = 0x12 then 1312 else if addr = 0x13 then 1952 else 2592

/-- Signature size (FIPS 204): 2420 bytes for ML-DSA-44, 3309 for ML-DSA-65, 4627 for ML-DSA-87. -/
def sigLen (addr : Nat) : Nat := if addr = 0x12 then 2420 else if addr = 0x13 then 3309 else 4627

/-- The fixed part of the input, key then signature: 3732 bytes at 0x12, 5261 at 0x13, 7219 at 0x14. -/
def fixedLen (addr : Nat) : Nat := pkLen addr + sigLen addr

/-- The base gas ML-DSA-87 has in the settings (0 when they have none, where it is not read). -/
def base87 (s : Settings) : Nat := match s.l87 with | some l => l.base87.val | none => 0

/-- Base gas of the address, from the chain's settings. -/
def base (addr : Nat) (s : Settings) : Nat :=
  if addr = 0x12 then s.base44.val else if addr = 0x13 then s.base65.val else base87 s

/-- Gas of a call with `n` input bytes:
    `min(u64::MAX, base + per_word * ceil(max(0, n - fixed) / 32))` at a served address,
    `u64::MAX` at any other address (0x14 without ML-DSA-87 in the settings included). -/
def gas (addr : Nat) (s : Settings) (n : Nat) : Nat :=
  if Served addr s then min u64Max (base addr s + s.per_word.val * ((n - fixedLen addr + 31) / 32))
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
  else if addr = 0x13 then
    ∃ (pk : Std.Array Std.U8 1952#usize) (sig : Std.Array Std.U8 3309#usize) (msg ctx : Slice Std.U8),
      input.val = pk.val ++ sig.val ++ msg.val ∧ ctx.val = [] ∧
      Libcrux.verify65 pk msg ctx sig = core.result.Result.Ok ()
  else
    ∃ (pk : Std.Array Std.U8 2592#usize) (sig : Std.Array Std.U8 4627#usize) (msg ctx : Slice Std.U8),
      input.val = pk.val ++ sig.val ++ msg.val ∧ ctx.val = [] ∧
      Libcrux.verify87 pk msg ctx sig = core.result.Result.Ok ()

/-- Everything `run addr s input gasLimit` must return:
    * an address the settings do not serve (not 0x12, 0x13 or 0x14, or 0x14 with no ML-DSA-87) is `UnknownAddress`;
    * a gas limit below the gas is `OutOfGas` (charged first: no check decides it);
    * otherwise `Ok (g, out)`: `g` is exactly the gas, and `out` is word 1 when the input holds at least
      the fixed part and ML-DSA.Verify accepts it, and word 0 in every other case. -/
def Run (addr : Std.U8) (s : Settings) (input : Slice Std.U8) (gasLimit : Std.U64)
    (r : core.result.Result (Std.U64 × Std.Array Std.U8 32#usize) Error) : Prop :=
  if ¬ Served addr.val s then r = core.result.Result.Err Error.UnknownAddress
  else if gasLimit.val < gas addr.val s input.length then r = core.result.Result.Err Error.OutOfGas
  else ∃ g out, r = core.result.Result.Ok (g, out) ∧
    g.val = gas addr.val s input.length ∧
    (out.val = word 0#u8 ∨ out.val = word 1#u8) ∧
    (out.val = word 1#u8 ↔ fixedLen addr.val ≤ input.length ∧ Accepts addr.val input)

/-- 0x12 and 0x13 exist at block time `t` exactly when there are settings and `t ≥ time`. -/
def Active (s : Option Settings) (t : Std.U64) : Prop := ∃ s', s = some s' ∧ s'.time.val ≤ t.val

/-- 0x14 exists at block time `t` exactly when there are settings that carry ML-DSA-87 and `t ≥ time87`. -/
def Active87 (s : Option Settings) (t : Std.U64) : Prop :=
  ∃ s' l, s = some s' ∧ s'.l87 = some l ∧ l.time87.val ≤ t.val

/-- What the adapters ask of an address at block time `t`: 0x12 and 0x13 by `Active`, 0x14 by `Active87`, no other. -/
def Serves (addr : Nat) (s : Option Settings) (t : Std.U64) : Prop :=
  ((addr = 0x12 ∨ addr = 0x13) ∧ Active s t) ∨ (addr = 0x14 ∧ Active87 s t)

end ostia_mldsa.Spec
