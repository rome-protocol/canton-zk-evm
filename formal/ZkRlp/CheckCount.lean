-- Needs no review (see Proofs.lean). `list` gives no more items than the input has bytes: the loop of ListProofs.lean again, with the count of the items kept.
import ZkRlp.ListProofs
open Aeneas Aeneas.Std Result ControlFlow
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace zk_rlp.Proof
open zk_rlp OstiaRlp
open zk_rlp.Spec (bs isList payload hdrLen IsView IsViews)

theorem items_loop_count (b : Slice Std.U8) (lim h0 : Std.Usize) (hlim : lim.val ≤ b.length)
    (items : alloc.vec.Vec rlp.Item) (p : Std.Usize) (hp : p.val ≤ lim.val) (hh : h0.val ≤ p.val)
    (hit : ItemsOk b lim.val items.val p.val ∧ items.length ≤ p.val - h0.val) :
    rlp.list_loop b lim items p true ⦃ r => r.2 = true → ItemsOk b lim.val r.1.val lim.val ∧ r.1.length ≤ lim.val - h0.val ⦄ := by
  unfold rlp.list_loop
  apply loop.spec_decr_nat
    (fun x : (alloc.vec.Vec rlp.Item) × Std.Usize × Bool => if x.2.2 = true then lim.val - x.2.1.val + 1 else 0)
    (fun x => x.2.2 = true → (x.2.1.val ≤ lim.val ∧ h0.val ≤ x.2.1.val ∧ ItemsOk b lim.val x.1.val x.2.1.val ∧ x.1.length ≤ x.2.1.val - h0.val))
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
          have hle := hdl_le hdl1
          have hlm : lim.val ≤ Std.Usize.max := by scalar_tac
          have hpush : items.length < Std.Usize.max := by omega
          have hhead : item.is_list = true → ∃ f, (bs b.val)[item.start.val]? = some f ∧ 192 ≤ f := by
            intro hil
            rw [hil] at hdl1
            obtain ⟨f, hf1, hf2⟩ := hdl_list_head hdl1
            refine ⟨f, ?_, hf2⟩
            rw [h1]
            simpa [List.head?_drop] using hf1
          step as ⟨items1, hitems1⟩
          try simp only [WP.spec_ok]
          refine ⟨fun _ => ⟨by omega, by omega, ⟨?_, ?_⟩, ?_⟩, by simp; omega⟩
          · intro it hit'
            have hit'' : it ∈ items.val ++ [item] := by rw [← hitems1]; exact hit'
            simp only [List.mem_append, List.mem_singleton] at hit''
            rcases hit'' with hit' | rfl
            · have := hit.1 it hit'
              exact ⟨this.1, this.2.1, this.2.2.1, by omega, this.2.2.2.2⟩
            · exact ⟨by omega, by omega, by omega, by omega, hhead⟩
          · rw [hitems1, List.pairwise_append]
            refine ⟨hit.2, by simp, ?_⟩
            intro a ha c hc
            simp only [List.mem_singleton] at hc
            subst hc
            have := (hit.1 a ha).2.2.2.1
            omega
          · have hvv : items.val.length = items.length := rfl
            have h1v : items1.val.length = items1.length := rfl
            simp [hitems1]; omega
      · simp only [hlt, if_false, WP.spec_ok]
        have hge : p.val = lim.val := by
          have : ¬ p.val < lim.val := by simpa [UScalar.lt_equiv] using hlt
          omega
        intro _
        have hit' := hit
        rw [hge] at hit'
        exact ⟨hit', by rw [hge] at hlen; exact hlen⟩
  · intro _
    exact ⟨hp, hh, hit.1, hit.2⟩

theorem list_count (b : Slice Std.U8) :
    rlp.list b ⦃ r => ∀ v, r = some v → v.length ≤ b.length ∧
      (∀ it ∈ v.val, it.start.val ≤ it.head.val ∧ it.head.val ≤ it.«end».val ∧ it.«end».val ≤ b.length) ∧
      v.val.Pairwise (fun a c => a.«end».val ≤ c.start.val) ⦄ := by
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
        have hle := hdl_le hdl1
        have hhd : outer.head.val ≤ outer.«end».val := by omega
        have hend : outer.«end».val ≤ b.length := by omega
        refine WP.spec_bind (items_loop_count b outer.«end» outer.head hend (alloc.vec.Vec.new rlp.Item) outer.head hhd le_rfl
          ⟨⟨by simp, by simp⟩, by simp⟩) ?_
        rintro ⟨items, ok1⟩ hitems
        simp only at hitems
        by_cases hok : ok1 = true
        · simp only [hok, if_true]
          refine (WP.spec_ok (some items)).mpr ?_
          intro v hv
          cases hv
          have := hitems hok
          refine ⟨by omega, fun it hit => ?_, this.1.2⟩
          have h := this.1.1 it hit
          exact ⟨h.1, h.2.1, by omega⟩
        · simp only [hok, Bool.false_eq_true, if_false]
          refine (WP.spec_ok none).mpr ?_
          intro v hv
          cases hv
    · simp only [hil, Bool.false_eq_true, if_false, WP.spec_ok]
      simp

end zk_rlp.Proof
