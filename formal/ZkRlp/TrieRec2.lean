-- Needs no review (see Proofs.lean). trie::branch_slots: the slots of a branch node, given the nodes of its children.
import ZkRlp.TrieNode
import ZkRlp.TrieRec1
open Aeneas Aeneas.Std Result ControlFlow
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace zk_rlp.Proof
open zk_rlp OstiaRlp
open zk_rlp.Spec (bs)

theorem usize_max_lt : Std.Usize.max < 2 ^ 64 := by
  rcases Std.Usize.bounds_eq with h | h <;> rw [h] <;> first | scalar_tac | simp [Std.U32.max, Std.U64.max] | decide

theorem deref_val {α : Type _} (v : alloc.vec.Vec α) : (alloc.vec.Vec.deref v).val = v.val := Slice.from_val _ _

theorem deref_length {α : Type _} (v : alloc.vec.Vec α) : (alloc.vec.Vec.deref v).length = v.length := by
  show (alloc.vec.Vec.deref v).val.length = v.val.length
  rw [deref_val]

/-- What the proofs about the trie take as given: Keccak is a function of the bytes (`kc`), the keys and the values the code reads are those of the spec, and the sizes are within bounds. -/
structure Env {K : Type} (KI : Keccak K) (kc : List Nat → List Nat) (keys : alloc.vec.Vec (alloc.vec.Vec Std.U8)) (data : Slice Std.U8)
    (spans : alloc.vec.Vec rlp.Span) (KF VF : Nat → List Nat) : Prop where
  hk : ∀ s : Slice Std.U8, KI.keccak s ⦃ a => bs a.val = kc (bs s.val) ⦄
  keyv : ∀ i, i < keys.length → kk keys i = KF i
  k18 : ∀ i, i < keys.length → (KF i).length ≤ 18
  k16 : ∀ i, i < keys.length → ∀ n ∈ KF i, n < 16
  spanv : ∀ i, i < spans.length → ∃ s, spans.val[i]? = some s ∧ s.start.val ≤ s.«end».val ∧ s.«end».val ≤ data.length ∧
      VF i = ((bs data.val).drop s.start.val).take (s.«end».val - s.start.val)
  dlen : data.length + 100 ≤ Std.Usize.max

/-- A group of indexes the trie code is called on. -/
structure TInv (nk ns : Nat) (KF : Nat → List Nat) (L : List Nat) (d : Nat) : Prop where
  ne : L ≠ []
  nodup : L.Nodup
  inb : ∀ i ∈ L, i < nk ∧ i < ns
  pf : PF KF L
  ag : Ag KF L d
  le18 : ∀ i ∈ L, (KF i).length ≤ 18

def NodeOk {K : Type} (KI : Keccak K) (kc : List Nat → List Nat) (keys : alloc.vec.Vec (alloc.vec.Vec Std.U8)) (data : Slice Std.U8)
    (spans : alloc.vec.Vec rlp.Span) (KF VF : Nat → List Nat) (idxs : alloc.vec.Vec Std.Usize) (depth : Std.Usize) (F : Nat) : Prop :=
  trie.node KI keys data spans idxs depth ⦃ r => bs r.val = nodeF kc F depth.val (Ents KF VF (idxs.val.map (·.val))) ⦄

theorem kc_len {K : Type} {KI : Keccak K} {kc : List Nat → List Nat} {keys : alloc.vec.Vec (alloc.vec.Vec Std.U8)} {data : Slice Std.U8}
    {spans : alloc.vec.Vec rlp.Span} {KF VF : Nat → List Nat} (env : Env KI kc keys data spans KF VF) (s : Slice Std.U8) :
    (kc (bs s.val)).length = 32 := by
  obtain ⟨a, ha⟩ := WP.spec_exists (env.hk s)
  have h := a.property
  rw [← ha]
  simp [bs] at h ⊢

theorem length_ref {K : Type} {KI : Keccak K} {kc : List Nat → List Nat} {keys : alloc.vec.Vec (alloc.vec.Vec Std.U8)} {data : Slice Std.U8}
    {spans : alloc.vec.Vec rlp.Span} {KF VF : Nat → List Nat} (env : Env KI kc keys data spans KF VF) (s : Slice Std.U8) :
    (ref kc (bs s.val)).length ≤ 41 := by
  unfold ref
  split_ifs with h
  · omega
  · have h32 := kc_len env s
    have := length_encStr (kc (bs s.val)) (by omega)
    simp only [enc]
    omega

