-- Needs no review: what is proven is stated in Challenge.lean, which is pinned. `lake comparator` (formal/comparator.json) builds this file only in its sandbox.
import OstiaFramesProved.Model
import OstiaFramesProved.ModelPreimage
set_option linter.unusedSimpArgs false
set_option linter.unusedVariables false
set_option linter.deprecated false

namespace ostia_frames_proved.Model

/-! ## Approval -/

theorem Approval.le_refl (a : Approval) : a.le a := ⟨fun h => h, fun _ h => h⟩

theorem Approval.le_trans {a b c : Approval} (h1 : a.le b) (h2 : b.le c) : a.le c :=
  ⟨fun h => h2.1 (h1.1 h), fun p h => h2.2 p (h1.2 p h)⟩

/-- Every grant of `decideApprove`, as the conditions it was made under. -/
theorem grant_cases {cur : Approval} {i : ApproveIn} {n : Approval} {e : Nat} {inc coll : Bool}
    (h : decideApprove cur i = .grant n e inc coll) :
    (i.scope = 2 ∧ cur.senderApproved = false ∧ i.resolvedTarget = i.sender ∧ n = ⟨true, cur.payer⟩ ∧ e = 0 ∧ inc = false ∧ coll = false) ∨
    (i.scope ≠ 2 ∧ i.scope = 1 ∧ cur.payer = none ∧ cur.senderApproved = true ∧ i.maxCost ≤ i.payerBalance ∧
      n = ⟨cur.senderApproved, some i.resolvedTarget⟩ ∧ inc = true ∧ coll = true) ∨
    (i.scope ≠ 2 ∧ i.scope ≠ 1 ∧ cur.senderApproved = false ∧ cur.payer = none ∧ i.resolvedTarget = i.sender ∧ i.maxCost ≤ i.payerBalance ∧
      n = ⟨true, some i.resolvedTarget⟩ ∧ inc = true ∧ coll = true) := by
  unfold decideApprove at h
  repeat' (first | (cases h; done) | split at h)
  all_goals (injection h with h1 h2 h3 h4)
  all_goals first
    | (left; refine ⟨?_, ?_, ?_, ?_, ?_, ?_, ?_⟩ <;> first | omega | (simp_all; done))
    | (right; left; refine ⟨?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_⟩ <;> first | omega | (simp_all; done))
    | (right; right; refine ⟨?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_⟩ <;> first | omega | (simp_all; done))

/-- A grant moves the approval forward. -/
theorem approve_grant_moves_forward {cur : Approval} {i : ApproveIn} {n : Approval} {e : Nat} {inc coll : Bool}
    (h : decideApprove cur i = .grant n e inc coll) : cur.le n := by
  rcases grant_cases h with ⟨_, _, _, rfl, _⟩ | ⟨_, _, _, hs, _, rfl, _⟩ | ⟨_, _, _, _, _, _, rfl, _⟩
  · exact ⟨by intro h; simp_all, fun p hp => hp⟩
  · refine ⟨fun h => h, fun p hp => by simp_all⟩
  · refine ⟨by intro h; simp_all, fun p hp => by simp_all⟩

theorem scope_and_255 : ∀ s, s < 256 → s ≠ 0 → s &&& 255 ≠ 0 := by decide +kernel

/-- A frame with no scope bit in its flags can never be approved: `APPROVE` reverts. -/
theorem approve_needs_a_scope_bit (cur : Approval) (i : ApproveIn) (h : i.frameFlags &&& 3 = 0) : decideApprove cur i = .revert := by
  unfold decideApprove
  rw [h]
  split
  · rfl
  · split
    · rfl
    · rename_i h1 h2
      have h3 : i.scope = 0 ∨ i.scope &&& (255 - 0) ≠ 0 := by
        by_cases hz : i.scope = 0
        · exact Or.inl hz
        · exact Or.inr (scope_and_255 _ (by omega) hz)
      rw [if_pos h3]

/-- The grants that raise the sender's nonce are those that set the payer, once. -/
theorem payment_grant_sets_payer_once {cur : Approval} {i : ApproveIn} {n : Approval} {e : Nat} {coll : Bool}
    (h : decideApprove cur i = .grant n e true coll) : cur.payer = none ∧ n.payer = some i.resolvedTarget ∧ n.senderApproved = true := by
  rcases grant_cases h with ⟨_, _, _, _, _, hi, _⟩ | ⟨_, _, hp, hs, _, rfl, _⟩ | ⟨_, _, _, hp, _, _, rfl, _⟩
  · simp at hi
  · simp_all
  · simp_all

theorem other_grants_keep_payer {cur : Approval} {i : ApproveIn} {n : Approval} {e : Nat} {coll : Bool}
    (h : decideApprove cur i = .grant n e false coll) : n.payer = cur.payer := by
  rcases grant_cases h with ⟨_, _, _, rfl, _⟩ | ⟨_, _, _, _, _, _, hi, _⟩ | ⟨_, _, _, _, _, _, _, hi, _⟩
  · rfl
  · simp at hi
  · simp at hi

/-! ## The invariants of a run -/

/-- The adapter's part is what the approval says: the nonce is the start nonce, one more when there is a payer, and one more for each account the sender created; what was taken is `max_cost`
from the payer; a payer means the sender is approved. -/
def Cons (c : Ctx) (a : Approval) (w : World) : Prop :=
  (a.payer = none ∧ w.collected = none ∧ w.nonce = c.start + w.creates) ∨
  (∃ p, a.payer = some p ∧ w.collected = some (p, c.maxCost) ∧ w.nonce = c.start + 1 + w.creates ∧ a.senderApproved = true)

/-- What holds while frame `i` runs: its entry approval `e` and nonce `n0` are below every state it holds; the adapter's part follows the approval; and a frame with no scope bit never changes the approval. -/
structure FI (c : Ctx) (i : Nat) (e : Approval) (n0 : Nat) (rs : Run) : Prop where
  cur : Cons c rs.lp.approval rs.w
  held : ∀ x ∈ rs.held, Cons c x.1 x.2
  le : e.le rs.lp.approval
  heldLe : ∀ x ∈ rs.held, e.le x.1
  n : n0 ≤ rs.w.nonce
  heldN : ∀ x ∈ rs.held, n0 ≤ x.2.nonce
  inert : ∀ f, c.fl[i]? = some f → f.flags &&& 3 = 0 → rs.lp.approval = e ∧ ∀ x ∈ rs.held, x.1 = e

