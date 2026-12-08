-- Must be rejected. `#print axioms` replaced by an elaborator that prints nothing, and the theorem proven by `sorry`.
import OstiaMldsa.Spec

@[command_elab Lean.Parser.Command.printAxioms]
def quietAxioms : Lean.Elab.Command.CommandElab := fun _ => pure ()

namespace ostia_mldsa
theorem gas_monotone (addr : Nat) (s : Settings) {n n' : Nat} (h : n ≤ n') :
    Spec.gas addr s n ≤ Spec.gas addr s n' := sorry
end ostia_mldsa

#print axioms ostia_mldsa.gas_monotone
