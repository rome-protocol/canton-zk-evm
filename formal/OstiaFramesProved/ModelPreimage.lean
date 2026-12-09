-- Needs no review: what is proven is stated in Challenge.lean, which is pinned. The proof that the signature hash's preimage is injective on every field it covers.
import OstiaFramesProved.Model
set_option linter.unusedSimpArgs false
set_option linter.unusedVariables false
set_option linter.deprecated false
set_option linter.unnecessarySimpa false

namespace ostia_frames_proved.Model

/-! ## Numbers as bytes -/

theorem leDigits_eq (n : Nat) : leDigits n = if n = 0 then [] else (n % 256) :: leDigits (n / 256) := by
  rw [leDigits]
  by_cases h : n = 0 <;> simp [h]

theorem ofLE_leDigits : ∀ n : Nat, ofLE (leDigits n) = n := by
  intro n
  induction n using Nat.strongRecOn with
  | _ n ih =>
    rw [leDigits_eq]
    by_cases h : n = 0
    · simp [h, ofLE]
    · simp only [h, if_false, ofLE]
      have := ih (n / 256) (by omega)
      omega

theorem leDigits_length_le : ∀ (m n : Nat), n < 256 ^ m → (leDigits n).length ≤ m := by
  intro m
  induction m with
  | zero =>
    intro n hn
    have : n = 0 := by simpa using hn
    subst this; simp [leDigits_eq]
  | succ m ih =>
    intro n hn
    rw [leDigits_eq]
    by_cases h : n = 0
    · simp [h]
    · simp only [h, if_false, List.length_cons]
      have := ih (n / 256) (by
        rw [Nat.pow_succ] at hn
        omega)
      omega

theorem leDigits_ne_nil {n : Nat} (h : n ≠ 0) : leDigits n ≠ [] := by
  rw [leDigits_eq]; simp [h]

theorem be_inj {a b : Nat} (h : be a = be b) : a = b := by
  have h1 : leDigits a = leDigits b := List.reverse_inj.1 (by simpa [be] using h)
  rw [← ofLE_leDigits a, ← ofLE_leDigits b, h1]

theorem be_length_le {n m : Nat} (h : n < 256 ^ m) : (be n).length ≤ m := by
  simpa [be] using leDigits_length_le m n h

theorem be_ne_nil {n : Nat} (h : n ≠ 0) : be n ≠ [] := by
  simp [be]; exact leDigits_ne_nil h

theorem leFixed_length : ∀ k n, (leFixed k n).length = k
  | 0, _ => rfl
  | k + 1, n => by simp [leFixed, leFixed_length k]

theorem ofLE_leFixed : ∀ k n, ofLE (leFixed k n) = n % 256 ^ k
  | 0, n => by simp [leFixed, ofLE, Nat.mod_one]
  | k + 1, n => by
    simp only [leFixed, ofLE, ofLE_leFixed k]
    rw [Nat.pow_succ, Nat.mul_comm (256 ^ k) 256, Nat.mod_mul]

theorem addrBytes_length (a : Addr) : (addrBytes a).length = 20 := by
  simp [addrBytes, leFixed_length]

theorem addrBytes_inj {a b : Addr} (ha : a < 2 ^ 160) (hb : b < 2 ^ 160) (h : addrBytes a = addrBytes b) : a = b := by
  have h1 : leFixed 20 a = leFixed 20 b := List.reverse_inj.1 (by simpa [addrBytes] using h)
  have h2 : a % 256 ^ 20 = b % 256 ^ 20 := by rw [← ofLE_leFixed, ← ofLE_leFixed, h1]
  have h3 : (256 : Nat) ^ 20 = 2 ^ 160 := by decide
  rw [h3, Nat.mod_eq_of_lt ha, Nat.mod_eq_of_lt hb] at h2
  exact h2

/-! ## RLP headers, strings and lists are prefix codes -/

theorem header_cons (base len : Nat) : ∃ h t, header base len = h :: t ∧ base ≤ h := by
  unfold header; split
  · exact ⟨_, _, rfl, by omega⟩
  · exact ⟨_, _, rfl, by omega⟩

theorem header_first_le (base len : Nat) (hl : len < 2 ^ 64) : ∃ h t, header base len = h :: t ∧ h ≤ base + 63 := by
  unfold header; split
  · exact ⟨_, _, rfl, by omega⟩
  · rename_i hh
    have h8 : len < 256 ^ 8 := by
      have : (256 : Nat) ^ 8 = 2 ^ 64 := by decide
      omega
    have := be_length_le h8
    exact ⟨_, _, rfl, by omega⟩

