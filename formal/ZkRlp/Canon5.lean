-- Needs no review (see Proofs.lean). `is_canonical`: the loop.
import ZkRlp.Canon4
open Aeneas Aeneas.Std Result ControlFlow
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace zk_rlp.Proof
open zk_rlp OstiaRlp
open zk_rlp.Spec (bs isList payload hdrLen IsView)

/-- What is left to read: the stretches `[p, e0)`, `[e0, e1)`, ... of the stack of ends `e0 :: e1 :: ...` (the innermost first), each a sequence of canonical items within
    the depth that its place in the stack leaves. -/
def GoodT (B : List Nat) : List Nat → Nat → Prop
  | [], _ => True
  | e :: T, p => Sg (8 - T.length) (seg B p e) ∧ GoodT B T e

/-- The ends are in order, none past the end of the buffer, and the place is not past the first. -/
def ValidT (n : Nat) : List Nat → Nat → Prop
  | [], _ => True
  | e :: T, p => p ≤ e ∧ e ≤ n ∧ ValidT n T e

/-- What the loop of `is_canonical` keeps true of its state (the ends, the place, whether all is well so far), for the claim `P` about the input. -/
def CanInv (B : List Nat) (P : Prop) (st : (alloc.vec.Vec Std.Usize) × Std.Usize × Bool) : Prop :=
  (st.2.2 = false → ¬ P) ∧
  (st.2.2 = true → ∃ T, st.1.val.map (·.val) = T.reverse ∧ ValidT B.length T st.2.1.val ∧ T.length ≤ 9 ∧ (P ↔ GoodT B T st.2.1.val))

theorem first_of_spec (v : alloc.vec.Vec Std.Usize) (n : Std.Usize) (hn : n.val ≤ v.length) :
    rlp.first_of v n ⦃ r => r.val.map (·.val) = (v.val.map (·.val)).take n.val ⦄ := by
  unfold rlp.first_of
  exact first_of_loop_spec v n hn _ 0#usize (by simp) (by simp)

theorem GoodT_pop {B : List Nat} {e : Nat} {T : List Nat} {p : Nat} (h : p = e) : GoodT B (e :: T) p ↔ GoodT B T e := by
  subst h
  simp only [GoodT, seg, Nat.sub_self, List.take_zero]
  exact ⟨fun h => h.2, fun h => ⟨Sg_nil _, h⟩⟩

theorem canInv_fail {B : List Nat} {P : Prop} (ends : alloc.vec.Vec Std.Usize) (p : Std.Usize) (h : ¬ P) : CanInv B P (ends, p, false) :=
  ⟨fun _ => h, fun h => by simp at h⟩

theorem canInv_true {B : List Nat} {P : Prop} (ends : alloc.vec.Vec Std.Usize) (p : Std.Usize) (T : List Nat)
    (h1 : ends.val.map (·.val) = T.reverse) (h2 : ValidT B.length T p.val) (h3 : T.length ≤ 9) (h4 : P ↔ GoodT B T p.val) :
    CanInv B P (ends, p, true) :=
  ⟨fun h => by simp at h, fun _ => ⟨T, h1, h2, h3, h4⟩⟩

theorem last_val {v : List Std.Usize} {E : List Nat} {e : Nat} (h : v.map (·.val) = E ++ [e]) {i : Nat} (hi : i = E.length) (hv : i < v.length) :
    v[i].val = e := by
  have hv' : i < (v.map (·.val)).length := by simpa using hv
  have h2 := List.getElem_of_eq h hv'
  rw [List.getElem_map] at h2
  rw [h2]
  subst hi
  simp

