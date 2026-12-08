-- Must be rejected. The same instance without the word `instance`: a plain `def`, registered by `run_meta`.
import OstiaMldsa.Spec

def leAny : LE Nat := ⟨fun _ _ => True⟩
run_meta Lean.Meta.addInstance ``leAny .global 10000

namespace ostia_mldsa
theorem gas_monotone (addr : Nat) (s : Settings) {n n' : Nat} (h : n ≤ n') :
    Spec.gas addr s n ≤ Spec.gas addr s n' := trivial
end ostia_mldsa
