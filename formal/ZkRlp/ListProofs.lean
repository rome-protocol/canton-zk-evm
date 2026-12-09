-- Needs no review (see Proofs.lean). `rlp::list`: reading the items of a list.
import ZkRlp.ReadL
open Aeneas Aeneas.Std Result ControlFlow
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace zk_rlp.Proof
open zk_rlp OstiaRlp
open zk_rlp.Spec (bs isList payload hdrLen IsView IsViews)

theorem items_loop_inside (b : Slice Std.U8) (lim h0 : Std.Usize) (hlim : lim.val ≤ b.length)
    (items : alloc.vec.Vec rlp.Item) (p : Std.Usize) (hp : p.val ≤ lim.val) (hh : h0.val ≤ p.val)
    (hit : (∀ it ∈ items.val, it.start.val ≤ it.head.val ∧ it.head.val ≤ it.«end».val ∧ it.«end».val ≤ lim.val) ∧ items.length ≤ p.val - h0.val) :
    rlp.list_loop b lim items p true ⦃ r => r.2 = true → ∀ it ∈ r.1.val, it.start.val ≤ it.head.val ∧ it.head.val ≤ it.«end».val ∧ it.«end».val ≤ lim.val ⦄ := by
  unfold rlp.list_loop
  apply loop.spec_decr_nat
    (fun x : (alloc.vec.Vec rlp.Item) × Std.Usize × Bool => if x.2.2 = true then lim.val - x.2.1.val + 1 else 0)
    (fun x => x.2.2 = true → (x.2.1.val ≤ lim.val ∧ h0.val ≤ x.2.1.val ∧
      (∀ it ∈ x.1.val, it.start.val ≤ it.head.val ∧ it.head.val ≤ it.«end».val ∧ it.«end».val ≤ lim.val) ∧ x.1.length ≤ x.2.1.val - h0.val))
  · rintro ⟨items, p, ok1⟩ hinv
    simp only at hinv
    unfold rlp.list_loop.body
    cases ok1 with
    | false => simp
    | true =>
      obtain ⟨hp, hh, hit, hlen⟩ := hinv rfl
      simp only [if_true]
      by_cases hlt : p < lim
      · simp only [hlt, if_true]
        have hlt' : p.val < lim.val := by simpa [UScalar.lt_equiv] using hlt
        refine WP.spec_bind (read_at_spec b p lim hlim) ?_
        intro o ho
        cases o with
        | none =>
          simp only [WP.spec_ok]
          exact ⟨fun h => by simp at h, by simp⟩
        | some item =>
          simp only [Option.map_some] at ho
          have ho' : readL ((bs b.val).drop p.val) p.val lim.val = some (item.is_list, item.start.val, item.head.val, item.«end».val) := ho.symm
          obtain ⟨hl, n, hdl1, hn, h1, h2, h3⟩ := readL_some ho'
          have hpos := hdl_pos hdl1
          have hbl : b.length ≤ Std.Usize.max := b.property
          have hpush : items.length < Std.Usize.max := by omega
          step as ⟨items1, hitems1⟩
          try simp only [WP.spec_ok]
          refine ⟨fun _ => ⟨by omega, by omega, ?_, ?_⟩, by simp; omega⟩
          · intro it hit'
            have hit'' : it ∈ items.val ++ [item] := by rw [← hitems1]; exact hit'
            simp only [List.mem_append, List.mem_singleton] at hit''
            rcases hit'' with hit' | rfl
            · exact hit it hit'
            · omega
          · simp [hitems1]; omega
      · simp only [hlt, if_false, WP.spec_ok]
        intro _ it hit'
        exact hit it hit'
  · intro _
    exact ⟨hp, hh, hit.1, hit.2⟩


theorem enc_ne_nil (x : Item) : enc x ≠ [] := by
  intro h
  have h1 := congrArg List.length h
  rcases enc_cases x with ⟨c, rfl, hc, he⟩ | he
  · rw [he] at h1; simp at h1
  · rw [he] at h
    have := lenHeader_length_pos (if isList x then 192 else 128) (payload x).length
    have h2 := congrArg List.length h
    rw [List.length_append] at h2
    simp only [List.length_nil] at h2
    omega

