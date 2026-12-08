-- Checked by the Lean kernel; no line here needs review. What is proven is stated in README.md and in the theorems below.
import OstiaValidator.Spec

namespace OstiaValidator.Proof
open OstiaValidator

/-- Every call leaves the state as it was or sets the caller's own entry. -/
theorem step_shape (σ : State) (caller : Addr) (c : Call) :
    (step σ caller c).2 = σ ∨ ∃ k, (step σ caller c).2 = σ.set caller k := by
  cases c <;> simp only [step] <;> (try split) <;> (try split) <;>
    first | exact Or.inl rfl | exact Or.inl trivial | exact Or.inr ⟨_, rfl⟩

/-- Nothing but the caller's entry changes: for every state, caller and call, every other account's entry is as it was. -/
theorem step_frame (σ : State) (caller : Addr) (c : Call) (a : Addr) (h : a ≠ caller) :
    (step σ caller c).2 a = σ a := by
  rcases step_shape σ caller c with e | ⟨k, e⟩
  · rw [e]
  · rw [e]; simp [State.set, h]

/-- A call that does not succeed leaves the whole state as it was. -/
theorem failure_keeps_state (σ : State) (caller : Addr) (c : Call) (h : (step σ caller c).1 ≠ .ok) :
    (step σ caller c).2 = σ := by
  revert h
  cases c <;> simp only [step] <;> (try split) <;> (try split) <;>
    first | exact fun _ => rfl | trivial | exact fun h => absurd rfl h

/-- A call that changes an entry succeeds, and the entry is the caller's. -/
theorem change_is_ok_and_callers (σ : State) (caller : Addr) (c : Call) (a : Addr)
    (h : (step σ caller c).2 a ≠ σ a) : (step σ caller c).1 = .ok ∧ a = caller :=
  ⟨Classical.byContradiction fun hok => h (by rw [failure_keeps_state σ caller c hok]),
   Classical.byContradiction fun hne => h (step_frame σ caller c a hne)⟩

/-- No account can remove a key: onUninstall reverts for every state and every caller. -/
theorem uninstall_reverts (σ : State) (caller : Addr) :
    step σ caller .onUninstall = (.reverted .cannotUninstall, σ) := rfl

/-- An installed key is never removed: whatever is called, an account that has a key still has one. -/
theorem installed_stays (σ : State) (caller : Addr) (c : Call) (a : Addr) (h : Installed σ a) :
    Installed (step σ caller c).2 a := by
  by_cases ha : a = caller
  · subst ha
    obtain ⟨k0, hk⟩ := h
    cases c <;> simp only [step, hk] <;> (try split) <;> simp [Installed, State.set, hk]
  · rw [Installed, step_frame σ caller c a ha]; exact h

/-- What succeeds, exactly. -/
theorem install_ok_iff (σ : State) (caller : Addr) (n : Nat) (k : KeyId) :
    (step σ caller (.onInstall n k)).1 = .ok ↔ σ caller = none ∧ n = keyLength := by
  simp only [step]; cases hs : σ caller <;> simp <;> split <;> simp_all

theorem replace_ok_iff (σ : State) (caller : Addr) (n : Nat) (k : KeyId) :
    (step σ caller (.replaceKey n k)).1 = .ok ↔ Installed σ caller ∧ n = keyLength := by
  simp only [step]; cases hs : σ caller <;> simp [Installed, hs] <;> split <;> simp_all

theorem replace_pointer_ok_iff (σ : State) (caller : Addr) (p : Option KeyId) (h : KeyId) :
    (step σ caller (.replaceKeyFromPointer p h)).1 = .ok ↔ Installed σ caller ∧ p = some h := by
  simp only [step]; cases hs : σ caller <;> simp [Installed, hs] <;> split <;> simp_all

/-- A successful install or replacement sets the caller's entry to the key given. -/
theorem ok_sets_callers_entry (σ : State) (caller : Addr) (c : Call) (h : (step σ caller c).1 = .ok) :
    ∃ k, (step σ caller c).2 caller = some k ∧
      (c = .onInstall keyLength k ∨ c = .replaceKey keyLength k ∨ ∃ p, c = .replaceKeyFromPointer p k) := by
  cases c <;> simp only [step] at h ⊢ <;> (try split at h) <;> (try split at h) <;> simp_all [State.set]

/-- Over any sequence of calls, an account whose address makes none of them keeps its entry. -/
theorem run_untouched (a : Addr) : ∀ (cs : List (Addr × Call)) (σ : State),
    (∀ x ∈ cs, x.1 ≠ a) → run σ cs a = σ a
  | [], _, _ => rfl
  | (b, c) :: cs, σ, h => by
    have hb : b ≠ a := h (b, c) (by simp)
    simp only [run]
    rw [run_untouched a cs _ (fun x hx => h x (by simp [hx])), step_frame σ b c a (Ne.symm hb)]

/-- Over any sequence of calls, an installed key stays installed. -/
theorem run_installed_stays (a : Addr) : ∀ (cs : List (Addr × Call)) (σ : State),
    Installed σ a → Installed (run σ cs) a
  | [], _, h => h
  | (b, c) :: cs, σ, h => by
    simp only [run]
    exact run_installed_stays a cs _ (installed_stays σ b c a h)

/-- A step reads only the caller's own entry. -/
theorem step_local (σ τ : State) (a : Addr) (c : Call) (h : σ a = τ a) :
    (step σ a c).1 = (step τ a c).1 ∧ (step σ a c).2 a = (step τ a c).2 a := by
  cases c <;> simp only [step, h] <;> (try split) <;> (try split) <;> simp [State.set, h]

theorem run_local (a : Addr) : ∀ (cs : List (Addr × Call)) (σ τ : State),
    (∀ x ∈ cs, x.1 = a) → σ a = τ a → run σ cs a = run τ cs a
  | [], _, _, _, h => h
  | (b, c) :: cs, σ, τ, hc, h => by
    have hb : b = a := hc (b, c) (by simp)
    subst hb
    simp only [run]
    exact run_local b cs _ _ (fun x hx => hc x (by simp [hx])) (step_local σ τ b c h).2

/-- An account's entry after any sequence of calls depends on its own calls alone: it is what the same sequence with every other
    account's calls taken out gives. -/
theorem run_own_calls_only (a : Addr) : ∀ (cs : List (Addr × Call)) (σ : State),
    run σ cs a = run σ (cs.filter (fun x => decide (x.1 = a))) a
  | [], _ => rfl
  | (b, c) :: cs, σ => by
    by_cases hb : b = a
    · subst hb
      simp only [List.filter_cons, run, decide_true, ite_true]
      exact run_own_calls_only b cs _
    · simp only [List.filter_cons, run, hb, decide_false, ite_false, Bool.false_eq_true]
      rw [run_own_calls_only a cs (step σ b c).2]
      exact run_local a _ _ _ (fun x hx => by simpa using (List.mem_filter.mp hx).2)
        (step_frame σ b c a (Ne.symm hb))

end OstiaValidator.Proof
