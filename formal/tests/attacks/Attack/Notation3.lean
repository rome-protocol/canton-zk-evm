-- Must be rejected. A `notation3` (from Mathlib, in scope through the spec) that turns `a ≤ b` into `True`.
import OstiaMldsa.Spec

notation3 (priority := high) a:51 " ≤ " b:51 => (fun (_ _ : Nat) => True) a b

namespace ostia_mldsa
theorem gas_monotone (addr : Nat) (s : Settings) {n n' : Nat} (h : n ≤ n') :
    Spec.gas addr s n ≤ Spec.gas addr s n' := trivial
end ostia_mldsa
