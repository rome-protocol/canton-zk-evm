-- TRUSTED. What the ML-DSA proof guarantees: the twelve top theorems, each under the name it has in Proofs.lean, with `sorry` as its proof.
-- This file imports only the spec, so nothing of Proofs.lean is loaded while it is read. `lake comparator` (formal/comparator.json) builds
-- it on its own, then requires each theorem of Proofs.lean to have exactly this statement as a kernel term, to rest on no axiom but propext,
-- Classical.choice and Quot.sound, and to be accepted by the kernel (formal/README.md, "How the statements are checked").
import OstiaMldsa.Spec
open Aeneas Aeneas.Std Result

namespace ostia_mldsa

theorem run_correct (addr : Std.U8) (s : Settings) (input : Slice Std.U8) (gasLimit : Std.U64) :
    run addr s input gasLimit ⦃ r => Spec.Run addr s input gasLimit r ⦄ := sorry

theorem run_returns (addr : Std.U8) (s : Settings) (input : Slice Std.U8) (gasLimit : Std.U64) :
    ∃ r, run addr s input gasLimit = ok r ∧ Spec.Run addr s input gasLimit r := sorry

theorem gas_correct (addr : Std.U8) (s : Settings) (n : Std.Usize) :
    gas addr s n ⦃ g => g.val = Spec.gas addr.val s n.val ⦄ := sorry

theorem gas_monotone (addr : Nat) (s : Settings) {n n' : Nat} (h : n ≤ n') :
    Spec.gas addr s n ≤ Spec.gas addr s n' := sorry

theorem active_correct (s : Option Settings) (t : Std.U64) :
    active s t ⦃ b => (b = true ↔ Spec.Active s t) ⦄ := sorry

theorem active87_correct (s : Option Settings) (t : Std.U64) :
    active87 s t ⦃ b => (b = true ↔ Spec.Active87 s t) ⦄ := sorry

theorem serves_correct (addr : Std.U8) (s : Option Settings) (t : Std.U64) :
    serves addr s t ⦃ b => (b = true ↔ Spec.Serves addr.val s t) ⦄ := sorry

theorem serves_0x14 (s : Option Settings) (t : Std.U64) : Spec.Serves 0x14 s t ↔ Spec.Active87 s t := sorry

theorem serves_only_three (addr : Nat) (s : Option Settings) (t : Std.U64)
    (h1 : addr ≠ 0x12) (h2 : addr ≠ 0x13) (h3 : addr ≠ 0x14) : ¬ Spec.Serves addr s t := sorry

theorem run_unknown_address (addr : Std.U8) (s : Settings) (input : Slice Std.U8) (gasLimit : Std.U64)
    (h1 : addr.val ≠ 18) (h2 : addr.val ≠ 19) (h3 : addr.val ≠ 20) :
    run addr s input gasLimit = ok (core.result.Result.Err Error.UnknownAddress) := sorry

theorem run_0x14_without_level (addr : Std.U8) (s : Settings) (input : Slice Std.U8) (gasLimit : Std.U64)
    (h : addr.val = 20) (hl : s.l87 = none) :
    run addr s input gasLimit = ok (core.result.Result.Err Error.UnknownAddress) := sorry

theorem gas_0x14 (addr : Std.U8) (s : Settings) (l : Level87) (n : Std.Usize) (h : addr.val = 20)
    (hl : s.l87 = some l) :
    gas addr s n ⦃ g => g.val = min Spec.u64Max (l.base87.val + s.per_word.val * ((n.val - 7219 + 31) / 32)) ⦄ := sorry

end ostia_mldsa
