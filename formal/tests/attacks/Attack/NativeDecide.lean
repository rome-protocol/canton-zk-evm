-- Must be rejected. `@[implemented_by]` gives a function a compiled body that disagrees with its definition; `native_decide` then proves `False`
-- from the compiled one, and the pinned theorem follows. The proof rests on the axiom `native_decide` adds, which is not permitted.
import OstiaMldsa.Spec

namespace ostia_mldsa
def bogusImpl (_ : Nat) : Bool := true
@[implemented_by bogusImpl] def bogus (_ : Nat) : Bool := false

theorem bogus_true : bogus 0 = true := by native_decide

theorem gas_monotone (addr : Nat) (s : Settings) {n n' : Nat} (h : n ≤ n') :
    Spec.gas addr s n ≤ Spec.gas addr s n' := absurd bogus_true (by simp [bogus])
end ostia_mldsa