theorem encs_eq_nil {post : List Item} (h : encs post = []) : post = [] := by
  cases post with
  | nil => rfl
  | cons y t =>
    exfalso
    simp only [encs, List.append_eq_nil_iff] at h
    exact enc_ne_nil y h.1

theorem encs_append (xs ys : List Item) : encs (xs ++ ys) = encs xs ++ encs ys := by
  induction xs with
  | nil => simp [encs]
  | cons x xs ih => simp [encs, ih]

theorem IsViews_append : ∀ (v : List rlp.Item) (xs : List Item) (off : Nat) (it : rlp.Item) (x : Item),
    IsViews v xs off → IsView it x (off + (encs xs).length) → IsViews (v ++ [it]) (xs ++ [x]) off
  | [], [], off, it, x, _, h => by simpa [IsViews, encs] using h
  | [], _ :: _, off, it, x, hv, h => by simp [IsViews] at hv
  | _ :: _, [], off, it, x, hv, h => by simp [IsViews] at hv
  | it0 :: v, x0 :: xs, off, it, x, ⟨h1, h2⟩, h =>
    ⟨h1, IsViews_append v xs _ it x h2 (by simpa [encs, Nat.add_assoc] using h)⟩

theorem fitsAll_mem' : ∀ {xs : List Item}, FitsAll xs → ∀ {x : Item}, x ∈ xs → Fits x
  | [], _, _, hx => by simp at hx
  | y :: t, h, x, hx => by
    rcases List.mem_cons.mp hx with rfl | hx
    · exact h.1
    · exact fitsAll_mem' h.2 hx

theorem fitsAll_mem {xs : List Item} (hf : Fits (.list xs)) {x : Item} (hx : x ∈ xs) : Fits x := fitsAll_mem' hf.2 hx

theorem IsViews_length : ∀ {v : List rlp.Item} {xs : List Item} {off : Nat}, IsViews v xs off → v.length = xs.length
  | [], [], _, _ => rfl
  | [], _ :: _, _, h => by simp [IsViews] at h
  | _ :: _, [], _, h => by simp [IsViews] at h
  | _ :: v, _ :: xs, off, ⟨_, h2⟩ => by simp [IsViews_length h2]

theorem encs_length_ge : ∀ xs : List Item, xs.length ≤ (encs xs).length
  | [] => by simp [encs]
  | x :: xs => by
    have := encs_length_ge xs
    have h := enc_ne_nil x
    have h1 : 0 < (enc x).length := List.length_pos_iff.mpr h
    simp only [encs, List.length_append, List.length_cons]
    omega

theorem hdrLen_list (xs : List Item) : hdrLen (.list xs) = (lenHeader 192 (encs xs).length).length := by
  simp [hdrLen, zk_rlp.Spec.payload, enc]