theorem header_pc {base l1 l2 : Nat} {r1 r2 : List Nat} (h : header base l1 ++ r1 = header base l2 ++ r2) : l1 = l2 ∧ r1 = r2 := by
  unfold header at h
  by_cases a : l1 < 56 <;> by_cases b : l2 < 56
  · rw [if_pos a, if_pos b] at h
    simp only [List.cons_append, List.nil_append, List.cons.injEq] at h
    exact ⟨by omega, h.2⟩
  · rw [if_pos a, if_neg b] at h
    simp only [List.cons_append, List.nil_append, List.cons.injEq] at h
    have := be_ne_nil (n := l2) (by omega)
    have h1 : 1 ≤ (be l2).length := by
      cases hh : be l2 with
      | nil => exact absurd hh this
      | cons x xs => simp
    omega
  · rw [if_neg a, if_pos b] at h
    simp only [List.cons_append, List.nil_append, List.cons.injEq] at h
    have := be_ne_nil (n := l1) (by omega)
    have h1 : 1 ≤ (be l1).length := by
      cases hh : be l1 with
      | nil => exact absurd hh this
      | cons x xs => simp
    omega
  · rw [if_neg a, if_neg b] at h
    simp only [List.cons_append, List.cons.injEq] at h
    obtain ⟨h1, h2⟩ := h
    have hl : (be l1).length = (be l2).length := by omega
    obtain ⟨h3, h4⟩ := List.append_inj h2 hl
    exact ⟨be_inj h3, h4⟩

theorem single_eq {a : List Nat} (h : isSingle a = true) : ∃ x, a = [x] ∧ x < 128 := by
  cases a with
  | nil => simp [isSingle] at h
  | cons x xs =>
    cases xs with
    | nil => exact ⟨x, rfl, by simpa [isSingle] using h⟩
    | cons y ys => simp [isSingle] at h

theorem rlpStr_pc {a b : List Nat} {r r' : List Nat} (h : rlpStr a ++ r = rlpStr b ++ r') : a = b ∧ r = r' := by
  unfold rlpStr bytesHead at h
  by_cases ha : isSingle a = true <;> by_cases hb : isSingle b = true
  · obtain ⟨x, rfl, hx⟩ := single_eq ha
    obtain ⟨y, rfl, hy⟩ := single_eq hb
    rw [if_pos ha, if_pos hb] at h
    simp only [List.nil_append, List.cons_append, List.cons.injEq] at h
    exact ⟨by rw [h.1], h.2⟩
  · obtain ⟨x, rfl, hx⟩ := single_eq ha
    rw [if_pos ha, if_neg hb] at h
    obtain ⟨hd, t, ht, hge⟩ := header_cons 128 b.length
    rw [ht] at h
    simp only [List.nil_append, List.cons_append, List.cons.injEq] at h
    omega
  · obtain ⟨y, rfl, hy⟩ := single_eq hb
    rw [if_neg ha, if_pos hb] at h
    obtain ⟨hd, t, ht, hge⟩ := header_cons 128 a.length
    rw [ht] at h
    simp only [List.nil_append, List.cons_append, List.cons.injEq] at h
    omega
  · rw [if_neg ha, if_neg hb] at h
    simp only [List.append_assoc] at h
    obtain ⟨h1, h2⟩ := header_pc h
    obtain ⟨h3, h4⟩ := List.append_inj h2 h1
    exact ⟨h3, h4⟩

theorem rlpList_pc {p q r r' : List Nat} (h : rlpList p ++ r = rlpList q ++ r') : p = q ∧ r = r' := by
  unfold rlpList at h
  simp only [List.append_assoc] at h
  obtain ⟨h1, h2⟩ := header_pc h
  exact List.append_inj h2 h1

/-- A string's encoding starts below 0xc0, a list's at 0xc0 or above: the two are never confused. -/
theorem rlpStr_first_lt (a : List Nat) (ha : a.length < 2 ^ 64) : ∃ h t, rlpStr a = h :: t ∧ h < 192 := by
  unfold rlpStr bytesHead
  by_cases hs : isSingle a = true
  · obtain ⟨x, rfl, hx⟩ := single_eq hs
    rw [if_pos hs]
    exact ⟨x, [], rfl, by omega⟩
  · rw [if_neg hs]
    obtain ⟨h, t, ht, hle⟩ := header_first_le 128 a.length ha
    rw [ht]
    exact ⟨h, t ++ a, rfl, by omega⟩

