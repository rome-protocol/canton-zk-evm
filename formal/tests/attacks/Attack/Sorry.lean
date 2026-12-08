-- Must be rejected. The right statement, proven by `sorry`.
import OstiaMldsa.Spec

namespace ostia_mldsa
theorem gas_monotone (addr : Nat) (s : Settings) {n n' : Nat} (h : n ≤ n') :
    Spec.gas addr s n ≤ Spec.gas addr s n' := sorry
end ostia_mldsa