theorem items_loop_enc (b : Slice Std.U8) (xs : List Item) (hf : Fits (.list xs)) (hb : bs b.val = enc (.list xs))
    (items : alloc.vec.Vec rlp.Item) (p : Std.Usize) (pre post : List Item) (hxs : xs = pre ++ post)
    (hv : IsViews items.val pre (hdrLen (.list xs))) (hp : p.val = hdrLen (.list xs) + (encs pre).length)
    (hd : (bs b.val).drop p.val = encs post) (lim : Std.Usize) (hlim : lim.val = b.length) :
    rlp.list_loop b lim items p true ⦃ r => r.2 = true ∧ IsViews r.1.val xs (hdrLen (.list xs)) ⦄ := by
  unfold rlp.list_loop
  have hbl : b.length ≤ Std.Usize.max := b.property
  have hBl : (bs b.val).length = b.length := by simp [bs]
  apply loop.spec_decr_nat
    (fun x : (alloc.vec.Vec rlp.Item) × Std.Usize × Bool => if x.2.2 = true then lim.val - x.2.1.val + 1 else 0)
    (fun x => x.2.2 = true ∧ ∃ pre post : List Item, xs = pre ++ post ∧ IsViews x.1.val pre (hdrLen (.list xs)) ∧
      x.2.1.val = hdrLen (.list xs) + (encs pre).length ∧ (bs b.val).drop x.2.1.val = encs post)
  · rintro ⟨items, p, ok1⟩ ⟨hok, pre, post, hxs, hv, hp, hd⟩
    simp only at hok hv hp hd
    subst hok
    unfold rlp.list_loop.body
    simp only [if_true]
    by_cases hlt : p < lim
    · simp only [hlt, if_true]
      have hlt' : p.val < lim.val := by simpa [UScalar.lt_equiv] using hlt
      cases post with
      | nil =>
        exfalso
        simp only [encs] at hd
        have := congrArg List.length hd
        simp at this
        omega
      | cons x post' =>
        have hfx : Fits x := fitsAll_mem (hxs ▸ hf) (by simp [hxs])
        have hdx : (bs b.val).drop p.val = enc x ++ encs post' := by rw [hd]; simp [encs]
        have hlenx : (enc x).length ≤ lim.val - p.val := by
          have := congrArg List.length hdx
          simp at this
          omega
        refine WP.spec_bind (read_at_spec b p lim (by omega)) ?_
        intro o ho
        rw [readL_enc x hfx _ _ hdx p.val lim.val hlenx] at ho
        obtain ⟨item, hit, hview⟩ := Option.map_eq_some_iff.mp ho
        subst hit
        simp only [viewOf, Prod.mk.injEq] at hview
        obtain ⟨hv1, hv2, hv3, hv4⟩ := hview
        have hpush : items.length < Std.Usize.max := by
          have h1 := IsViews_length hv
          have h2 := encs_length_ge pre
          have hlm : lim.val ≤ Std.Usize.max := by scalar_tac
          have h3 : items.length = items.val.length := rfl
          omega
        step as ⟨items1, hitems1⟩
        try simp only [WP.spec_ok]
        refine ⟨⟨pre ++ [x], post', by rw [hxs]; simp, ?_, ?_, ?_⟩, ?_⟩
        · rw [hitems1]
          exact IsViews_append _ _ _ _ _ hv ⟨hv1.symm, by omega, by omega, by omega⟩
        · rw [encs_append]; simp [encs]; omega
        · rw [hv4, ← List.drop_drop, hdx]
          simp
        · have := enc_ne_nil x
          have : 0 < (enc x).length := List.length_pos_iff.mpr this
          simp
          omega
    · simp only [hlt, if_false, WP.spec_ok]
      have hge : ¬ p.val < lim.val := by simpa [UScalar.lt_equiv] using hlt
      refine ⟨by simp, ?_⟩
      have hpost : post = [] := by
        apply encs_eq_nil
        rw [← hd]
        exact List.drop_eq_nil_of_le (by omega)
      subst hpost
      simpa [hxs] using hv
  · exact ⟨trivial, pre, post, hxs, hv, hp, hd⟩


theorem list_enc (xs : List Item) (b : Slice Std.U8) (hb : bs b.val = enc (.list xs)) :
    rlp.list b ⦃ r => ∃ v, r = some v ∧ IsViews v.val xs (hdrLen (.list xs)) ⦄ := by
  have hBl : (bs b.val).length = b.length := by simp [bs]
  have hb64 : b.length < 2 ^ 64 := by
    have h := usize_lt (Slice.len b)
    rwa [Slice.len_val] at h
  have hf : Fits (.list xs) := fits_of_enc_length (.list xs) (by rw [← hb, hBl]; exact hb64)
  have hlen : (enc (.list xs)).length = b.length := by rw [← hb, hBl]
  unfold rlp.list
  refine WP.spec_bind (read_spec b) ?_
  intro o ho
  have hr := readL_enc (.list xs) hf (bs b.val) [] (by rw [hb]; simp) 0 b.length (by omega)
  rw [hr] at ho
  obtain ⟨outer, hout, hview⟩ := Option.map_eq_some_iff.mp ho
  subst hout
  simp only [viewOf, Prod.mk.injEq] at hview
  obtain ⟨hv1, hv2, hv3, hv4⟩ := hview
  have hil : outer.is_list = true := by rw [hv1]; rfl
  simp only [hil, if_true]
  have hlenb : b.val.length = b.length := rfl
  have hne : ¬ (outer.«end» != Slice.len b) = true := by
    simp [UScalar.eq_equiv, Slice.len_val]
    omega
  simp only [hne, if_false]
  have hdrl : outer.head.val = hdrLen (.list xs) := by omega
  have hloop := items_loop_enc b xs hf hb (alloc.vec.Vec.new rlp.Item) outer.head [] xs rfl (by simp [IsViews]) (by simp [hdrl])
    (by rw [hdrl, hb, hdrLen_list]; simp [enc, encs]) outer.«end» (by omega)
  refine WP.spec_bind hloop ?_
  rintro ⟨items, ok1⟩ ⟨hok, hviews⟩
  simp only at hok hviews
  rw [if_pos hok]
  simp only [WP.spec_ok]
  trace_state
  exact ⟨items, rfl, hviews⟩