theorem cons_grant (c : Ctx) (cur : Approval) (w : World) (i : ApproveIn) (next : Approval) (e : Nat) (inc coll : Bool)
    (hc : Cons c cur w) (hg : decideApprove cur i = .grant next e inc coll) (hm : i.maxCost = c.maxCost) :
    Cons c next { w with nonce := w.nonce + (if inc then 1 else 0), collected := if coll then some (i.resolvedTarget, c.maxCost) else w.collected } := by
  simp only [Cons] at hc ⊢
  rcases grant_cases hg with ⟨_, _, _, rfl, _, rfl, rfl⟩ | ⟨_, _, hp, hs, _, rfl, rfl, rfl⟩ | ⟨_, _, hs, hp, _, _, rfl, rfl, rfl⟩
  · rcases hc with ⟨a, b, d⟩ | ⟨p, a, b, d, g⟩
    · left; simp_all
    · right; exact ⟨p, by simpa using a, by simpa using b, by simpa using d, rfl⟩
  · rcases hc with ⟨a, b, d⟩ | ⟨p, a, b, d, g⟩
    · right; exact ⟨i.resolvedTarget, rfl, by simp, by simp; omega, by simpa using hs⟩
    · simp_all
  · rcases hc with ⟨a, b, d⟩ | ⟨p, a, b, d, g⟩
    · right; exact ⟨i.resolvedTarget, rfl, by simp, by simp; omega, rfl⟩
    · simp_all

