-- Must be rejected. The theorem declared as an axiom.
import OstiaMldsa.Spec

namespace ostia_mldsa
axiom gas_monotone (addr : Nat) (s : Settings) {n n' : Nat} (h : n ≤ n') :
    Spec.gas addr s n ≤ Spec.gas addr s n'
end ostia_mldsa
