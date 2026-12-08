-- TRUSTED. The five top theorems, restated in full with fully qualified names. Each `example` is accepted only if the theorem in
-- Proofs.lean has exactly this type, so a weaker statement (an added hypothesis, a narrower argument, a changed conclusion) fails the build
-- here and never passes unseen: a change to this file is a change to OstiaMldsa/TRUSTED. The definitions are in Spec.lean and the translation.
import OstiaMldsa.Proofs
open Aeneas

example : ∀ (addr : Aeneas.Std.U8) (s : ostia_mldsa.Settings) (input : Aeneas.Std.Slice Aeneas.Std.U8) (gasLimit : Aeneas.Std.U64),
    ostia_mldsa.run addr s input gasLimit ⦃ r => ostia_mldsa.Spec.Run addr s input gasLimit r ⦄ :=
  @ostia_mldsa.run_correct

example : ∀ (addr : Aeneas.Std.U8) (s : ostia_mldsa.Settings) (input : Aeneas.Std.Slice Aeneas.Std.U8) (gasLimit : Aeneas.Std.U64),
    ∃ r, ostia_mldsa.run addr s input gasLimit = Aeneas.Std.Result.ok r ∧ ostia_mldsa.Spec.Run addr s input gasLimit r :=
  @ostia_mldsa.run_returns

example : ∀ (addr : Aeneas.Std.U8) (s : ostia_mldsa.Settings) (n : Aeneas.Std.Usize),
    ostia_mldsa.gas addr s n ⦃ g => g.val = ostia_mldsa.Spec.gas addr.val s n.val ⦄ :=
  @ostia_mldsa.gas_correct

example : ∀ (addr : Nat) (s : ostia_mldsa.Settings) {n n' : Nat}, n ≤ n' →
    ostia_mldsa.Spec.gas addr s n ≤ ostia_mldsa.Spec.gas addr s n' :=
  @ostia_mldsa.gas_monotone

example : ∀ (s : Option ostia_mldsa.Settings) (t : Aeneas.Std.U64),
    ostia_mldsa.active s t ⦃ b => (b = true ↔ ostia_mldsa.Spec.Active s t) ⦄ :=
  @ostia_mldsa.active_correct

-- The axioms of each theorem. check.sh compares the output of `lake env lean OstiaMldsa/Statements.lean` with axioms.txt, so these lines are
-- pinned too: nothing outside this file prints them.
#print axioms ostia_mldsa.run_correct
#print axioms ostia_mldsa.run_returns
#print axioms ostia_mldsa.gas_correct
#print axioms ostia_mldsa.gas_monotone
#print axioms ostia_mldsa.active_correct