theorem applyEv_fi (c : Ctx) (i : Nat) (e : Approval) (n0 : Nat) (rs : Run) (ev : Ev) (h : FI c i e n0 rs) : FI c i e n0 (applyEv c i rs ev) := by
  cases ev with
  | create =>
    simp only [applyEv]
    obtain ⟨h1, h2, h3, h4, h5, h6, h7⟩ := h
    refine ⟨?_, ?_, ?_, ?_, ?_, ?_, ?_⟩
    · simp only [Cons] at h1 ⊢
      rcases h1 with ⟨a, b, d⟩ | ⟨p, a, b, d, g⟩
      · left; exact ⟨a, b, by omega⟩
      · right; exact ⟨p, a, b, by omega, g⟩
    · intro x hx
      simp only [List.mem_append, List.mem_singleton] at hx
      rcases hx with hx | rfl
      · exact h2 x hx
      · simp only [Cons] at h1 ⊢
        rcases h1 with ⟨a, b, d⟩ | ⟨p, a, b, d, g⟩
        · left; exact ⟨a, b, by omega⟩
        · right; exact ⟨p, a, b, by omega, g⟩
    · exact h3
    · intro x hx
      simp only [List.mem_append, List.mem_singleton] at hx
      rcases hx with hx | rfl
      · exact h4 x hx
      · exact h3
    · simp; omega
    · intro x hx
      simp only [List.mem_append, List.mem_singleton] at hx
      rcases hx with hx | rfl
      · exact h6 x hx
      · simp; omega
    · intro f hf hz
      obtain ⟨a, b⟩ := h7 f hf hz
      refine ⟨a, ?_⟩
      intro x hx
      simp only [List.mem_append, List.mem_singleton] at hx
      rcases hx with hx | rfl
      · exact b x hx
      · exact a
  | restore j =>
    simp only [applyEv]
    split
    · exact h
    · rename_i a w' hj
      have hm := List.mem_of_getElem? hj
      obtain ⟨h1, h2, h3, h4, h5, h6, h7⟩ := h
      refine ⟨h2 _ hm, h2, h4 _ hm, h4, h6 _ hm, h6, ?_⟩
      intro f hf hz
      have := h7 f hf hz
      exact ⟨this.2 _ hm, this.2⟩
  | approve scope address balance dead paid =>
    simp only [applyEv]
    split
    · exact h
    · rename_i f hf
      split
      · exact h
      · rename_i next extra inc coll hg
        split
        · obtain ⟨h1, h2, h3, h4, h5, h6, h7⟩ := h
          have hfw := approve_grant_moves_forward hg
          have hcg := cons_grant c _ _ _ next extra inc coll h1 hg rfl
          refine ⟨?_, ?_, ?_, ?_, ?_, ?_, ?_⟩
          · exact hcg
          · intro x hx
            simp only [List.mem_append, List.mem_singleton] at hx
            rcases hx with hx | rfl
            · exact h2 x hx
            · exact hcg
          · exact Approval.le_trans h3 hfw
          · intro x hx
            simp only [List.mem_append, List.mem_singleton] at hx
            rcases hx with hx | rfl
            · exact h4 x hx
            · exact Approval.le_trans h3 hfw
          · simp only [Loop.setApproval]; exact Nat.le_trans h5 (Nat.le_add_right _ _)
          · intro x hx
            simp only [List.mem_append, List.mem_singleton] at hx
            rcases hx with hx | rfl
            · exact h6 x hx
            · exact Nat.le_trans h5 (Nat.le_add_right _ _)
          · intro f' hf' hz
            have hff := Option.some.inj (hf.symm.trans hf')
            subst hff
            exfalso
            generalize hI : ApproveIn.mk scope address f.flags (f.resolved c.sender) c.sender balance dead c.maxCost = I at hg
            have hz' : I.frameFlags &&& 3 = 0 := by rw [← hI]; exact hz
            rw [approve_needs_a_scope_bit _ _ hz'] at hg
            cases hg
        · exact h

theorem evs_fi (c : Ctx) (i : Nat) (e : Approval) (n0 : Nat) :
    ∀ (evs : List Ev) (rs : Run), FI c i e n0 rs → FI c i e n0 (evs.foldl (applyEv c i) rs)
  | [], _, h => h
  | ev :: evs, rs, h => evs_fi c i e n0 evs _ (applyEv_fi c i e n0 rs ev h)

/-- The events change the approval, the adapter's part and what the frame holds, and nothing of the loop but the approval. -/
theorem applyEv_lp (c : Ctx) (i : Nat) (rs : Run) (ev : Ev) : ∃ a, (applyEv c i rs ev).lp = { rs.lp with approval := a } ∧
    (applyEv c i rs ev).ckW = rs.ckW ∧ (applyEv c i rs ev).entryW = rs.entryW := by
  cases ev with
  | create => exact ⟨rs.lp.approval, by simp [applyEv], by simp [applyEv], by simp [applyEv]⟩
  | restore j =>
    simp only [applyEv]
    split
    · exact ⟨rs.lp.approval, by simp, rfl, rfl⟩
    · rename_i a w' hj
      exact ⟨a, by simp [Loop.setApproval], rfl, rfl⟩
  | approve scope address balance dead paid =>
    simp only [applyEv]
    split
    · exact ⟨rs.lp.approval, by simp, rfl, rfl⟩
    · split
      · exact ⟨rs.lp.approval, by simp, rfl, rfl⟩
      · rename_i f hf x next extra inc coll hg
        split
        · exact ⟨next, by simp [Loop.setApproval], rfl, rfl⟩
        · exact ⟨rs.lp.approval, by simp, rfl, rfl⟩

theorem evs_lp (c : Ctx) (i : Nat) : ∀ (evs : List Ev) (rs : Run), ∃ a, (evs.foldl (applyEv c i) rs).lp = { rs.lp with approval := a } ∧
    (evs.foldl (applyEv c i) rs).ckW = rs.ckW ∧ (evs.foldl (applyEv c i) rs).entryW = rs.entryW
  | [], rs => ⟨rs.lp.approval, by simp, rfl, rfl⟩
  | ev :: evs, rs => by
    obtain ⟨a, h1, h2, h3⟩ := applyEv_lp c i rs ev
    obtain ⟨a', h1', h2', h3'⟩ := evs_lp c i evs (applyEv c i rs ev)
    refine ⟨a', ?_, ?_, ?_⟩
    · rw [List.foldl_cons, h1']; rw [h1]
    · rw [List.foldl_cons, h2', h2]
    · rw [List.foldl_cons, h3', h3]

theorem beginFrame_skip {fl : List Frame} {s lp : Loop} {i : Nat} (h : beginFrame fl s i = .good (.skip, lp)) :
    s.skipping = true ∧ lp.approval = s.approval ∧ lp.batchOpen = s.batchOpen := by
  unfold beginFrame at h
  split at h
  · simp at h
  · split at h
    · simp at h
    · split at h
      · simp at h
        subst h
        simp_all
      · split at h
        · simp at h
        · simp at h

theorem beginFrame_run {fl : List Frame} {s lp : Loop} {i : Nat} {b : Bool} (h : beginFrame fl s i = .good (.run b, lp)) :
    ∃ f, fl[i]? = some f ∧ i = s.done ∧ s.skipping = false ∧ (f.mode = .sender → s.approval.senderApproved = true) ∧
      b = (atomicFlag f.flags && !s.batchOpen) ∧
      lp = { s with entry := s.approval, batchOpen := s.batchOpen || b, batchFirst := if b then i else s.batchFirst } := by
  unfold beginFrame at h
  split at h
  · simp at h
  · rename_i f hf
    split at h
    · simp at h
    · rename_i hi
      split at h
      · simp at h
      · rename_i hs
        split at h
        · simp at h
        · rename_i hm
          cases h
          refine ⟨f, hf, by omega, by simpa using hs, ?_, rfl, rfl⟩
          intro hmode
          cases hb : s.approval.senderApproved
          · exact absurd ⟨hmode, hb⟩ hm
          · rfl

theorem endFrame_good {fl : List Frame} {s : Loop} {i : Nat} {ok : Bool} {gas : Nat} {x : End} {lp' : Loop}
    (h : endFrame fl s i ok gas = .good (x, lp')) :
    ∃ f, fl[i]? = some f ∧ i = s.done ∧ lp'.done = s.done + 1 ∧
      (ok = true → x = .cont ∧ lp'.approval = s.approval ∧ (lp'.batchOpen = true → s.batchOpen = true ∧ atomicFlag f.flags = true) ∧
        lp'.skipping = s.skipping) ∧
      (ok = false → f.mode ≠ .proof ∧ f.mode ≠ .verify ∧ lp'.approval = s.entry ∧ lp'.batchOpen = false ∧
        ((s.batchOpen = false ∧ x = .cont) ∨ (s.batchOpen = true ∧ ∃ k, x = .unroll k ∧ lp'.skipping = atomicFlag f.flags))) := by
  unfold endFrame at h
  split at h
  · simp at h
  · rename_i f hf
    split at h
    · simp at h
    · rename_i hi
      refine ⟨f, hf, by omega, ?_⟩
      by_cases hok : ok = false
      · simp only [hok, if_true] at h
        by_cases hp : f.mode = .proof
        · simp [hp] at h
        by_cases hv : f.mode = .verify
        · simp [hp, hv] at h
        by_cases hb : s.batchOpen = false
        · simp [hp, hv, hb] at h
          obtain ⟨rfl, rfl⟩ := h
          refine ⟨by simp, ?_, ?_⟩
          · intro h; rw [hok] at h; cases h
          · intro _
            exact ⟨hp, hv, rfl, by simp [hb], Or.inl ⟨hb, rfl⟩⟩
        · simp [hp, hv, hb] at h
          obtain ⟨rfl, rfl⟩ := h
          refine ⟨by simp, ?_, ?_⟩
          · intro h; rw [hok] at h; cases h
          · intro _
            refine ⟨hp, hv, rfl, rfl, Or.inr ⟨by simpa using hb, s.batchFirst, rfl, rfl⟩⟩
      · have hok' : ok = true := by simpa using hok
        subst hok'
        by_cases hb : s.batchOpen = false
        · simp [hb] at h
          obtain ⟨rfl, rfl⟩ := h
          refine ⟨by simp, ?_, by intro h; simp at h⟩
          intro _
          exact ⟨rfl, rfl, by intro hh; simp [hb] at hh, rfl⟩
        · by_cases hf2 : atomicFlag f.flags = true
          · simp [hb, hf2] at h
            obtain ⟨rfl, rfl⟩ := h
            refine ⟨by simp, ?_, by intro h; simp at h⟩
            intro _
            exact ⟨rfl, rfl, fun hh => ⟨by simpa using hb, hf2⟩, rfl⟩
          · simp [hb, hf2] at h
            obtain ⟨rfl, rfl⟩ := h
            refine ⟨by simp, ?_, by intro h; simp at h⟩
            intro _
            exact ⟨rfl, rfl, fun hh => by simp at hh, rfl⟩

/-- What holds between frames: the adapter's part follows the approval; an open batch has a checkpoint that does too, and its last frame carried the flag; a loop that skips has no open batch. -/
structure Inv (c : Ctx) (rs : Run) : Prop where
  cur : Cons c rs.lp.approval rs.w
  ck : rs.lp.batchOpen = true → Cons c rs.lp.approval rs.ckW ∧ ∃ j f, rs.lp.done = j + 1 ∧ c.fl[j]? = some f ∧ atomicFlag f.flags = true
  skip : rs.lp.skipping = true → rs.lp.batchOpen = false

theorem Inv_init (c : Ctx) : Inv c (Run.init c) := by
  refine ⟨Or.inl ⟨rfl, rfl, by simp [Run.init]⟩, ?_, ?_⟩
  · intro h; simp [Run.init, Loop.new] at h
  · intro h; simp [Run.init, Loop.new] at h

theorem runFrame_props (c : Ctx) (rs : Run) (i : Nat) (rep : Rep) (rs' : Run) (hns : NoScopeInBatch c.fl) (hi : Inv c rs)
    (h : runFrame c rs i rep = .good rs') :
    Inv c rs' ∧ rs.lp.approval.le rs'.lp.approval ∧ (rs.lp.batchOpen = false → rs.w.nonce ≤ rs'.w.nonce) ∧
    (rep.ok = false → (∃ b lp, beginFrame c.fl rs.lp i = .good (.run b, lp)) → rs'.lp.approval = rs.lp.approval) ∧
    (∀ lp, beginFrame c.fl rs.lp i = .good (.skip, lp) → rs'.lp.approval = rs.lp.approval ∧ rs'.w = rs.w) := by
  unfold runFrame at h
  cases hbeg : beginFrame c.fl rs.lp i with
  | bad e => rw [hbeg] at h; simp at h
  | good p =>
    obtain ⟨bg, lp⟩ := p
    cases bg with
    | skip =>
      rw [hbeg] at h
      simp only [] at h
      cases h
      obtain ⟨hs, hap, hbo⟩ := beginFrame_skip hbeg
      refine ⟨⟨?_, ?_, ?_⟩, ?_, ?_, ?_, ?_⟩
      · simp only [hap]; exact hi.cur
      · intro h1; simp only [hbo] at h1; rw [hi.skip hs] at h1; cases h1
      · intro h1; simp only [hbo]; exact hi.skip hs
      · simp only [hap]; exact Approval.le_refl _
      · intro _; exact Nat.le_refl _
      · intro _ ⟨b, lp2, h2⟩; cases h2
      · intro lp2 _; exact ⟨hap, rfl⟩
    | run openB =>
      rw [hbeg] at h
      dsimp only at h
      obtain ⟨f, hf, hdone, hskipF, hsend, hb, hlp⟩ := beginFrame_run hbeg
      have hlpa : lp.approval = rs.lp.approval := by rw [hlp]
      have hlpb : lp.batchOpen = (rs.lp.batchOpen || openB) := by rw [hlp]
      have hlpd : lp.done = rs.lp.done := by rw [hlp]
      have hlpe : lp.entry = rs.lp.approval := by rw [hlp]
      have hlps : lp.skipping = rs.lp.skipping := by rw [hlp]
      have hscope : (rs.lp.batchOpen || openB) = true → f.flags &&& 3 = 0 := by
        intro hbo
        refine hns i f hf ?_
        cases hrb : rs.lp.batchOpen
        · have : openB = true := by simpa [hrb] using hbo
          left; rw [hb] at this; simpa [hrb] using this
        · right
          obtain ⟨hck, j, g, hj, hg, hag⟩ := hi.ck hrb
          exact ⟨j, g, by omega, hg, hag⟩
      have hfi0 : FI c i rs.lp.approval rs.w.nonce
          { rs with lp := lp, entryW := rs.w, ckW := if openB then rs.w else rs.ckW, held := [(rs.lp.approval, rs.w)] } := by
        refine ⟨?_, ?_, ?_, ?_, ?_, ?_, ?_⟩
        · simp only [hlpa]; exact hi.cur
        · intro x hx; simp at hx; subst hx; exact hi.cur
        · simp only [hlpa]; exact Approval.le_refl _
        · intro x hx; simp at hx; subst hx; exact Approval.le_refl _
        · exact Nat.le_refl _
        · intro x hx; simp at hx; subst hx; exact Nat.le_refl _
        · intro f' hf' _
          exact ⟨hlpa, by intro x hx; simp at hx; subst hx; rfl⟩
      have hfi := evs_fi c i rs.lp.approval rs.w.nonce rep.evs _ hfi0
      obtain ⟨a2, hlp2, hck2, hent2⟩ := evs_lp c i rep.evs
          { rs with lp := lp, entryW := rs.w, ckW := if openB then rs.w else rs.ckW, held := [(rs.lp.approval, rs.w)] }
      generalize hr2 : List.foldl (applyEv c i) { rs with lp := lp, entryW := rs.w, ckW := if openB then rs.w else rs.ckW, held := [(rs.lp.approval, rs.w)] } rep.evs = rs2 at h hfi hlp2 hck2 hent2
      have h2a : rs2.lp.approval = a2 := by rw [hlp2]
      have h2b : rs2.lp.batchOpen = (rs.lp.batchOpen || openB) := by rw [hlp2]; exact hlpb
      have h2d : rs2.lp.done = rs.lp.done := by rw [hlp2]; exact hlpd
      have h2e : rs2.lp.entry = rs.lp.approval := by rw [hlp2]; exact hlpe
      have h2s : rs2.lp.skipping = false := by rw [hlp2]; exact hlps.trans hskipF
      have hck : rs2.ckW = if openB then rs.w else rs.ckW := hck2
      have hentW : rs2.entryW = rs.w := hent2
      have hckc : rs2.lp.batchOpen = true → Cons c rs.lp.approval rs2.ckW := by
        intro hbo
        rw [hck]
        cases hop : openB
        · show Cons c rs.lp.approval rs.ckW
          rw [h2b, hop] at hbo
          exact (hi.ck (by simpa using hbo)).1
        · show Cons c rs.lp.approval rs.w
          exact hi.cur
      cases hend : endFrame c.fl rs2.lp i rep.ok rep.gas with
      | bad e => rw [hend] at h; simp at h
      | good q =>
        obtain ⟨x, lp'⟩ := q
        rw [hend] at h
        obtain ⟨f2, hf2, hi2, hdone2, hok, hnok⟩ := endFrame_good hend
        have hff : f2 = f := Option.some.inj (hf2.symm.trans hf)
        subst hff
        cases x with
        | cont =>
          simp only [] at h
          cases h
          by_cases hr : rep.ok = true
          · obtain ⟨-, happ, hbo, hsk⟩ := hok hr
            refine ⟨⟨?_, ?_, ?_⟩, ?_, ?_, ?_, ?_⟩
            · simp only [hr, ↓reduceIte]
              show Cons c lp'.approval rs2.w
              rw [happ]; exact hfi.cur
            · intro hlb
              obtain ⟨hb2, hflag⟩ := hbo hlb
              have hz := hscope (by rw [← h2b]; exact hb2)
              have hin := hfi.inert f2 hf hz
              refine ⟨?_, i, f2, ?_, hf, hflag⟩
              · show Cons c lp'.approval rs2.ckW
                rw [happ, hin.1]; exact hckc hb2
              · show lp'.done = i + 1
                omega
            · intro hs
              have hs' : lp'.skipping = true := hs
              rw [hsk, h2s] at hs'; cases hs'
            · show rs.lp.approval.le lp'.approval
              rw [happ]; exact hfi.le
            · intro _
              simp only [hr, ↓reduceIte]
              exact hfi.n
            · intro hrf; rw [hr] at hrf; cases hrf
            · intro lp2 hs2; cases hs2
          · have hr' : rep.ok = false := by simpa using hr
            obtain ⟨-, -, happ, hbo, -⟩ := hnok hr'
            have hw : (if rep.ok = true then rs2.w else rs2.entryW) = rs.w := by rw [hr', hentW]; rfl
            refine ⟨⟨?_, ?_, ?_⟩, ?_, ?_, ?_, ?_⟩
            · show Cons c lp'.approval (if rep.ok = true then rs2.w else rs2.entryW)
              rw [hw, happ, h2e]; exact hi.cur
            · intro hlb; have hlb' : lp'.batchOpen = true := hlb
              rw [hbo] at hlb'; cases hlb'
            · intro _; exact hbo
            · show rs.lp.approval.le lp'.approval
              rw [happ, h2e]; exact Approval.le_refl _
            · intro _
              show rs.w.nonce ≤ (if rep.ok = true then rs2.w else rs2.entryW).nonce
              rw [hw]; exact Nat.le_refl _
            · intro _ _
              show lp'.approval = rs.lp.approval
              rw [happ, h2e]
            · intro lp2 hs2; cases hs2
        | unroll k =>
          simp only [] at h
          cases h
          have hr' : rep.ok = false := by
            cases hrr : rep.ok
            · rfl
            · obtain ⟨hh, -⟩ := hok hrr; cases hh
          obtain ⟨-, -, happ, hbo, hcase⟩ := hnok hr'
          have hb2 : rs2.lp.batchOpen = true := by
            rcases hcase with ⟨-, hh⟩ | ⟨hb2, -⟩
            · cases hh
            · exact hb2
          refine ⟨⟨?_, ?_, ?_⟩, ?_, ?_, ?_, ?_⟩
          · show Cons c lp'.approval rs2.ckW
            rw [happ, h2e]; exact hckc hb2
          · intro hlb; have hlb' : lp'.batchOpen = true := hlb
            rw [hbo] at hlb'; cases hlb'
          · intro _; exact hbo
          · show rs.lp.approval.le lp'.approval
            rw [happ, h2e]; exact Approval.le_refl _
          · intro hrb
            show rs.w.nonce ≤ rs2.ckW.nonce
            rw [h2b, hrb] at hb2
            cases hop : openB
            · rw [hop] at hb2; simp at hb2
            · rw [hck]; simp only [hop]; exact Nat.le_refl _
          · intro _ _
            show lp'.approval = rs.lp.approval
            rw [happ, h2e]
          · intro lp2 hs2; cases hs2

theorem runFrames_inv (c : Ctx) (hns : NoScopeInBatch c.fl) :
    ∀ (reps : List Rep) (i : Nat) (rs rs' : Run), Inv c rs → runFrames c rs i reps = .good rs' → Inv c rs'
  | [], i, rs, rs', hi, h => by
    simp only [runFrames] at h; cases h; exact hi
  | r :: rest, i, rs, rs', hi, h => by
    simp only [runFrames] at h
    cases hr : runFrame c rs i r with
    | bad e => rw [hr] at h; simp at h
    | good rs1 =>
      rw [hr] at h
      exact runFrames_inv c hns rest (i + 1) rs1 rs' (runFrame_props c rs i r rs1 hns hi hr).1 h

theorem finish_ok_iff (s : Loop) (p : Addr) : s.finish = .good p ↔ s.approval.payer = some p := by
  unfold Loop.finish
  cases h : s.approval.payer with
  | none => simp
  | some q => simp [eq_comm]

theorem finish_bad_iff (s : Loop) : s.finish = .bad .noPayer ↔ s.approval.payer = none := by
  unfold Loop.finish
  cases h : s.approval.payer with
  | none => simp
  | some q => simp

theorem checkStart_good {a b c d : Nat} {u : Unit} (h : checkStart a b c d = .good u) : a = c ∧ b = d := by
  unfold checkStart at h
  split at h
  · simp at h
  · split at h
    · simp at h
    · rename_i h1 h2
      exact ⟨by simpa using h1, by simpa using h2⟩

theorem runTx_facts (c : Ctx) (txChain txNonce chain : Nat) (reps : List Rep) (p : Addr) (rs : Run) (hns : NoScopeInBatch c.fl)
    (h : runTx c txChain txNonce chain reps = .good (p, rs)) :
    txChain = chain ∧ txNonce = c.start ∧ Inv c rs ∧ rs.lp.approval.payer = some p := by
  unfold runTx at h
  cases hc : checkStart txChain txNonce chain c.start with
  | bad e => rw [hc] at h; simp at h
  | good u =>
    rw [hc] at h
    simp only [] at h
    cases hr : runFrames c (Run.init c) 0 reps with
    | bad e => rw [hr] at h; simp at h
    | good rs1 =>
      rw [hr] at h
      simp only [] at h
      cases hf : rs1.lp.finish with
      | bad e => rw [hf] at h; simp at h
      | good q =>
        rw [hf] at h
        simp only [] at h
        injection h with h1
        injection h1 with h2 h3
        subst h2 h3
        refine ⟨?_, ?_, runFrames_inv c hns reps 0 _ _ (Inv_init c) hr, (finish_ok_iff _ _).1 hf⟩
        · exact (checkStart_good hc).1
        · exact (checkStart_good hc).2

theorem approve_event_nonce (c : Ctx) (i : Nat) (rs rs' : Run) (scope address balance : Nat) (dead paid : Bool)
    (h : rs' = applyEv c i rs (.approve scope address balance dead paid)) :
    (rs'.w.nonce = rs.w.nonce ∧ rs'.lp.approval.payer = rs.lp.approval.payer) ∨
    (rs'.w.nonce = rs.w.nonce + 1 ∧ rs.lp.approval.payer = none ∧ rs'.lp.approval.payer ≠ none) := by
  subst h
  simp only [applyEv]
  split
  · exact Or.inl ⟨rfl, rfl⟩
  · split
    · exact Or.inl ⟨rfl, rfl⟩
    · rename_i f hf x next extra inc coll hg
      split
      · cases inc
        · refine Or.inl ⟨by simp [Loop.setApproval], ?_⟩
          simp only [Loop.setApproval]
          exact other_grants_keep_payer hg
        · have := payment_grant_sets_payer_once hg
          refine Or.inr ⟨by simp [Loop.setApproval], this.1, ?_⟩
          simp [Loop.setApproval, this.2.1]
      · exact Or.inl ⟨rfl, rfl⟩

theorem sender_frame_runs_only_after_approval (c : Ctx) (rs : Run) (i : Nat) (rep : Rep) (rs' : Run) (h : runFrame c rs i rep = .good rs')
    (f : Frame) (hf : c.fl[i]? = some f) (hm : f.mode = .sender) : rs.lp.skipping = true ∨ rs.lp.approval.senderApproved = true := by
  unfold runFrame at h
  cases hbeg : beginFrame c.fl rs.lp i with
  | bad e => rw [hbeg] at h; simp at h
  | good p =>
    obtain ⟨bg, lp⟩ := p
    cases bg with
    | skip => exact Or.inl (beginFrame_skip hbeg).1
    | run openB =>
      obtain ⟨f2, hf2, -, -, hsend, -⟩ := beginFrame_run hbeg
      have : f2 = f := Option.some.inj (hf2.symm.trans hf)
      subst this
      exact Or.inr (hsend hm)

theorem sender_frame_needs_approval {fl : List Frame} {s s' : Loop} {i : Nat} {b : Bool}
    (h : beginFrame fl s i = .good (.run b, s')) (f : Frame) (hf : fl[i]? = some f) (hm : f.mode = .sender) :
    s.approval.senderApproved = true := by
  obtain ⟨f2, hf2, -, -, hsend, -⟩ := beginFrame_run h
  have : f2 = f := Option.some.inj (hf2.symm.trans hf)
  subst this
  exact hsend hm

/-- After a prefix of the frames, the next frame. -/
theorem prefix_step (c : Ctx) (hns : NoScopeInBatch c.fl) (pre : List Rep) (rs : Run) (hpre : runFrames c (Run.init c) 0 pre = .good rs)
    (rep : Rep) (rs' : Run) (h : runFrame c rs pre.length rep = .good rs') :
    Inv c rs ∧ Inv c rs' := by
  have hi := runFrames_inv c hns pre 0 _ rs (Inv_init c) hpre
  exact ⟨hi, (runFrame_props c rs pre.length rep rs' hns hi h).1⟩

/-! ## Fees, settlement, gas -/

theorem fee_budget_adds_up (a : Anchors) (mf pr b : Nat) (f : Fees) (h : feesOf a mf pr b = .good f) :
    f.required = b * a.maxGas ∧ f.maxCost = f.required + f.maxPriority ∧ f.maxCost ≤ mf := by
  unfold feesOf at h
  split at h
  · simp at h
  · split at h
    · simp at h
    · rename_i h1 h2
      cases h
      refine ⟨rfl, rfl, ?_⟩
      show b * a.maxGas + min (pr * a.maxGas) (mf - b * a.maxGas) ≤ mf
      generalize b * a.maxGas = r at *
      generalize pr * a.maxGas = q at *
      omega

theorem settle_adds_up (fs : List Frame) (used : List Nat) (a : Anchors) (mc rc base prio : Nat) (s : Settle)
    (h : settleOf fs used a mc rc base prio = .good s) : s.basePaid + s.priorityPaid + s.refund = mc := by
  unfold settleOf at h
  split at h
  · simp at h
  · dsimp only at h
    split at h
    · simp at h
    · split at h
      · simp at h
      · rename_i h1 h2 h3
        cases h
        show base * max (a.standard - leftOver fs used - min rc ((a.standard - leftOver fs used) / 5)) a.floor +
          min (prio * max (a.standard - leftOver fs used - min rc ((a.standard - leftOver fs used) / 5)) a.floor)
            (mc - base * max (a.standard - leftOver fs used - min rc ((a.standard - leftOver fs used) / 5)) a.floor) +
          (mc - base * max (a.standard - leftOver fs used - min rc ((a.standard - leftOver fs used) / 5)) a.floor -
            min (prio * max (a.standard - leftOver fs used - min rc ((a.standard - leftOver fs used) / 5)) a.floor)
              (mc - base * max (a.standard - leftOver fs used - min rc ((a.standard - leftOver fs used) / 5)) a.floor)) = mc
        generalize base * max (a.standard - leftOver fs used - min rc ((a.standard - leftOver fs used) / 5)) a.floor = r at *
        generalize prio * max (a.standard - leftOver fs used - min rc ((a.standard - leftOver fs used) / 5)) a.floor = q at *
        omega

theorem leftOver_le : ∀ (fs : List Frame) (us : List Nat), leftOver fs us ≤ (fs.map (·.execLimit)).sum
  | [], _ => by simp [leftOver]
  | f :: fs, [] => by simp [leftOver]
  | f :: fs, u :: us => by
    have := leftOver_le fs us
    simp only [leftOver, List.map_cons, List.sum_cons]
    omega

theorem tokens_le : ∀ d : List Nat, tokens d ≤ 4 * d.length
  | [] => by simp [tokens]
  | x :: xs => by
    have := tokens_le xs
    simp only [tokens, List.map_cons, List.sum_cons, List.length_cons] at this ⊢
    split <;> omega

theorem weight_le (f : Frame) : weight f ≤ 4 * f.data.length := by
  unfold weight
  have h1 := tokens_le (f.data.take 64)
  have h2 := tokens_le f.data
  have h3 : (f.data.take 64).length = min 64 f.data.length := by simp
  split <;> omega

theorem sum_weight_le : ∀ fs : List Frame, (fs.map weight).sum ≤ 4 * (fs.map (·.data.length)).sum
  | [] => by simp
  | f :: fs => by
    have := sum_weight_le fs
    have := weight_le f
    simp only [List.map_cons, List.sum_cons]
    omega

/-- The calldata floor is never below the intrinsic cost. -/
theorem intrinsic_le_floor (fs : List Frame) (sender : Addr) : intrinsic fs sender ≤ floorCost fs sender := by
  unfold intrinsic floorCost
  have := sum_weight_le fs
  omega

theorem anchors_maxGas (fs : List Frame) (sender : Addr) :
    (anchorsOf fs sender).maxGas = max (anchorsOf fs sender).standard (anchorsOf fs sender).floor := rfl

theorem gas_used_at_least_intrinsic (fs : List Frame) (sender : Addr) (used : List Nat) (mc rc base prio : Nat) (s : Settle)
    (h : settleOf fs used (anchorsOf fs sender) mc rc base prio = .good s) :
    intrinsic fs sender ≤ s.gasUsed ∧ s.gasUsed ≤ (anchorsOf fs sender).maxGas := by
  unfold settleOf at h
  split at h
  · simp at h
  · dsimp only at h
    split at h
    · simp at h
    · split at h
      · simp at h
      · cases h
        refine ⟨?_, ?_⟩
        · show intrinsic fs sender ≤ max _ (anchorsOf fs sender).floor
          have := intrinsic_le_floor fs sender
          exact Nat.le_trans this (Nat.le_max_right _ _)
        · show max _ (anchorsOf fs sender).floor ≤ (anchorsOf fs sender).maxGas
          rw [anchors_maxGas]
          simp only [anchorsOf]
          omega

theorem settle_never_overflows (fs : List Frame) (sender : Addr) (used : List Nat) (mf pr base rc : Nat) (f : Fees)
    (hl : used.length = fs.length) (hf : feesOf (anchorsOf fs sender) mf pr base = .good f) :
    ∃ s, settleOf fs used (anchorsOf fs sender) f.maxCost rc base pr = .good s := by
  obtain ⟨h1, h2, h3⟩ := fee_budget_adds_up _ _ _ _ _ hf
  have hl2 := leftOver_le fs used
  unfold settleOf
  rw [if_neg (by omega)]
  have hs : ¬ (anchorsOf fs sender).standard < leftOver fs used := by
    simp only [anchorsOf]; omega
  rw [if_neg hs]
  have hb : ¬ f.maxCost < base * max ((anchorsOf fs sender).standard - leftOver fs used -
      min rc (((anchorsOf fs sender).standard - leftOver fs used) / 5)) (anchorsOf fs sender).floor := by
    have hle : max ((anchorsOf fs sender).standard - leftOver fs used - min rc (((anchorsOf fs sender).standard - leftOver fs used) / 5))
        (anchorsOf fs sender).floor ≤ (anchorsOf fs sender).maxGas := by
      rw [anchors_maxGas]; simp only [anchorsOf]; omega
    have := Nat.mul_le_mul_left base hle
    omega
  rw [if_neg hb]
  exact ⟨_, rfl⟩

/-- Nothing wraps once the anchors fit 64 bits and the fee fields 256: every amount of the settlement does. -/
theorem settle_fits_machine_words (fs : List Frame) (sender : Addr) (used : List Nat) (mf pr base rc : Nat) (f : Fees) (s : Settle)
    (hg : fitsU64 (anchorsOf fs sender).maxGas) (hmf : fitsU256 mf)
    (hf : feesOf (anchorsOf fs sender) mf pr base = .good f)
    (hs : settleOf fs used (anchorsOf fs sender) f.maxCost rc base pr = .good s) :
    fitsU64 s.gasUsed ∧ fitsU64 s.unused ∧ fitsU256 f.maxCost ∧ fitsU256 s.basePaid ∧ fitsU256 s.priorityPaid ∧ fitsU256 s.refund := by
  unfold fitsU64 fitsU256 at *
  obtain ⟨h1, h2, h3⟩ := fee_budget_adds_up _ _ _ _ _ hf
  obtain ⟨-, hle⟩ := gas_used_at_least_intrinsic fs sender used _ rc base pr s hs
  have hsum := settle_adds_up _ _ _ _ _ _ _ _ hs
  have hun : s.unused ≤ (anchorsOf fs sender).standard := by
    unfold settleOf at hs
    split at hs
    · simp at hs
    · dsimp only at hs
      split at hs
      · simp at hs
      · rename_i _ hh
        split at hs
        · simp at hs
        · cases hs; show leftOver fs used ≤ _; omega
  have : (anchorsOf fs sender).standard ≤ (anchorsOf fs sender).maxGas := by
    rw [anchors_maxGas]; exact Nat.le_max_left _ _
  refine ⟨by omega, by omega, by omega, by omega, by omega, by omega⟩

theorem only_the_payer_is_charged (fs : List Frame) (sender : Addr) (start txChain txNonce chain maxFee prio base rc : Nat) (reps : List Rep)
    (p : Addr) (rs : Run) (s : Settle) (hns : NoScopeInBatch fs)
    (h : runWhole fs sender start txChain txNonce chain maxFee prio base rc reps = .good (p, rs, s)) :
    (∀ a, a ≠ p → ledger (.good (p, rs, s)) a = 0) ∧ ledger (.good (p, rs, s)) p = s.basePaid + s.priorityPaid ∧
      s.basePaid + s.priorityPaid ≤ maxFee := by
  unfold runWhole at h
  cases hf : feesOf (anchorsOf fs sender) maxFee prio base with
  | bad e => rw [hf] at h; simp at h
  | good f =>
    rw [hf] at h
    simp only [] at h
    cases ht : runTx ⟨fs, sender, f.maxCost, start⟩ txChain txNonce chain reps with
    | bad e => rw [ht] at h; simp at h
    | good q =>
      obtain ⟨p1, rs1⟩ := q
      rw [ht] at h
      simp only [] at h
      cases hs : settleOf fs (rs1.lp.used.map (·.2)) (anchorsOf fs sender) f.maxCost rc base prio with
      | bad e => rw [hs] at h; simp at h
      | good s1 =>
        rw [hs] at h
        simp only [] at h
        injection h with h1
        injection h1 with h2 h3
        injection h3 with h4 h5
        subst h2 h4 h5
        obtain ⟨-, -, hinv, hpay⟩ := runTx_facts _ _ _ _ _ _ _ hns ht
        have hc := hinv.cur
        simp only [Cons] at hc
        have hcol : rs1.w.collected = some (p1, f.maxCost) := by
          rcases hc with ⟨h1, -⟩ | ⟨q, h1, h2, -⟩
          · rw [hpay] at h1; cases h1
          · rw [hpay] at h1; cases h1; exact h2
        have hsum := settle_adds_up _ _ _ _ _ _ _ _ hs
        obtain ⟨-, -, hle⟩ := fee_budget_adds_up _ _ _ _ _ hf
        have hl : ∀ a, ledger (.good (p1, rs1, s1)) a = charged rs1.w.collected s1.refund a := fun a => rfl
        refine ⟨?_, ?_, by omega⟩
        · intro a ha
          rw [hl, hcol]; simp [charged, ha]
        · rw [hl, hcol]; simp [charged]; omega

theorem invalid_moves_no_value (fs : List Frame) (sender : Addr) (start txChain txNonce chain maxFee prio base rc : Nat) (reps : List Rep) (e : Err)
    (h : runWhole fs sender start txChain txNonce chain maxFee prio base rc reps = .bad e) :
    ledger (runWhole fs sender start txChain txNonce chain maxFee prio base rc reps) = fun _ => 0 := by
  rw [h]; rfl

/-! ## L2c, L2e and the rest of the statements that are not about the whole run -/

theorem wordAt_of_le (data : List Nat) (at_ : Nat) (h : at_ + 32 ≤ data.length) : wordAt data at_ = (data.drop at_).take 32 := by
  unfold wordAt
  have : ((data.drop at_).take 32).length = 32 := by simp; omega
  simp [this]

theorem check_claim_iff {I : Type} (k : Crypto I) (v : Scheme I) (key msg proof : List Nat) (ga g : Nat) :
    checkClaim k v key msg proof ga g = true ↔
      proof.length = v.keyLen + v.sigLen ∧ g ≤ ga ∧ k.keccak (proof.take v.keyLen) = key ∧
        k.verify v.id (proof.take v.keyLen) (proof.drop v.keyLen) msg = true := by
  unfold checkClaim
  simp only [Bool.and_eq_true, decide_eq_true_eq]
  constructor
  · rintro ⟨⟨⟨h1, h2⟩, h3⟩, h4⟩; exact ⟨h1, h2, h3, h4⟩
  · rintro ⟨h1, h2, h3, h4⟩; exact ⟨⟨⟨h1, h2⟩, h3⟩, h4⟩

theorem verify_claim_iff {I : Type} (k : Crypto I) (v : Scheme I) (input : List Nat) (ga g : Nat) :
    verifyClaim k v input ga g = true ↔
      input.length = 64 + (v.keyLen + v.sigLen) ∧ g ≤ ga ∧ k.keccak ((input.drop 64).take v.keyLen) = input.take 32 ∧
        k.verify v.id ((input.drop 64).take v.keyLen) ((input.drop 64).drop v.keyLen) ((input.drop 32).take 32) = true := by
  unfold verifyClaim
  simp only [Bool.and_eq_true, decide_eq_true_eq]
  constructor
  · rintro ⟨h64, hc⟩
    obtain ⟨h1, h2, h3, h4⟩ := (check_claim_iff _ _ _ _ _ _ _).1 hc
    have e0 : wordAt input 0 = input.take 32 := by
      rw [wordAt_of_le input 0 (by omega)]; simp
    have e32 : wordAt input 32 = (input.drop 32).take 32 := wordAt_of_le input 32 (by omega)
    rw [e0] at h3
    rw [e32] at h4
    simp only [List.length_drop] at h1
    exact ⟨by omega, h2, h3, h4⟩
  · rintro ⟨h1, h2, h3, h4⟩
    have hl : 64 + (v.keyLen + v.sigLen) ≥ 64 := by omega
    have h64 : 64 ≤ input.length := by omega
    refine ⟨h64, (check_claim_iff _ _ _ _ _ _ _).2 ⟨?_, h2, ?_, ?_⟩⟩
    · simp only [List.length_drop]; omega
    · rw [wordAt_of_le input 0 (by omega)]; simpa using h3
    · rw [wordAt_of_le input 32 (by omega)]
      exact h4

theorem preimage_is_injective_on_covered_fields (t t' : Tx) (hw : t.covered.Wf) (hw' : t'.covered.Wf) (h : preimage t = preimage t') :
    t.covered = t'.covered :=
  sigPiecesC_inj _ _ hw hw' h

theorem preimage_ignores_proof_bytes (t t' : Tx) (h : t.covered = t'.covered) : preimage t = preimage t' := by
  unfold preimage sigPieces; rw [h]

theorem sig_hash_binds_every_covered_field (H : List Nat → List Nat) (t t' : Tx) (hw : t.covered.Wf) (hw' : t'.covered.Wf)
    (h : sigHash H t = sigHash H t') : t.covered = t'.covered ∨ CollisionIn H (preimage t) (preimage t') := by
  by_cases he : preimage t = preimage t'
  · exact Or.inl (preimage_is_injective_on_covered_fields t t' hw hw' he)
  · exact Or.inr ⟨he, h⟩

/-- The premise is a statement about two inputs: it is false for an injective hash and true for a constant one. -/
theorem collision_premise_is_neither_empty_nor_always_true :
    (∃ H : List Nat → List Nat, ∀ a b, ¬ CollisionIn H a b) ∧ (∃ (H : List Nat → List Nat) (a b : List Nat), CollisionIn H a b) :=
  ⟨⟨id, fun a b h => h.1 h.2⟩, ⟨fun _ => [], [0], [1], by simp [CollisionIn]⟩⟩

/-! ## The statements about a run, after any prefix of its frames -/

theorem approval_moves_forward (c : Ctx) (hns : NoScopeInBatch c.fl) (pre : List Rep) (rs : Run)
    (hpre : runFrames c (Run.init c) 0 pre = .good rs) (rep : Rep) (rs' : Run) (h : runFrame c rs pre.length rep = .good rs') :
    rs.lp.approval.le rs'.lp.approval :=
  (runFrame_props c rs pre.length rep rs' hns (runFrames_inv c hns pre 0 _ rs (Inv_init c) hpre) h).2.1

theorem payer_never_changes (c : Ctx) (hns : NoScopeInBatch c.fl) (pre : List Rep) (rs : Run)
    (hpre : runFrames c (Run.init c) 0 pre = .good rs) (rep : Rep) (rs' : Run) (h : runFrame c rs pre.length rep = .good rs')
    (p : Addr) (hp : rs.lp.approval.payer = some p) : rs'.lp.approval.payer = some p :=
  (approval_moves_forward c hns pre rs hpre rep rs' h).2 p hp

theorem failed_frame_takes_its_approval (c : Ctx) (hns : NoScopeInBatch c.fl) (pre : List Rep) (rs : Run)
    (hpre : runFrames c (Run.init c) 0 pre = .good rs) (rep : Rep) (rs' : Run) (h : runFrame c rs pre.length rep = .good rs')
    (hok : rep.ok = false) (hrun : ∃ b lp, beginFrame c.fl rs.lp pre.length = .good (.run b, lp)) :
    rs'.lp.approval = rs.lp.approval :=
  (runFrame_props c rs pre.length rep rs' hns (runFrames_inv c hns pre 0 _ rs (Inv_init c) hpre) h).2.2.2.1 hok hrun

theorem skipped_frame_changes_nothing (c : Ctx) (hns : NoScopeInBatch c.fl) (pre : List Rep) (rs : Run)
    (hpre : runFrames c (Run.init c) 0 pre = .good rs) (rep : Rep) (rs' : Run) (h : runFrame c rs pre.length rep = .good rs')
    (lp : Loop) (hs : beginFrame c.fl rs.lp pre.length = .good (.skip, lp)) :
    rs'.lp.approval = rs.lp.approval ∧ rs'.w = rs.w :=
  (runFrame_props c rs pre.length rep rs' hns (runFrames_inv c hns pre 0 _ rs (Inv_init c) hpre) h).2.2.2.2 lp hs

theorem nonce_does_not_fall_outside_a_batch (c : Ctx) (hns : NoScopeInBatch c.fl) (pre : List Rep) (rs : Run)
    (hpre : runFrames c (Run.init c) 0 pre = .good rs) (rep : Rep) (rs' : Run) (h : runFrame c rs pre.length rep = .good rs')
    (hb : rs.lp.batchOpen = false) : rs.w.nonce ≤ rs'.w.nonce :=
  (runFrame_props c rs pre.length rep rs' hns (runFrames_inv c hns pre 0 _ rs (Inv_init c) hpre) h).2.2.1 hb

theorem nonce_never_below_start (c : Ctx) (hns : NoScopeInBatch c.fl) (reps : List Rep) (rs : Run)
    (h : runFrames c (Run.init c) 0 reps = .good rs) : c.start ≤ rs.w.nonce := by
  have hc := (runFrames_inv c hns reps 0 _ rs (Inv_init c) h).cur
  simp only [Cons] at hc
  rcases hc with ⟨-, -, h3⟩ | ⟨p, -, -, h3, -⟩ <;> omega

theorem valid_tx_has_exactly_one_payer (c : Ctx) (txChain txNonce chain : Nat) (reps : List Rep) (p : Addr) (rs : Run)
    (hns : NoScopeInBatch c.fl) (h : runTx c txChain txNonce chain reps = .good (p, rs)) :
    txChain = chain ∧ txNonce = c.start ∧ rs.lp.approval.payer = some p ∧ rs.lp.approval.senderApproved = true ∧
      rs.w.collected = some (p, c.maxCost) ∧ rs.w.nonce = c.start + 1 + rs.w.creates := by
  obtain ⟨h1, h2, hinv, hpay⟩ := runTx_facts c txChain txNonce chain reps p rs hns h
  have hc := hinv.cur
  simp only [Cons] at hc
  rcases hc with ⟨h3, -⟩ | ⟨q, h3, h4, h5, h6⟩
  · rw [hpay] at h3; cases h3
  · rw [hpay] at h3; cases h3
    exact ⟨h1, h2, hpay, h6, h4, h5⟩

theorem deploy_nonce_zero_one_two (c : Ctx) (txChain txNonce chain : Nat) (reps : List Rep) (p : Addr) (rs : Run)
    (hns : NoScopeInBatch c.fl) (h : runTx c txChain txNonce chain reps = .good (p, rs)) (hs : c.start = 0) (hc : rs.w.creates = 1) :
    txNonce = 0 ∧ rs.w.nonce = 2 := by
  obtain ⟨-, h2, -, -, -, h6⟩ := valid_tx_has_exactly_one_payer c txChain txNonce chain reps p rs hns h
  omega

theorem signed_transaction_is_included_once (c : Ctx) (txChain txNonce chain : Nat) (reps : List Rep) (p : Addr) (rs : Run)
    (hns : NoScopeInBatch c.fl) (h : runTx c txChain txNonce chain reps = .good (p, rs)) (chain' : Nat) :
    ∃ e, checkStart txChain txNonce chain' rs.w.nonce = .bad e := by
  obtain ⟨-, h2, -, -, -, h6⟩ := valid_tx_has_exactly_one_payer c txChain txNonce chain reps p rs hns h
  unfold checkStart
  by_cases hc : txChain ≠ chain'
  · exact ⟨.wrongChainId, by simp [hc]⟩
  · refine ⟨.wrongNonce, ?_⟩
    have : txNonce ≠ rs.w.nonce := by omega
    simp [hc, this]

theorem start_check_iff (a b c d : Nat) : checkStart a b c d = .good () ↔ a = c ∧ b = d := by
  unfold checkStart
  by_cases h1 : a ≠ c
  · simp [h1]
  · by_cases h2 : b ≠ d
    · simp [h1, h2]
    · simp at h1 h2
      simp [h1, h2]

end ostia_frames_proved.Model