theorem slotOf_nil (kc : List Nat → List Nat) (F d : Nat) (m : List Entry) (j : Nat) (h : m.filter (fun x => x.1[d]? == some j) = []) :
    slotOf kc F d m j = [128] := by
  unfold slotOf
  rw [h]
  simp [enc, encStr, lenHeader]

theorem slotOf_ne (kc : List Nat → List Nat) (F d : Nat) (m c : List Entry) (j : Nat) (h : m.filter (fun x => x.1[d]? == some j) = c) (hc : c ≠ []) :
    slotOf kc F d m j = ref kc (nodeF kc F (d + 1) c) := by
  unfold slotOf
  rw [h]
  cases c with
  | nil => exact absurd rfl hc
  | cons a t => rfl

theorem branch_slots_main {K : Type} {KI : Keccak K} {kc : List Nat → List Nat} {keys : alloc.vec.Vec (alloc.vec.Vec Std.U8)} {data : Slice Std.U8}
    {spans : alloc.vec.Vec rlp.Span} {KF VF : Nat → List Nat} (env : Env KI kc keys data spans KF VF)
    (idxs : alloc.vec.Vec Std.Usize) (depth : Std.Usize) (F : Nat)
    (hinv : TInv keys.length spans.length KF (idxs.val.map (·.val)) depth.val)
    (hlong : ∀ x ∈ idxs.val.map (·.val), depth.val < (KF x).length)
    (hd : depth.val ≤ 17)
    (hFall : ∀ x ∈ idxs.val.map (·.val), (KF x).length + 1 ≤ F + 1 + depth.val)
    (hN : ∀ (g : alloc.vec.Vec Std.Usize) (dp : Std.Usize), dp.val = depth.val + 1 →
        TInv keys.length spans.length KF (g.val.map (·.val)) dp.val →
        (∀ i ∈ g.val.map (·.val), (KF i).length + 1 ≤ F + dp.val) → NodeOk KI kc keys data spans KF VF g dp F) :
    ∀ (k : Nat) (nibble : Std.U8) (slots : alloc.vec.Vec Std.U8), nibble.val + k = 16 → slots.length ≤ 41 * nibble.val →
      trie.branch_slots KI keys data spans idxs depth nibble slots ⦃ r =>
        bs r.val = bs slots.val ++ (List.range' nibble.val k).flatMap
          (slotOf kc F depth.val (Ents KF VF (idxs.val.map (·.val)))) ∧ r.length ≤ slots.length + 41 * k ⦄ := by
  have hbig := usize_max_big
  intro k
  induction k with
  | zero =>
    intro nibble slots hk hsl
    rw [trie.branch_slots]
    have h16 : nibble >= 16#u8 := by simp [ge_iff_le, UScalar.le_equiv]; omega
    simp only [h16, if_true, WP.spec_ok]
    simp
  | succ k ih =>
    intro nibble slots hk hsl
    rw [trie.branch_slots]
    have h16 : ¬ (nibble >= 16#u8) := by simp [ge_iff_le, UScalar.le_equiv]; omega
    simp only [h16, if_false]
    have hsv : slots.val.length = slots.length := rfl
    have hs : ∀ x ∈ idxs.val, x.val < keys.length ∧ depth.val < (kk keys x.val).length := by
      intro x hx
      have hxL : x.val ∈ idxs.val.map (·.val) := List.mem_map.mpr ⟨x, hx, rfl⟩
      have h1 := hinv.inb _ hxL
      exact ⟨h1.1, by rw [env.keyv _ h1.1]; exact hlong _ hxL⟩
    step with (group_of_spec keys idxs depth nibble hs) as ⟨g, hg⟩
    have hg' : g.val.map (·.val) = (idxs.val.map (·.val)).filter (fun i => (KF i)[depth.val]? == some nibble.val) := by
      rw [hg]
      apply List.filter_congr
      intro x hx
      rw [env.keyv x (hinv.inb x hx).1]
    step as ⟨b, hb⟩
    by_cases hge : g.length = 0
    · have hbt : b = true := by rw [hb]; simp [hge]
      simp only [hbt, if_true]
      have hgn : g.val = [] := List.length_eq_zero_iff.mp hge
      have hfl : (idxs.val.map (·.val)).filter (fun i => (KF i)[depth.val]? == some nibble.val) = [] := by
        rw [← hg']; simp [hgn]
      have hslot : slotOf kc F depth.val (Ents KF VF (idxs.val.map (·.val))) nibble.val = [128] := by
        apply slotOf_nil
        rw [filter_ents, hfl]
        rfl
      have hpush : slots.length < Std.Usize.max := by omega
      step as ⟨s1, hs1⟩
      step as ⟨i, hi⟩
      refine WP.spec_mono (ih i s1 (by omega) (by simp [hs1]; omega)) ?_
      intro r hr
      obtain ⟨hr1, hr2⟩ := hr
      have hs1l : s1.val.length = slots.val.length + 1 := by simp [hs1]
      have hs1l' : s1.val.length = s1.length := rfl
      refine ⟨?_, by omega⟩
      rw [hr1, List.range'_succ]
      simp [hs1, bs, hslot, hi]
    · have hbf : b = false := by
        cases hbb : b
        · rfl
        · exact absurd (hb.mp hbb) hge
      simp only [hbf, Bool.false_eq_true, if_false]
      step as ⟨dp, hdp⟩
      have hgne : g.val ≠ [] := fun h => hge (by simp [h])
      have hLg : g.val.map (·.val) ≠ [] := by simpa using hgne
      have hsub : ∀ x ∈ g.val.map (·.val), x ∈ idxs.val.map (·.val) := by
        intro x hx
        rw [hg'] at hx
        exact (List.mem_filter.mp hx).1
      have tg : TInv keys.length spans.length KF (g.val.map (·.val)) dp.val := by
        have hdp' : dp.val = depth.val + 1 := by omega
        rw [hdp']
        refine ⟨hLg, ?_, fun i hi => hinv.inb i (hsub i hi), fun a ha b hb => hinv.pf a (hsub a ha) b (hsub b hb), ?_,
          fun i hi => hinv.le18 i (hsub i hi)⟩
        · rw [hg']; exact hinv.nodup.filter _
        · rw [hg']
          have := Ag_branch (j := nibble.val) hinv.ag hlong
          exact this
      have hFg : ∀ i ∈ g.val.map (·.val), (KF i).length + 1 ≤ F + dp.val := by
        intro i hi
        have := hFall i (hsub i hi)
        omega
      have hNg : trie.node KI keys data spans g dp ⦃ r => bs r.val = nodeF kc F dp.val (Ents KF VF (g.val.map (·.val))) ⦄ :=
        hN g dp (by omega) tg hFg
      step with hNg as ⟨v, hv⟩
      step with (reference_spec KI kc env.hk v) as ⟨v1, hv1⟩
      have hv1len : v1.length ≤ 41 := by
        have h1 := length_ref env (alloc.vec.Vec.deref v)
        have h2 : (bs v1.val).length = v1.length := by simp [bs]
        have h3 : bs (alloc.vec.Vec.deref v).val = bs v.val := by rw [deref_val]
        rw [h3] at h1
        have h4 := congrArg List.length hv1
        omega
      have hext : slots.length + (alloc.vec.Vec.deref v1).length ≤ Std.Usize.max := by
        have : (alloc.vec.Vec.deref v1).length = v1.length := deref_length v1
        omega
      step as ⟨s2, hs2⟩
      step as ⟨i, hi⟩
      refine WP.spec_mono (ih i s2 (by omega) (by
        have : s2.val.length = slots.val.length + v1.val.length := by simp [hs2, deref_val]
        have h2 : s2.val.length = s2.length := rfl
        have h3 : slots.val.length = slots.length := rfl
        have h4 : v1.val.length = v1.length := rfl
        omega)) ?_
      intro r hr
      obtain ⟨hr1, hr2⟩ := hr
      have hs2l : s2.val.length = slots.val.length + v1.val.length := by simp [hs2, deref_val]
      have hs2l' : s2.val.length = s2.length := rfl
      have hv1l : v1.val.length = v1.length := rfl
      refine ⟨?_, by omega⟩
      rw [hr1, List.range'_succ]
      have hslot : slotOf kc F depth.val (Ents KF VF (idxs.val.map (·.val))) nibble.val = bs v1.val := by
        rw [hv1, hv]
        have hc : (Ents KF VF (idxs.val.map (·.val))).filter (fun x => x.1[depth.val]? == some nibble.val) =
            Ents KF VF (g.val.map (·.val)) := by
          rw [filter_ents, ← hg']
        rw [slotOf_ne kc F depth.val _ (Ents KF VF (g.val.map (·.val))) nibble.val hc (by simpa [Ents] using hgne)]
        have hdp' : dp.val = depth.val + 1 := by omega
        rw [hdp']
      simp [hs2, bs, hslot, hi, deref_val]

end zk_rlp.Proof
