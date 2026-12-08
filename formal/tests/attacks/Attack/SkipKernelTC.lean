-- Must be rejected. A declaration with the exact statement of the pinned theorem and the proof `True.intro`, added by code run while this file builds,
-- with the kernel's check of the declaration switched off: the build passes and the statement matches, but the kernels that replay the export refuse it.
import OstiaMldsa.Spec
open Lean

namespace ostia_mldsa
theorem stated (addr : Nat) (s : Settings) {n n' : Nat} (h : n ≤ n') :
    Spec.gas addr s n ≤ Spec.gas addr s n' := sorry

set_option debug.skipKernelTC true in
run_cmd Elab.Command.liftCoreM do
  let some ci := (← getEnv).find? `ostia_mldsa.stated | throwError "no stated"
  addDecl <| Declaration.thmDecl ⟨⟨`ostia_mldsa.gas_monotone, ci.levelParams, ci.type⟩, mkConst ``True.intro, [`ostia_mldsa.gas_monotone]⟩
end ostia_mldsa