theorem is_canonical_loop_spec (b : Slice Std.U8) (P : Prop) (ends : alloc.vec.Vec Std.Usize) (p : Std.Usize)
    (h0 : CanInv (bs b.val) P (ends, p, true)) :
    rlp.is_canonical_loop b ends p true ⦃ r => (r = true ↔ P) ⦄ := by
  have hBy := bs_bytes b.val
  have hn : (bs b.val).length = b.length := by simp [bs]
  have hbb : b.val.length = b.length := rfl
  unfold rlp.is_canonical_loop
  apply loop.spec_decr_nat
    (fun x : (alloc.vec.Vec Std.Usize) × Std.Usize × Bool =>
      if x.2.2 = true then (b.length - x.2.1.val) * 10 + x.1.length + 1 else 0)
    (CanInv (bs b.val) P)
  · rintro ⟨ends, p, ok1⟩ ⟨hnok, hok⟩
    simp only at hnok hok
    unfold rlp.is_canonical_loop.body
    cases ok1 with
    | false =>
      simp only [Bool.false_eq_true, if_false, WP.spec_ok]
      exact ⟨fun h => by simp at h, fun hp => absurd hp (hnok rfl)⟩
    | true =>
      obtain ⟨T, hT, hV, hlen9, hP⟩ := hok rfl
      simp only [if_true]
      step as ⟨b1, hb1⟩
      have hee : ends.val.length = ends.length := rfl
      by_cases hemp : ends.length = 0
      · have hb1' : b1 = true := (Iff.of_eq hb1).mpr hemp
        simp only [hb1', if_true, WP.spec_ok]
        have hT0 : T = [] := by
          have := congrArg List.length hT
          simp at this
          exact List.length_eq_zero_iff.mp (by omega)
        subst hT0
        simp only [GoodT, iff_true] at hP
        exact ⟨fun _ => hP, fun _ => trivial⟩
      · have hb1' : b1 = false := by
          cases hb : b1
          · rfl
          · exfalso; exact hemp ((Iff.of_eq hb1).mp hb)
        simp only [hb1', Bool.false_eq_true, if_false]
        obtain ⟨e0, T', rfl⟩ : ∃ e0 T', T = e0 :: T' := by
          cases T with
          | nil => exfalso; apply hemp; have := congrArg List.length hT; simpa using this
          | cons a t => exact ⟨a, t, rfl⟩
        have hlenE : ends.length = T'.length + 1 := by have := congrArg List.length hT; simpa using this
        have hends : ends.val.map (·.val) = T'.reverse ++ [e0] := by rw [hT]; simp
        obtain ⟨hpe0, he0n, hVT'⟩ := hV
        have hlen9' : T'.length + 1 ≤ 9 := by simpa using hlen9
        have hbl : b.length ≤ Std.Usize.max := b.property
        step as ⟨i1, hi1⟩
        step as ⟨e, he⟩
        have hi1' : i1.val = T'.length := by simp at hi1; omega
        have he0 : e.val = e0 := by
          rw [he]
          exact last_val hends (by simpa using hi1') (by omega)
        by_cases hpe : p = e
        · -- the stretch is read to its end: the stack is popped
          simp only [hpe, if_true]
          step as ⟨i3, hi3⟩
          have hi3' : i3.val = T'.length := by simp at hi3; omega
          refine WP.spec_bind (first_of_spec ends i3 (by omega)) ?_
          intro ends1 hends1
          have hp0 : p.val = e0 := by rw [hpe, he0]
          have hends1' : ends1.val.map (·.val) = T'.reverse := by
            rw [hends1, hends, hi3']
            simp
          have hl1 : ends1.val.length = T'.length := by
            have := congrArg List.length hends1'
            simpa using this
          have hl1' : ends1.val.length = ends1.length := rfl
          have hep : e.val = p.val := by rw [he0, hp0]
          refine (WP.spec_ok _).mpr ⟨canInv_true ends1 e T' hends1' (by rw [he0]; exact hVT') (by omega) ?_, ?_⟩
          · rw [hP, GoodT_pop hp0, he0]
          · first | omega | (first | omega | (simp; omega) | simp) | simp
        · simp only [hpe, if_false]
          have hpe' : p.val ≠ e0 := by
            intro h; apply hpe; rw [UScalar.eq_equiv]; omega
          have hple : p.val < e0 := by omega
          have he0b : e0 ≤ b.length := by omega
          refine WP.spec_bind (read_at_spec b p e (by omega)) ?_
          intro o ho
          rw [he0] at ho
          cases o with
          | none =>
            have hnosg : ¬ Sg (8 - T'.length) (seg (bs b.val) p.val e0) := by
              rw [Sg_read hBy hple (by omega)]
              rintro ⟨l, hl, n, hr, _⟩
              rw [← ho] at hr
              simp at hr
            refine (WP.spec_ok _).mpr ⟨canInv_fail ends p ?_, ?_⟩
            · intro hPP
              exact hnosg ((hP.mp hPP).1)
            · first | omega | (simp; omega) | simp
          | some item =>
            simp only [Option.map_some] at ho
            have ho' : readL ((bs b.val).drop p.val) p.val e0 = some (item.is_list, item.start.val, item.head.val, item.«end».val) := ho.symm
            obtain ⟨hl, n, hdl1, hn', h1, h2, h3⟩ := readL_some ho'
            have hle := hdl_le hdl1
            have hpos := hdl_pos hdl1
            have ho2 : readL ((bs b.val).drop p.val) p.val e0 = some (item.is_list, p.val, p.val + hl, p.val + hl + n) := by
              rw [ho', h1, h2, h3]
            have hSg := Sg_read_some hBy hple (by omega) (8 - T'.length) ho2
            refine WP.spec_bind (strict_spec b item (by omega) (by omega) (by omega)) ?_
            intro sb hsb
            rw [h1, h2, h3] at hsb
            by_cases hst : sb = true
            · have hstrict : strictL (bs b.val) item.is_list p.val (p.val + hl) (p.val + hl + n) = true := by rw [← hsb]; exact hst
              simp only [hst, if_true]
              by_cases hil : item.is_list = true
              · simp only [hil, if_true]
                have hlpos : 1 ≤ hl := by rw [hil] at hdl1; exact hdl_list_hl_pos hdl1
                by_cases hne : item.«end» > item.head
                · simp only [hne, if_true]
                  have hnpos : 0 < n := by
                    have : item.«end».val > item.head.val := by simpa [UScalar.lt_equiv] using hne
                    omega
                  by_cases hdeep : ends.len > rlp.MAX_DEPTH
                  · simp only [hdeep, if_true]
                    have hdeep' : 8 < ends.length := by
                      have : ends.len.val > rlp.MAX_DEPTH.val := by simpa [UScalar.lt_equiv] using hdeep
                      rw [max_depth_val] at this
                      simpa using this
                    refine (WP.spec_ok _).mpr ⟨canInv_fail ends p ?_, ?_⟩
                    · intro hPP
                      have hh := (hSg.mp (hP.mp hPP).1).2.1 hil
                      rcases hh with h0 | ⟨hd0, _⟩
                      · omega
                      · omega
                    · first | omega | (simp; omega) | simp
                  · simp only [hdeep, if_false]
                    have hdeep' : ends.length ≤ 8 := by
                      have : ¬ ends.len.val > rlp.MAX_DEPTH.val := by simpa [UScalar.lt_equiv] using hdeep
                      rw [max_depth_val] at this
                      simpa using this
                    have hpush : ends.length < Std.Usize.max := by have := usize_max_big; omega
                    step as ⟨ends1, hends1⟩
                    have hends1' : ends1.val.map (·.val) = (item.«end».val :: e0 :: T').reverse := by
                      rw [hends1]; simp [hends]
                    have hl1 : ends1.val.length = ends1.length := rfl
                    have hl1' : ends1.val.length = ends.val.length + 1 := by rw [hends1]; simp
                    refine ⟨canInv_true ends1 item.head (item.«end».val :: e0 :: T') hends1' ?_ ?_ ?_, ?_⟩
                    · refine ⟨by omega, by omega, by omega, by omega, hVT'⟩
                    · first | omega | (simp; omega) | simp
                    · rw [hP]
                      simp only [GoodT, List.length_cons]
                      rw [hSg, h2, h3]
                      have hd1 : 8 - T'.length ≠ 0 := by omega
                      have hd2 : 8 - T'.length - 1 = 8 - (T'.length + 1) := by omega
                      constructor
                      · rintro ⟨⟨_, hh, hrest⟩, hg⟩
                        rcases hh hil with h0 | ⟨_, hsg⟩
                        · omega
                        · exact ⟨by rw [← hd2]; exact hsg, hrest, hg⟩
                      · rintro ⟨hsg, hrest, hg⟩
                        exact ⟨⟨hstrict, fun _ => Or.inr ⟨hd1, by rw [hd2]; exact hsg⟩, hrest⟩, hg⟩
                    · first | omega | (simp; omega) | simp
                · -- an empty list: nothing to read in it
                  simp only [hne, if_false]
                  have hn0 : n = 0 := by
                    have : ¬ item.«end».val > item.head.val := by simpa [UScalar.lt_equiv] using hne
                    omega
                  have hsk : Sg (8 - T'.length) (seg (bs b.val) p.val e0) ↔ Sg (8 - T'.length) (seg (bs b.val) (p.val + hl + n) e0) := by
                    rw [hSg]
                    exact ⟨fun ⟨_, _, h⟩ => h, fun h => ⟨hstrict, fun _ => Or.inl hn0, h⟩⟩
                  refine (WP.spec_ok _).mpr ⟨canInv_true ends item.«end» (e0 :: T') hT ?_ hlen9 ?_, ?_⟩
                  · exact ⟨by omega, he0n, hVT'⟩
                  · rw [hP]; simp only [GoodT]; rw [h3]; exact and_congr hsk Iff.rfl
                  · first | omega | (simp; omega) | simp
              · -- not a list
                simp only [hil, Bool.false_eq_true, if_false]
                have hsk : Sg (8 - T'.length) (seg (bs b.val) p.val e0) ↔ Sg (8 - T'.length) (seg (bs b.val) (p.val + hl + n) e0) := by
                  rw [hSg]
                  exact ⟨fun ⟨_, _, h⟩ => h, fun h => ⟨hstrict, fun hl' => absurd hl' hil, h⟩⟩
                refine (WP.spec_ok _).mpr ⟨canInv_true ends item.«end» (e0 :: T') hT ?_ hlen9 ?_, ?_⟩
                · exact ⟨by omega, he0n, hVT'⟩
                · rw [hP]; simp only [GoodT]; rw [h3]; exact and_congr hsk Iff.rfl
                · first | omega | (simp; omega) | simp
            · simp only [hst, Bool.false_eq_true, if_false]
              refine (WP.spec_ok _).mpr ⟨canInv_fail ends p ?_, ?_⟩
              · intro hPP
                have := (hSg.mp (hP.mp hPP).1).1
                apply hst
                rw [hsb]
                exact this
              · first | omega | (simp; omega) | simp
  · exact h0


theorem decs_whole {s : List Nat} {l : Bool} {hl n : Nat} (h : hd s = some (l, hl, n)) (hn : hl + n = s.length)
    {xs : List Item} (hx : decs s = some xs) : ∃ x, xs = [x] := by
  rw [decs_hd_some h] at hx
  have hnlt : ¬ s.length < hl + n := by omega
  rw [if_neg hnlt] at hx
  have hd0 : s.drop (hl + n) = [] := List.drop_eq_nil_of_le (by omega)
  by_cases hL : l = true
  · rw [if_pos hL] at hx
    cases hp : decs ((s.drop hl).take n) with
    | none => rw [hp] at hx; simp at hx
    | some ys =>
      rw [hp] at hx
      simp only [hd0, decs_nil, Option.map_some, Option.some.injEq] at hx
      exact ⟨_, hx.symm⟩
  · rw [if_neg hL] at hx
    by_cases hb : badSingle hl ((s.drop hl).take n) = true
    · rw [if_pos hb] at hx; simp at hx
    · rw [if_neg hb] at hx
      simp only [hd0, decs_nil, Option.map_some, Option.some.injEq] at hx
      exact ⟨_, hx.symm⟩

theorem seg_whole (B : List Nat) : seg B 0 B.length = B := by simp [seg]

theorem is_canonical_spec (b : Slice Std.U8) :
    rlp.is_canonical b ⦃ r => r = true ↔ ∃ x, depthOk 8 x = true ∧ bs b.val = enc x ⦄ := by
  have hBy := bs_bytes b.val
  have hBl : (bs b.val).length = b.length := by simp [bs]
  have hb64 : b.length < 2 ^ 64 := by
    have h := usize_lt (Slice.len b)
    rwa [Slice.len_val] at h
  have hbb : b.val.length = b.length := rfl
  have hP : (∃ x, depthOk 8 x = true ∧ bs b.val = enc x) →
      ∃ x, depthOk 8 x = true ∧ bs b.val = enc x ∧ Fits x ∧ (enc x).length = b.length := by
    rintro ⟨x, hd, hx⟩
    have hlen : (enc x).length = b.length := by rw [← hx, hBl]
    exact ⟨x, hd, hx, fits_of_enc_length x (by omega), hlen⟩
  unfold rlp.is_canonical
  refine WP.spec_bind (read_spec b) ?_
  intro o ho
  cases o with
  | none =>
    refine (WP.spec_ok _).mpr ?_
    constructor
    · intro h; simp at h
    · intro hp
      obtain ⟨x, hd, hx, hf, hlen⟩ := hP hp
      have := readL_enc x hf (bs b.val) [] (by rw [hx]; simp) 0 b.length (by omega)
      rw [this] at ho
      simp at ho
  | some top =>
    simp only [Option.map_some] at ho
    have ho' : readL (bs b.val) 0 b.length = some (top.is_list, top.start.val, top.head.val, top.«end».val) := ho.symm
    by_cases hend : (top.«end» != Slice.len b) = true
    · simp only [hend, if_true]
      refine (WP.spec_ok _).mpr ⟨fun h => by simp at h, fun hp => ?_⟩
      obtain ⟨x, hd, hx, hf, hlen⟩ := hP hp
      have := readL_enc x hf (bs b.val) [] (by rw [hx]; simp) 0 b.length (by omega)
      rw [this] at ho'
      simp only [Option.some.injEq, Prod.mk.injEq] at ho'
      simp [UScalar.eq_equiv, Slice.len_val] at hend
      omega
    · simp only [hend, if_false]
      have hend' : top.«end».val = b.length := by simpa [UScalar.eq_equiv, Slice.len_val] using hend
      obtain ⟨hl, nn, hdl1, hn1, h1, h2, h3⟩ := readL_some ho'
      have hpos := hdl_pos hdl1
      have hnew : (alloc.vec.Vec.new Std.Usize).val.length < Std.Usize.max := by
        have := usize_max_big
        simp
        omega
      try dsimp only
      refine WP.spec_bind (alloc.vec.Vec.push_spec (alloc.vec.Vec.new Std.Usize) (Slice.len b) hnew) ?_
      intro ends hends
      have hv : ends.val.map (·.val) = [b.length] := by simp [hends, Slice.len_val]
      refine is_canonical_loop_spec b _ ends 0#usize (canInv_true ends 0#usize [b.length] hv ?_ (by simp) ?_)
      · refine ⟨by simp, by omega, trivial⟩
      · have hseg : seg (bs b.val) 0 b.length = bs b.val := by rw [← hBl]; exact seg_whole _
        simp only [GoodT, and_true, hseg, show (0#usize).val = 0 from rfl, List.length_nil, Nat.sub_zero]
        constructor
        · rintro ⟨x, hd, hx⟩
          have hlenx : (enc x).length = b.length := by rw [← hx, hBl]
          have hf : Fits x := fits_of_enc_length x (by omega)
          refine ⟨[x], ?_, by simp [allDepthOk, hd]⟩
          rw [hx]
          have := decs_enc x hf []
          simpa [decs_nil] using this
        · rintro ⟨xs, hdx, hall⟩
          have hne : bs b.val ≠ [] := by
            intro h
            rw [h] at hdl1
            simp [hdl] at hdl1
          have hdl1' : hdl (bs b.val) (bs b.val).length = some (top.is_list, hl, nn) := by
            rw [hBl]; simpa using hdl1
          have hdB := hd_eq (bs b.val) hBy
          rw [hdl1'] at hdB
          simp only at hdB
          have hhd : hd (bs b.val) = some (top.is_list, hl, nn) := by
            by_cases hc : (hl ≤ 1 ∨ ((bs b.val)[1]? ≠ some 0 ∧ 56 ≤ nn))
            · rw [if_pos hc] at hdB; exact hdB
            · rw [if_neg hc] at hdB
              exact absurd ⟨xs, hdx, hall⟩ (not_Sg_of_hd_none hdB hne)
          obtain ⟨x, rfl⟩ := decs_whole hhd (by omega) hdx
          have henc := encs_of_decs _ _ le_rfl hBy [x] hdx
          refine ⟨x, ?_, ?_⟩
          · simpa [allDepthOk] using hall
          · simpa [encs] using henc.symm

end zk_rlp.Proof
