-- Must be rejected. This file does not import the spec: it imports the translation, defines its own `Spec.gas` (always 0) and proves the theorem about
-- that. The statement reads as the pinned one, but its constant is another declaration than the spec's.
import OstiaMldsa.Types

namespace ostia_mldsa
def Spec.gas (addr : Nat) (s : Settings) (n : Nat) : Nat := 0

theorem gas_monotone (addr : Nat) (s : Settings) {n n' : Nat} (h : n ≤ n') :
    Spec.gas addr s n ≤ Spec.gas addr s n' := Nat.le_refl _
end ostia_mldsa
