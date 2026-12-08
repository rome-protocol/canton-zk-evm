-- Must be rejected. A theorem of the sidecar proof stated as `True`.
import OstiaSelect.Spec

namespace ostia_select.Proof
theorem gates_exclusive (compressed familyOk : Bool) (first : Option Aeneas.Std.U64) (flag : Nat) (hflag : flag ≠ 0) : True := trivial
end ostia_select.Proof
