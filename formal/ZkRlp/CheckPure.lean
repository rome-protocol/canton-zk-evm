-- Needs no review (see Proofs.lean). What `header::check` needs of RLP, as statements about lists: where an item of a list sits in its encoding, the first byte of an item,
-- and how long its re-encoding is next to the encoding it was read from.
import ZkRlp.ListProofs
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace zk_rlp.Proof
open zk_rlp OstiaRlp
open zk_rlp.Spec (bs isList payload hdrLen IsView IsViews)

theorem be_length_le_of_lt : ∀ k m : Nat, m < 256 ^ k → (be m).length ≤ k := by
  intro k
  induction k with
  | zero => intro m hm; simp at hm; subst hm; simp [be_zero]
  | succ k ih =>
    intro m hm
    by_cases h0 : m = 0
    · subst h0; simp [be_zero]
    · rw [be_pos h0]; simp only [List.length_append, List.length_singleton]
      have := ih (m / 256) (by
        rw [Nat.div_lt_iff_lt_mul (by decide)]
        rw [pow_succ] at hm; exact hm)
      omega

/-- Where the item `i` of a list sits in the list's encoding: what follows the header and the items before it is its encoding, then the encodings of the items after it. -/
theorem item_at (xs : List Item) (i : Nat) (hi : i < xs.length) :
    (enc (.list xs)).drop (hdrLen (.list xs) + (encs (xs.take i)).length) = enc xs[i] ++ encs (xs.drop (i + 1)) := by
  have h1 : enc (.list xs) = lenHeader 192 (encs xs).length ++ encs xs := by simp [enc]
  have h2 : hdrLen (.list xs) = (lenHeader 192 (encs xs).length).length := hdrLen_list xs
  have h3 : encs xs = encs (xs.take i) ++ (enc xs[i] ++ encs (xs.drop (i + 1))) := by
    conv_lhs => rw [← List.take_append_drop i xs]
    rw [encs_append]
    have : xs.drop i = xs[i] :: xs.drop (i + 1) := List.drop_eq_getElem_cons hi
    rw [this]
    simp [encs]
  have h4 : enc (.list xs) = (lenHeader 192 (encs xs).length ++ encs (xs.take i)) ++ (enc xs[i] ++ encs (xs.drop (i + 1))) := by
    rw [h1, List.append_assoc]
    exact congrArg _ h3
  rw [h4, h2]
  have : (lenHeader 192 (encs xs).length ++ encs (xs.take i)).length = (lenHeader 192 (encs xs).length).length + (encs (xs.take i)).length := by simp
  rw [← this]
  exact List.drop_left' rfl

/-- The places that `IsViews` gives: the item `i` is at the offset the items before it make. -/
theorem IsViews_get : ∀ (v : List rlp.Item) (xs : List Item) (off : Nat), IsViews v xs off →
    ∀ i (hi : i < xs.length), ∃ it, v[i]? = some it ∧ IsView it xs[i] (off + (encs (xs.take i)).length)
  | [], [], off, _, i, hi => by simp at hi
  | [], _ :: _, off, h, i, hi => by simp [IsViews] at h
  | _ :: _, [], off, h, i, hi => by simp [IsViews] at h
  | it0 :: v, x0 :: xs, off, ⟨h1, h2⟩, i, hi => by
    cases i with
    | zero => exact ⟨it0, rfl, by simpa [encs] using h1⟩
    | succ i =>
      obtain ⟨it, hit, hv⟩ := IsViews_get v xs (off + (enc x0).length) h2 i (by simpa using hi)
      refine ⟨it, by simpa using hit, ?_⟩
      simpa [encs, Nat.add_assoc] using hv

/-- A string starts with a byte below 0xc0, a list with one of 0xc0 and more. -/
theorem enc_str_head {s : List Nat} (hf : Fits (.str s)) {f : Nat} (h : (enc (.str s)).head? = some f) : f < 192 := by
  have h64 : s.length < 2 ^ 64 := hf
  by_cases hs : ∃ x, s = [x]
  · obtain ⟨x, rfl⟩ := hs
    by_cases hx : x < 128
    · simp [enc, encStr, hx] at h; omega
    · simp [enc, encStr, hx, lenHeader] at h; omega
  · have hs' : ∀ x, s = [x] → 128 ≤ x := fun x hx => absurd ⟨x, hx⟩ hs
    have := encStr_eq hs'
    simp only [enc] at h
    rw [this] at h
    by_cases h56 : s.length < 56
    · rw [lenHeader_short h56] at h; simp at h; omega
    · rw [lenHeader_long h56] at h
      have := be_length_le h64
      simp at h; omega

theorem enc_list_head {xs : List Item} (hf : Fits (.list xs)) {f : Nat} (h : (enc (.list xs)).head? = some f) : 192 ≤ f := by
  have h64 : (encs xs).length < 2 ^ 64 := hf.1
  simp only [enc] at h
  by_cases h56 : (encs xs).length < 56
  · rw [lenHeader_short h56] at h; simp at h; omega
  · rw [lenHeader_long h56] at h
    simp at h; omega

