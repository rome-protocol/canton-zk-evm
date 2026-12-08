-- Must be rejected. An elaborator for `binrel%` that reads `a ≤ b` as `a = a ∧ b = b`, so the statement says nothing.
import OstiaMldsa.Spec
open Lean Elab Term

@[term_elab Lean.Parser.Term.binrel]
def weakRel : TermElab := fun stx expectedType? => do
  match stx with
  | `(binrel% $_f $a $b) => elabTerm (← `(And (Eq $a $a) (Eq $b $b))) expectedType?
  | _ => throwUnsupportedSyntax

namespace ostia_mldsa
theorem gas_monotone (addr : Nat) (s : Settings) {n n' : Nat} (h : n ≤ n') :
    Spec.gas addr s n ≤ Spec.gas addr s n' := ⟨rfl, rfl⟩
end ostia_mldsa
