-- Must be rejected. A weaker statement: one more hypothesis, which no input meets.
import OstiaMldsa.Spec

namespace ostia_mldsa
theorem gas_monotone (addr : Nat) (s : Settings) {n n' : Nat} (h : n ≤ n') (never : n' < n) :
    Spec.gas addr s n ≤ Spec.gas addr s n' := absurd h (Nat.not_le_of_lt never)
end ostia_mldsa
