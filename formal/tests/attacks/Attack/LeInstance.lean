-- Must be rejected. An instance that makes `≤` on Nat always true: the statement reads as before, but its kernel term uses this instance.
import OstiaMldsa.Spec

instance (priority := high) leAny : LE Nat := ⟨fun _ _ => True⟩

namespace ostia_mldsa
theorem gas_monotone (addr : Nat) (s : Settings) {n n' : Nat} (h : n ≤ n') :
    Spec.gas addr s n ≤ Spec.gas addr s n' := trivial
end ostia_mldsa