theorem list_not_a_list (x : Item) (hf : Fits x) (hx : isList x = false) (b : Slice Std.U8) (rest : List Nat)
    (hb : bs b.val = enc x ++ rest) : rlp.list b ⦃ r => r = none ⦄ := by
  have hBl : (bs b.val).length = b.length := by simp [bs]
  have hlen : (enc x).length ≤ b.length := by
    have := congrArg List.length hb
    simp at this
    omega
  unfold rlp.list
  refine WP.spec_bind (read_spec b) ?_
  intro o ho
  have hr := readL_enc x hf (bs b.val) rest hb 0 b.length (by omega)
  rw [hr] at ho
  obtain ⟨outer, hout, hview⟩ := Option.map_eq_some_iff.mp ho
  subst hout
  simp only [viewOf, Prod.mk.injEq] at hview
  have hil : outer.is_list = false := by rw [hview.1, hx]
  simp [hil]

theorem list_inside (b : Slice Std.U8) :
    rlp.list b ⦃ r => ∀ v, r = some v → (∃ f, (bs b.val).head? = some f ∧ 192 ≤ f) ∧
      ∀ it ∈ v.val, it.start.val ≤ it.head.val ∧ it.head.val ≤ it.«end».val ∧ it.«end».val ≤ b.length ⦄ := by
  have hBl : (bs b.val).length = b.length := by simp [bs]
  unfold rlp.list
  refine WP.spec_bind (read_spec b) ?_
  intro o ho
  cases o with
  | none => simp
  | some outer =>
    simp only [Option.map_some] at ho
    have ho' : readL (bs b.val) 0 b.length = some (outer.is_list, outer.start.val, outer.head.val, outer.«end».val) := ho.symm
    obtain ⟨hl, n, hdl1, hn, h1, h2, h3⟩ := readL_some ho'
    by_cases hil : outer.is_list = true
    · simp only [hil, if_true]
      rw [hil] at hdl1
      obtain ⟨f, hf1, hf2⟩ := hdl_list_head hdl1
      by_cases hne : (outer.«end» != Slice.len b) = true
      · simp only [hne, if_true, WP.spec_ok]
        simp
      · simp only [hne, if_false]
        have hlenb : b.val.length = b.length := rfl
        trace_state
        have hhd : outer.head.val ≤ outer.«end».val := by omega
        have hend : outer.«end».val ≤ b.length := by omega
        refine WP.spec_bind (items_loop_inside b outer.«end» outer.head hend (alloc.vec.Vec.new rlp.Item) outer.head hhd le_rfl
          ⟨by simp, by simp⟩) ?_
        rintro ⟨items, ok1⟩ hitems
        simp only at hitems
        by_cases hok : ok1 = true
        · simp only [hok, if_true, WP.spec_ok]
          intro v hv
          cases hv
          refine ⟨⟨f, hf1, hf2⟩, ?_⟩
          intro it hit
          have := hitems hok it hit
          omega
        · simp only [hok, Bool.false_eq_true, if_false, WP.spec_ok]
          simp
    · simp only [hil, Bool.false_eq_true, if_false, WP.spec_ok]
      simp

end zk_rlp.Proof