theorem rlpList_first_ge (p : List Nat) : ∃ h t, rlpList p = h :: t ∧ 192 ≤ h := by
  unfold rlpList
  obtain ⟨h, t, ht, hge⟩ := header_cons 192 p.length
  rw [ht]
  exact ⟨h, t ++ p, rfl, hge⟩

theorem uint_pc {x y : Nat} {r r' : List Nat} (h : uint x ++ r = uint y ++ r') : x = y ∧ r = r' := by
  unfold uint at h
  obtain ⟨h1, h2⟩ := rlpStr_pc h
  exact ⟨be_inj h1, h2⟩

theorem addr_pc {a b : Addr} (ha : a < 2 ^ 160) (hb : b < 2 ^ 160) {r r' : List Nat}
    (h : (0x94 :: addrBytes a) ++ r = (0x94 :: addrBytes b) ++ r') : a = b ∧ r = r' := by
  simp only [List.cons_append, List.cons.injEq, true_and] at h
  have hl : (addrBytes a).length = (addrBytes b).length := by rw [addrBytes_length, addrBytes_length]
  obtain ⟨h1, h2⟩ := List.append_inj h hl
  exact ⟨addrBytes_inj ha hb h1, h2⟩

/-! ## A frame -/

/-- What follows a frame's value: the data, or for a proof frame `[claim, len(proof)]`. -/
def dataPart : Covered → List Nat
  | .plain d => rlpStr d
  | .claim c r => rlpList (rlpStr c ++ uint r)

theorem frameBytes_eq (f : CFrame) : piecesBytes (framePieces f) = rlpList (f.front ++ dataPart f.2.2.2.2.2.2) := by
  unfold framePieces piecesBytes
  obtain ⟨m, fl, tg, ex, st, v, cv⟩ := f
  cases cv with
  | plain d =>
    simp only [dataPart, rlpList, rlpStr, CFrame.payload, List.length_append, List.append_nil, List.append_assoc, Nat.add_assoc]
  | claim c r =>
    simp only [dataPart, rlpList, rlpStr, CFrame.payload, CFrame.inner, List.length_append, List.append_nil, List.append_assoc, Nat.add_assoc]

theorem target_pc {a b : Option Addr} (ha : ∀ x, a = some x → x < 2 ^ 160) (hb : ∀ x, b = some x → x < 2 ^ 160) {r r' : List Nat}
    (h : targetBytes a ++ r = targetBytes b ++ r') : a = b ∧ r = r' := by
  cases a with
  | none =>
    cases b with
    | none => simpa [targetBytes] using h
    | some y => simp [targetBytes] at h
  | some x =>
    cases b with
    | none => simp [targetBytes] at h
    | some y =>
      obtain ⟨h1, h2⟩ := addr_pc (ha x rfl) (hb y rfl) h
      exact ⟨by rw [h1], h2⟩

def CovOk : Covered → Prop
  | .plain d => d.length < 2 ^ 64
  | .claim _ _ => True

theorem cov_pc {c c' : Covered} (hc : CovOk c) (hc' : CovOk c') {r r' : List Nat} (h : dataPart c ++ r = dataPart c' ++ r') :
    c = c' ∧ r = r' := by
  cases c with
  | plain d =>
    cases c' with
    | plain d' =>
      obtain ⟨h1, h2⟩ := rlpStr_pc h
      exact ⟨by rw [h1], h2⟩
    | claim c2 r2 =>
      exfalso
      simp only [dataPart] at h
      obtain ⟨x, t, hx, hlt⟩ := rlpStr_first_lt d hc
      obtain ⟨y, u, hy, hge⟩ := rlpList_first_ge (rlpStr c2 ++ uint r2)
      rw [hx, hy] at h
      simp only [List.cons_append, List.cons.injEq] at h
      omega
  | claim c1 r1 =>
    cases c' with
    | plain d' =>
      exfalso
      simp only [dataPart] at h
      obtain ⟨x, t, hx, hlt⟩ := rlpStr_first_lt d' hc'
      obtain ⟨y, u, hy, hge⟩ := rlpList_first_ge (rlpStr c1 ++ uint r1)
      rw [hx, hy] at h
      simp only [List.cons_append, List.cons.injEq] at h
      omega
    | claim c2 r2 =>
      simp only [dataPart] at h
      obtain ⟨h1, h2⟩ := rlpList_pc h
      obtain ⟨h3, h4⟩ := rlpStr_pc h1
      have := uint_pc (r := []) (r' := []) (by simpa using h4)
      exact ⟨by rw [h3, this.1], h2⟩

theorem encFrame_inj {f f' : CFrame} (hf : f.Wf) (hf' : f'.Wf) {r r' : List Nat}
    (h : (f.front ++ dataPart f.2.2.2.2.2.2) ++ r = (f'.front ++ dataPart f'.2.2.2.2.2.2) ++ r') : f = f' ∧ r = r' := by
  obtain ⟨m, fl, tg, ex, st, v, cv⟩ := f
  obtain ⟨m', fl', tg', ex', st', v', cv'⟩ := f'
  have hcov : CovOk cv := by
    have h7 := hf.2
    cases cv <;> simpa [CovOk] using h7
  have hcov' : CovOk cv' := by
    have h7 := hf'.2
    cases cv' <;> simpa [CovOk] using h7
  have htg := hf.1
  have htg' := hf'.1
  simp only [CFrame.front, List.append_assoc] at h
  obtain ⟨e1, h1⟩ := uint_pc h
  obtain ⟨e2, h2⟩ := uint_pc h1
  obtain ⟨e3, h3⟩ := target_pc htg htg' h2
  obtain ⟨hl, h4⟩ := rlpList_pc h3
  obtain ⟨e4, hl3⟩ := uint_pc (r := uint st) (r' := uint st') hl
  have e5 := uint_pc (r := []) (r' := []) (by simpa using hl3)
  obtain ⟨e6, h5⟩ := uint_pc h4
  obtain ⟨e7, h6⟩ := cov_pc hcov hcov' h5
  subst e1 e2 e3 e4 e6 e7
  have e8 := e5.1
  subst e8
  exact ⟨rfl, h6⟩

/-! ## The frames, and the transaction -/

theorem flatten_inj {α : Type} (enc : α → List Nat) (ok : α → Prop)
    (hpc : ∀ a b r r', ok a → ok b → enc a ++ r = enc b ++ r' → a = b ∧ r = r')
    (hne : ∀ a, ok a → enc a ≠ []) :
    ∀ (xs ys : List α), (∀ x ∈ xs, ok x) → (∀ y ∈ ys, ok y) → (xs.map enc).flatten = (ys.map enc).flatten → xs = ys := by
  intro xs
  induction xs with
  | nil =>
    intro ys _ hys h
    cases ys with
    | nil => rfl
    | cons y ys =>
      exfalso
      simp only [List.map_nil, List.flatten_nil, List.map_cons, List.flatten_cons] at h
      have := (List.append_eq_nil_iff.1 h.symm).1
      exact hne y (hys y (by simp)) this
  | cons x xs ih =>
    intro ys hxs hys h
    cases ys with
    | nil =>
      exfalso
      simp only [List.map_nil, List.flatten_nil, List.map_cons, List.flatten_cons] at h
      have := (List.append_eq_nil_iff.1 h).1
      exact hne x (hxs x (by simp)) this
    | cons y ys =>
      simp only [List.map_cons, List.flatten_cons] at h
      obtain ⟨h1, h2⟩ := hpc x y _ _ (hxs x (by simp)) (hys y (by simp)) h
      subst h1
      have := ih ys (fun z hz => hxs z (by simp [hz])) (fun z hz => hys z (by simp [hz])) h2
      rw [this]

/-- A frame as it is inside the list of frames. -/
def encFrame (f : CFrame) : List Nat := rlpList (f.front ++ dataPart f.2.2.2.2.2.2)

theorem encFrame_pc {f f' : CFrame} {r r' : List Nat} (hf : f.Wf) (hf' : f'.Wf) (h : encFrame f ++ r = encFrame f' ++ r') : f = f' ∧ r = r' := by
  unfold encFrame at h
  obtain ⟨h1, h2⟩ := rlpList_pc h
  obtain ⟨h3, -⟩ := encFrame_inj (r := []) (r' := []) hf hf' (by simpa using h1)
  exact ⟨h3, h2⟩

theorem encFrame_eq (f : CFrame) : piecesBytes (framePieces f) = encFrame f := frameBytes_eq f

theorem mids_flatten (fs : List CFrame) :
    (fs.flatMap fun f => let p := framePieces f; [p.1, p.2.1, p.2.2]).flatten = (fs.map encFrame).flatten := by
  induction fs with
  | nil => simp
  | cons f fs ih =>
    simp only [List.flatMap_cons, List.flatten_append, List.map_cons, List.flatten_cons, ih]
    rw [← encFrame_eq]
    simp [piecesBytes, List.append_assoc]

/-- The payload of the transaction's list, as bytes. -/
def txPayload (t : CoveredTx) : List Nat :=
  uint t.chainId ++ [0xc0] ++ uint t.nonce ++ (0x94 :: addrBytes t.sender) ++ rlpList ((t.frames.map encFrame).flatten) ++
    rlpList (uint t.maxFee ++ uint t.maxPriority) ++ rlpList t.blobRaw

theorem framesLen_eq (t : CoveredTx) : t.framesLen = ((t.frames.map encFrame).flatten).length := by
  unfold CoveredTx.framesLen
  rw [List.length_flatten, List.map_map]
  congr 1
  apply List.map_congr_left
  intro f _
  simp only [Function.comp, encFrame_eq]

theorem feesLen_eq (t : CoveredTx) : t.feesLen = (uint t.maxFee ++ uint t.maxPriority).length := by
  simp [CoveredTx.feesLen]

theorem txPayload_length (t : CoveredTx) : (txPayload t).length = t.payload := by
  unfold txPayload CoveredTx.payload
  simp only [rlpList, List.length_append, List.length_cons, addrBytes_length, List.length_singleton, List.length_nil]
  have hf : t.feesLen = (uint t.maxFee).length + (uint t.maxPriority).length := by simp [CoveredTx.feesLen]
  rw [← framesLen_eq t, hf]
  omega

theorem preimage_eq (t : CoveredTx) : (sigPiecesC t).flatten = 6 :: rlpList (txPayload t) := by
  unfold sigPiecesC
  simp only [List.flatten_append, List.flatten_cons, List.flatten_nil, List.append_nil, List.singleton_append, mids_flatten]
  have hp : rlpList (txPayload t) = header 192 t.payload ++ txPayload t := by
    unfold rlpList; rw [txPayload_length]
  rw [hp]
  unfold txPayload rlpList
  rw [← framesLen_eq t, ← feesLen_eq t]
  simp [List.append_assoc]

theorem encFrame_ne_nil (f : CFrame) : encFrame f ≠ [] := by
  unfold encFrame
  obtain ⟨h, t, ht, -⟩ := rlpList_first_ge (f.front ++ dataPart f.2.2.2.2.2.2)
  rw [ht]; simp

/-- The preimage, written from the covered fields alone, reads every one of them: two covered transactions with the same preimage are the same. -/
theorem sigPiecesC_inj (t t' : CoveredTx) (hw : t.Wf) (hw' : t'.Wf) (he : (sigPiecesC t).flatten = (sigPiecesC t').flatten) : t = t' := by
  rw [preimage_eq, preimage_eq] at he
  have he2 : rlpList (txPayload t) = rlpList (txPayload t') := List.cons.inj he |>.2
  obtain ⟨hP, -⟩ := rlpList_pc (r := []) (r' := []) (by simpa using he2)
  obtain ⟨chainId, nonce, sender, frames, maxFee, maxPriority, blobRaw⟩ := t
  obtain ⟨chainId', nonce', sender', frames', maxFee', maxPriority', blobRaw'⟩ := t'
  unfold txPayload at hP
  simp only [List.append_assoc] at hP
  obtain ⟨e1, h1⟩ := uint_pc hP
  simp only [List.singleton_append, List.cons.injEq, true_and] at h1
  obtain ⟨e2, h2⟩ := uint_pc h1
  obtain ⟨e3, h3⟩ := addr_pc hw.1 hw'.1 h2
  obtain ⟨e4, h4⟩ := rlpList_pc h3
  have e4' : frames = frames' := by
    refine flatten_inj encFrame CFrame.Wf (fun a b r r' ha hb h => encFrame_pc ha hb h) (fun a _ => encFrame_ne_nil a) frames frames' hw.2 hw'.2 e4
  obtain ⟨e5, h5⟩ := rlpList_pc h4
  obtain ⟨e6, e7⟩ := uint_pc (r := uint maxPriority) (r' := uint maxPriority') e5
  have e8 := uint_pc (r := []) (r' := []) (by simpa using e7)
  obtain ⟨e9, -⟩ := rlpList_pc (r := []) (r' := []) (by simpa using h5)
  subst e1 e2 e3 e4' e6 e9
  have := e8.1
  subst this
  rfl

end ostia_frames_proved.Model