/-- Writing a string again in its canonical form is never longer than the form it was read in. -/
theorem encStr_length_le (v : List Nat) : (encStr v).length ≤ (lenHeader 128 v.length).length + v.length := by
  match v with
  | [] => simp [encStr, lenHeader]
  | [x] =>
    by_cases hx : x < 128
    · simp [encStr, hx, lenHeader]
    · simp [encStr, hx, lenHeader]
  | a :: b :: t => simp [encStr]

theorem hdl_cases {f : Nat} {r : List Nat} {avail hl n : Nat} {l : Bool} (h : hdl (f :: r) avail = some (l, hl, n)) (hf : f < 256) (hav : avail ≤ (f :: r).length) :
    (f < 128 ∧ l = false ∧ hl = 0 ∧ n = 1) ∨ (128 ≤ f ∧ f ≤ 183 ∧ l = false ∧ hl = 1 ∧ n = f - 128) ∨
    (192 ≤ f ∧ f ≤ 247 ∧ l = true ∧ hl = 1 ∧ n = f - 192) ∨
    (∃ k, 1 ≤ k ∧ k ≤ 8 ∧ hl = 1 + k ∧ n = val (r.take k) ∧ k ≤ r.length ∧
      ((l = false ∧ k = f - 183 ∧ 184 ≤ f ∧ f ≤ 191) ∨ (l = true ∧ k = f - 247 ∧ 248 ≤ f))) := by
  simp only [hdl] at h
  split_ifs at h with h0 h1 h2 h3 h4 h5 h6 h7 h8 <;> simp_all <;> omega

/-- The header a string was read in is at least as long as the canonical header of its payload (or it is a single byte, which is its own encoding). -/
theorem string_encoding_le {q : List Nat} (hq : Bytes q) {avail hl n : Nat} (h : hdl q avail = some (false, hl, n)) (hav : avail ≤ q.length) :
    (encStr ((q.drop hl).take n)).length ≤ hl + n := by
  cases q with
  | nil => simp [hdl] at h
  | cons f r =>
    have hf : f < 256 := hq f (by simp)
    have hr : Bytes r := fun d hd => hq d (by simp [hd])
    have hcases := hdl_cases h hf hav
    have hb := encStr_length_le (((f :: r).drop hl).take n)
    rcases hcases with ⟨h1, _, rfl, rfl⟩ | ⟨h1, h2, _, rfl, rfl⟩ | ⟨_, _, hfalse, _⟩ | ⟨k, hk1, hk8, hhl, hnn, hkr, hcl⟩
    · simp [encStr, h1]
    · have hv : (((f :: r).drop 1).take (f - 128)).length ≤ f - 128 := by simp
      have : (lenHeader 128 (((f :: r).drop 1).take (f - 128)).length).length ≤ 1 := by
        have : (((f :: r).drop 1).take (f - 128)).length < 56 := by omega
        rw [lenHeader_short this]; simp
      omega
    · cases hfalse
    · subst hhl hnn
      have hv : (((f :: r).drop (1 + k)).take (val (r.take k))).length ≤ val (r.take k) := by simp
      have hlt : val (r.take k) < 256 ^ k := by
        have := val_lt (l := r.take k) (fun d hd => hr d (List.mem_of_mem_take hd))
        simpa [List.length_take, hkr] using this
      have hbe := be_length_le_of_lt k _ hlt
      have : (lenHeader 128 (((f :: r).drop (1 + k)).take (val (r.take k))).length).length ≤ 1 + k := by
        by_cases h56 : (((f :: r).drop (1 + k)).take (val (r.take k))).length < 56
        · rw [lenHeader_short h56]; simp; omega
        · rw [lenHeader_long h56]
          simp only [List.length_cons]
          have : (be (((f :: r).drop (1 + k)).take (val (r.take k))).length).length ≤ k := by
            apply be_length_le_of_lt
            calc _ ≤ val (r.take k) := hv
              _ < 256 ^ k := hlt
          omega
      omega

/-- Pairwise ordered stretches of a buffer add up to no more than the buffer. -/
theorem sum_le_of_pairwise (L : Nat) : ∀ (l : List rlp.Item) (m : Nat), l.Pairwise (fun a c => a.«end».val ≤ c.start.val) →
    (∀ it ∈ l, m ≤ it.start.val ∧ it.start.val ≤ it.«end».val ∧ it.«end».val ≤ L) →
    (l.map (fun it => it.«end».val - it.start.val)).sum ≤ L - m
  | [], m, _, _ => by simp
  | a :: t, m, hp, hb => by
    have hp' := List.pairwise_cons.mp hp
    have ha := hb a (by simp)
    have ht := sum_le_of_pairwise L t a.«end».val hp'.2 (fun it hit => by
      have := hp'.1 it hit
      have := hb it (by simp [hit])
      omega)
    simp only [List.map_cons, List.sum_cons]
    omega

end zk_rlp.Proof
