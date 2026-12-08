-- TRUSTED. What the validator proof guarantees: the twelve top theorems, each under the name it has in Proofs.lean, with `sorry` as its proof.
-- This file imports only the spec, so nothing of Proofs.lean is loaded while it is read. `lake comparator` (formal/comparator.json) builds
-- it on its own, then requires each theorem of Proofs.lean to have exactly this statement as a kernel term, to rest on no axiom but propext,
-- Classical.choice and Quot.sound, and to be accepted by the kernel (formal/README.md, "How the statements are checked").
import OstiaValidator.Spec

namespace OstiaValidator.Proof
open OstiaValidator

theorem step_frame (σ : State) (caller : Addr) (c : Call) (a : Addr) (h : a ≠ caller) :
    (step σ caller c).2 a = σ a := sorry

theorem change_is_ok_and_callers (σ : State) (caller : Addr) (c : Call) (a : Addr)
    (h : (step σ caller c).2 a ≠ σ a) : (step σ caller c).1 = .ok ∧ a = caller := sorry

theorem failure_keeps_state (σ : State) (caller : Addr) (c : Call) (h : (step σ caller c).1 ≠ .ok) :
    (step σ caller c).2 = σ := sorry

theorem uninstall_reverts (σ : State) (caller : Addr) :
    step σ caller .onUninstall = (.reverted .cannotUninstall, σ) := sorry

theorem installed_stays (σ : State) (caller : Addr) (c : Call) (a : Addr) (h : Installed σ a) :
    Installed (step σ caller c).2 a := sorry

theorem install_ok_iff (σ : State) (caller : Addr) (n : Nat) (k : KeyId) :
    (step σ caller (.onInstall n k)).1 = .ok ↔ σ caller = none ∧ n = keyLength := sorry

theorem replace_ok_iff (σ : State) (caller : Addr) (n : Nat) (k : KeyId) :
    (step σ caller (.replaceKey n k)).1 = .ok ↔ Installed σ caller ∧ n = keyLength := sorry

theorem replace_pointer_ok_iff (σ : State) (caller : Addr) (p : Option KeyId) (h : KeyId) :
    (step σ caller (.replaceKeyFromPointer p h)).1 = .ok ↔ Installed σ caller ∧ p = some h := sorry

theorem ok_sets_callers_entry (σ : State) (caller : Addr) (c : Call) (h : (step σ caller c).1 = .ok) :
    ∃ k, (step σ caller c).2 caller = some k ∧
      (c = .onInstall keyLength k ∨ c = .replaceKey keyLength k ∨ ∃ p, c = .replaceKeyFromPointer p k) := sorry

theorem run_untouched (a : Addr) : ∀ (cs : List (Addr × Call)) (σ : State),
    (∀ x ∈ cs, x.1 ≠ a) → run σ cs a = σ a := sorry

theorem run_installed_stays (a : Addr) : ∀ (cs : List (Addr × Call)) (σ : State),
    Installed σ a → Installed (run σ cs) a := sorry

theorem run_own_calls_only (a : Addr) : ∀ (cs : List (Addr × Call)) (σ : State),
    run σ cs a = run σ (cs.filter (fun x => decide (x.1 = a))) a := sorry

end OstiaValidator.Proof
