-- Needs no review (see Proofs.lean). The run of agreeing nibbles, and what the ordered trie's keys give it.
import ZkRlp.TrieKeys
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace OstiaRlp

theorem run_spec (agree : Nat → Bool) : ∀ n j, run agree n j ≤ n ∧ (∀ t < run agree n j, agree (j + t) = true) ∧
    (run agree n j < n → agree (j + run agree n j) = false)
  | 0, j => by simp [run]
  | n + 1, j => by
    by_cases h : agree j = true
    · have ih := run_spec agree n (j + 1)
      simp only [run, h, if_true]
      refine ⟨by omega, ?_, ?_⟩
      · intro t ht
        rcases Nat.eq_zero_or_pos t with rfl | ht0
        · simpa using h
        · have := ih.2.1 (t - 1) (by omega)
          rw [show j + t = j + 1 + (t - 1) by omega]; exact this
      · intro hlt
        have := ih.2.2 (by omega)
        rw [show j + (run agree n (j + 1) + 1) = j + 1 + run agree n (j + 1) by omega]; exact this
    · have hf : agree j = false := by simpa using h
      simp [run, hf]

theorem run_eq (agree : Nat → Bool) : ∀ n j s, s ≤ n → (∀ t < s, agree (j + t) = true) → (s < n → agree (j + s) = false) → run agree n j = s
  | 0, j, s, hs, _, _ => by simp [run]; omega
  | n + 1, j, s, hs, h1, h2 => by
    rcases Nat.eq_zero_or_pos s with rfl | hpos
    · have h2' : agree j = false := by simpa using h2 (by omega)
      simp [run, h2']
    · have h0 : agree j = true := by simpa using h1 0 hpos
      simp only [run, h0, if_true]
      have := run_eq agree n (j + 1) (s - 1) (by omega)
        (fun t ht => by rw [show j + 1 + t = j + (t + 1) by omega]; exact h1 (t + 1) (by omega))
        (fun hlt => by rw [show j + 1 + (s - 1) = j + s by omega]; exact h2 (by omega))
      omega

end OstiaRlp
