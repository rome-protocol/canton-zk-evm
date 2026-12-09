-- Needs no review (see Proofs.lean). The loop of header::check that reads the transactions: what it keeps of the list.
import ZkRlp.CheckSmall
import ZkRlp.CheckPure
import ZkRlp.CheckCount
import ZkRlp.Canon5
import ZkRlp.TrieRec2
open Aeneas Aeneas.Std Result ControlFlow
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace zk_rlp.Proof
open zk_rlp OstiaRlp
open zk_rlp.Spec (bs isList payload hdrLen IsView IsViews)

/-- The place of the value of an item of the transaction list: a list is its own encoding, a string its contents. -/
def vspan (it : rlp.Item) : rlp.Span := { start := if it.is_list then it.start else it.head, «end» := it.«end» }

/-- The bytes of `txs` a span covers. -/
def spanBytes (txs : Slice Std.U8) (sp : rlp.Span) : List Nat := ((bs txs.val).drop sp.start.val).take (sp.«end».val - sp.start.val)

/-- What the trie holds for an item of the transaction list: a string's contents, a list's encoding. -/
def txValue : Item → List Nat
  | .str s => s
  | .list xs => enc (.list xs)

def Ssum (l : List rlp.Item) : Nat := (l.map (fun it => it.«end».val - it.start.val)).sum

theorem Ssum_take_le (T : Nat) (l : List rlp.Item) (hpw : l.Pairwise (fun a c => a.«end».val ≤ c.start.val))
    (hb : ∀ it ∈ l, it.start.val ≤ it.«end».val ∧ it.«end».val ≤ T) (k : Nat) : Ssum (l.take k) ≤ T := by
  have := sum_le_of_pairwise T (l.take k) 0 (List.Pairwise.sublist (List.take_sublist _ _) hpw)
    (fun it hit => by have := hb it (List.mem_of_mem_take hit); omega)
  simpa [Ssum] using this

theorem ts_step (f : rlp.Item → List Nat) (L : List rlp.Item) (t : rlp.Item) (ag again2 : List Nat) (ts : List Item) (y : Item)
    (h1 : ag = encs ts) (h2 : L.map f = ts.map txValue) (hP : again2 = ag ++ enc y) (hy : txValue y = f t)
    (hd : isList y = true → depthOk 8 y = true) (hdep : ∀ s ∈ ts, isList s = true → depthOk 8 s = true) :
    again2 = encs (ts ++ [y]) ∧ (L ++ [t]).map f = (ts ++ [y]).map txValue ∧
      ∀ s ∈ ts ++ [y], isList s = true → depthOk 8 s = true := by
  refine ⟨?_, ?_, ?_⟩
  · rw [hP, h1, encs_append]; simp [encs]
  · simp [h2, hy]
  · intro s hs
    rcases List.mem_append.mp hs with hs | hs
    · exact hdep s hs
    · rw [List.mem_singleton.mp hs]; exact hd

theorem list_head_of_enc (x : Item) (hf : Fits x) (f : Nat) (h : (enc x).head? = some f) (hf192 : 192 ≤ f) : isList x = true := by
  cases x with
  | str s =>
    have := enc_str_head hf h
    omega
  | list xs => rfl


theorem check_loop_spec (txs : Slice Std.U8) (list : alloc.vec.Vec rlp.Item)
    (hT : 10 * txs.length + 100 ≤ Std.Usize.max)
    (hitems : ∀ it ∈ list.val, it.start.val ≤ it.head.val ∧ it.head.val ≤ it.«end».val ∧ it.«end».val ≤ txs.length)
    (hpw : list.val.Pairwise (fun a c => a.«end».val ≤ c.start.val)) (hcount : list.length ≤ txs.length) :
    ∀ (values : alloc.vec.Vec rlp.Span) (again : alloc.vec.Vec Std.U8) (ok1 : Bool) (i : Std.Usize),
      i.val ≤ list.length → values.val = (list.val.take i.val).map vspan →
      again.length ≤ Ssum (list.val.take i.val) + 9 * i.val →
      (ok1 = true → ∃ ts : List Item, bs again.val = encs ts ∧
          (list.val.take i.val).map (fun it => spanBytes txs (vspan it)) = ts.map txValue ∧
          ∀ t ∈ ts, isList t = true → depthOk 8 t = true) →
      header.check_loop0 txs list values again ok1 i ⦃ r =>
        r.1.val = list.val.map vspan ∧ r.2.1.length ≤ 10 * txs.length ∧
        (r.2.2 = true → ∃ ts : List Item, bs r.2.1.val = encs ts ∧
          list.val.map (fun it => spanBytes txs (vspan it)) = ts.map txValue ∧
          ∀ t ∈ ts, isList t = true → depthOk 8 t = true) ⦄ := by
  intro values again ok1 i hi hvals hagain hts0
  unfold header.check_loop0
  have hbig := usize_max_big
  have hlt64 := usize_max_lt
  have hbnd : ∀ it ∈ list.val, it.start.val ≤ it.«end».val ∧ it.«end».val ≤ txs.length := fun it hit =>
    ⟨le_trans (hitems it hit).1 (hitems it hit).2.1, (hitems it hit).2.2⟩
  have hSle := Ssum_take_le txs.length list.val hpw hbnd
  apply loop.spec_decr_nat (fun x : (alloc.vec.Vec rlp.Span) × (alloc.vec.Vec Std.U8) × Bool × Std.Usize => list.length - x.2.2.2.val)
    (fun x => x.2.2.2.val ≤ list.length ∧ x.1.val = (list.val.take x.2.2.2.val).map vspan ∧
      x.2.1.length ≤ Ssum (list.val.take x.2.2.2.val) + 9 * x.2.2.2.val ∧
      (x.2.2.1 = true → ∃ ts : List Item, bs x.2.1.val = encs ts ∧
        (list.val.take x.2.2.2.val).map (fun it => spanBytes txs (vspan it)) = ts.map txValue ∧
        ∀ t ∈ ts, isList t = true → depthOk 8 t = true))
  · rintro ⟨vs, ag, okb, j⟩ ⟨hj, hvs, hag, hts⟩
    simp only at hj hvs hag hts
    unfold header.check_loop0.body
    by_cases hlt : j < alloc.vec.Vec.len list
    · simp only [hlt, if_true]
      have hj' : j.val < list.length := by simpa [UScalar.lt_equiv] using hlt
      have hjl : j.val < list.val.length := hj'
      try simp only [alloc.vec.Vec.index_slice_index]
      step with (alloc.vec.Vec.index_usize_spec list j hj') as ⟨t, ht⟩
      have htmem : t ∈ list.val := by rw [ht]; exact List.getElem_mem _
      obtain ⟨hts1, hts2, hts3⟩ := hitems t htmem
      have htake : list.val.take (j.val + 1) = list.val.take j.val ++ [t] := by
        rw [List.take_succ, show list.val[j.val]? = some t by rw [ht]; simp [List.getElem?_eq_getElem hjl]]
        rfl
      have hS : Ssum (list.val.take (j.val + 1)) = Ssum (list.val.take j.val) + (t.«end».val - t.start.val) := by
        rw [htake]; simp [Ssum]
      have hSj := hSle (j.val + 1)
      have hSj0 := hSle j.val
      have hcnt : j.val + 1 ≤ txs.length := by omega
      have hsp : (vspan t).start.val ≤ t.«end».val ∧ t.start.val ≤ (vspan t).start.val := by
        cases hil : t.is_list <;> simp [vspan, hil] <;> omega
      rw [show (if t.is_list then (ok t.start : Result Std.Usize) else ok t.head) = ok (vspan t).start by
        cases hil : t.is_list <;> simp [vspan, hil]]
      try simp only [Std.bind_tc_ok]
      have hpush : vs.length < Std.Usize.max := by
        have : vs.val.length = j.val := by rw [hvs]; simp; omega
        have h5 : vs.val.length = vs.length := rfl
        omega
      step as ⟨values1, hvalues1⟩
      have hnewvals : values1.val = (list.val.take (j.val + 1)).map vspan := by
        rw [hvalues1, hvs, htake]
        simp only [List.map_append, List.map_cons, List.map_nil]
        rfl
      by_cases hgt : t.«end» > (vspan t).start
      · simp only [hgt, if_true]
        have hgt' : (vspan t).start.val < t.«end».val := by simpa [UScalar.lt_equiv] using hgt
        have hi3b : (vspan t).start.val < txs.length := by omega
        step as ⟨i3, hi3⟩
        have hr0 : ({ start := (vspan t).start, «end» := t.«end» } : core.ops.range.Range Std.Usize).start ≤
            ({ start := (vspan t).start, «end» := t.«end» } : core.ops.range.Range Std.Usize).«end» := by
          show (vspan t).start.val ≤ t.«end».val; omega
        have hr1 : ({ start := (vspan t).start, «end» := t.«end» } : core.ops.range.Range Std.Usize).«end» ≤ txs.length := by
          show t.«end».val ≤ txs.length; omega
        by_cases hge : i3 >= 192#u8
        · simp only [hge, if_true]
          step with (core.slice.index.SliceIndexRangeUsizeSlice.index.step_spec { start := (vspan t).start, «end» := t.«end» } txs hr0 hr1) as ⟨s, hs, hsl⟩
          have hsb : bs s.val = spanBytes txs (vspan t) := by
            rw [hs]; simp [spanBytes, bs, List.slice, vspan]
          step with (is_canonical_spec s) as ⟨b, hb⟩
          by_cases hbb : b = true
          · simp only [hbb, if_true]
            obtain ⟨x, hxd, hsx⟩ := hb.mp hbb
            have hsl' : s.length = t.«end».val - (vspan t).start.val := by simpa using hsl
            have hext : ag.length + s.length ≤ Std.Usize.max := by omega
            step as ⟨again2, hagain2⟩
            have hj1' : j.val + 1 ≤ Std.Usize.max := by omega
            step as ⟨j1, hj1⟩
            try simp only [WP.spec_ok]
            have hlen2 : again2.val.length = ag.val.length + s.val.length := by simp [hagain2]
            have h6 : again2.val.length = again2.length := rfl
            have h7 : ag.val.length = ag.length := rfl
            have h8 : s.val.length = s.length := rfl
            refine ⟨by omega, by rw [hj1]; exact hnewvals, by rw [hj1, hS]; omega, ?_, by omega⟩
            intro hok
            obtain ⟨ts, h1, h2, h3⟩ := hts hok
            have hxlen : (enc x).length = s.length := by
              have := congrArg List.length hsx
              simpa [bs] using this.symm
            have hxF : Fits x := fits_of_enc_length x (by omega)
            have hhead : (enc x).head? = some i3.val := by
              rw [← hsx, List.head?_eq_getElem?, hsb]
              have hn : 0 < t.«end».val - (vspan t).start.val := by omega
              have hve : ((vspan t).«end»).val = t.«end».val := rfl
              simp [spanBytes, List.getElem?_take, hn, hve, List.getElem?_drop, bs, hi3, List.getElem?_eq_getElem (show (vspan t).start.val < txs.val.length from hi3b)]
              try omega
            have h192 : 192 ≤ i3.val := by simpa [ge_iff_le, UScalar.le_equiv] using hge
            have hxl : isList x = true := list_head_of_enc x hxF i3.val hhead h192
            obtain ⟨xs', rfl⟩ : ∃ xs', x = Item.list xs' := by
              cases x with
              | str s' => simp [isList] at hxl
              | list xs' => exact ⟨xs', rfl⟩
            have hP : bs again2.val = bs ag.val ++ enc (Item.list xs') := by
              rw [hagain2, bs_append, hsx]
            have hy : txValue (Item.list xs') = spanBytes txs (vspan t) := by
              rw [← hsb, hsx]; rfl
            have hst := ts_step (fun it => spanBytes txs (vspan it)) (list.val.take j.val) t (bs ag.val) (bs again2.val) ts (Item.list xs')
              h1 h2 hP hy (fun _ => hxd) h3
            rw [hj1, htake]
            exact ⟨ts ++ [Item.list xs'], hst⟩
          · have hbf : b = false := by simpa using hbb
            simp only [hbf, Bool.false_eq_true, if_false]
            have hj1' : j.val + 1 ≤ Std.Usize.max := by omega
            step as ⟨j1, hj1⟩
            try simp only [WP.spec_ok]
            refine ⟨by omega, by rw [hj1]; exact hnewvals, by rw [hj1, hS]; omega, by simp, by omega⟩
        · simp only [hge, if_false]
          step with (core.slice.index.SliceIndexRangeUsizeSlice.index.step_spec { start := (vspan t).start, «end» := t.«end» } txs hr0 hr1) as ⟨s, hs, hsl⟩
          have hsb : bs s.val = spanBytes txs (vspan t) := by
            rw [hs]; simp [spanBytes, bs, List.slice, vspan]
          have hsl' : s.length = t.«end».val - (vspan t).start.val := by simpa using hsl
          step with (string_spec s (by have := usize_max_big; omega)) as ⟨v, hv⟩
          have hvl : v.length ≤ s.length + 9 := by
            have h5 : (bs s.val).length = s.length := by simp [bs]
            have h2 := length_encStr (bs s.val) (by have := usize_max_lt; omega)
            have h3 : (bs v.val).length = v.length := by simp [bs]
            have h5 : (bs s.val).length = s.length := by simp [bs]
            rw [hv] at h3
            omega
          have hext : ag.length + (alloc.vec.Vec.deref v).length ≤ Std.Usize.max := by
            rw [deref_length]; omega
          step as ⟨again2, hagain2⟩
          have hj1' : j.val + 1 ≤ Std.Usize.max := by omega
          step as ⟨j1, hj1⟩
          try simp only [WP.spec_ok]
          have hlen2 : again2.val.length = ag.val.length + v.val.length := by simp [hagain2, deref_val]
          have h6 : again2.val.length = again2.length := rfl
          have h7 : ag.val.length = ag.length := rfl
          have h8 : v.val.length = v.length := rfl
          refine ⟨by omega, by rw [hj1]; exact hnewvals, by rw [hj1, hS]; omega, ?_, by omega⟩
          intro hok
          obtain ⟨ts, h1, h2, h3⟩ := hts hok
          have hP : bs again2.val = bs ag.val ++ enc (.str (bs s.val)) := by
            rw [hagain2, bs_append, deref_val, hv]; rfl
          have hy : txValue (.str (bs s.val)) = spanBytes txs (vspan t) := by simp [txValue, hsb]
          have hst := ts_step (fun it => spanBytes txs (vspan it)) (list.val.take j.val) t (bs ag.val) (bs again2.val) ts (.str (bs s.val))
            h1 h2 hP hy (by intro h; simp [isList] at h) h3
          rw [hj1, htake]
          exact ⟨ts ++ [.str (bs s.val)], hst⟩
      · simp only [hgt, if_false]
        have hgt' : ¬ (vspan t).start.val < t.«end».val := by simpa [UScalar.lt_equiv] using hgt
        have hr0 : ({ start := (vspan t).start, «end» := t.«end» } : core.ops.range.Range Std.Usize).start ≤
            ({ start := (vspan t).start, «end» := t.«end» } : core.ops.range.Range Std.Usize).«end» := by
          show (vspan t).start.val ≤ t.«end».val; omega
        have hr1 : ({ start := (vspan t).start, «end» := t.«end» } : core.ops.range.Range Std.Usize).«end» ≤ txs.length := by
          show t.«end».val ≤ txs.length; omega
        step with (core.slice.index.SliceIndexRangeUsizeSlice.index.step_spec { start := (vspan t).start, «end» := t.«end» } txs hr0 hr1) as ⟨s, hs, hsl⟩
        have hsb : bs s.val = spanBytes txs (vspan t) := by
          rw [hs]; simp [spanBytes, bs, List.slice, vspan]
        have hsl' : s.length = t.«end».val - (vspan t).start.val := by simpa using hsl
        step with (string_spec s (by have := usize_max_big; omega)) as ⟨v, hv⟩
        have hvl : v.length ≤ s.length + 9 := by
          have h5 : (bs s.val).length = s.length := by simp [bs]
          have h2 := length_encStr (bs s.val) (by have := usize_max_lt; omega)
          have h3 : (bs v.val).length = v.length := by simp [bs]
          have h5 : (bs s.val).length = s.length := by simp [bs]
          rw [hv] at h3
          omega
        have hext : ag.length + (alloc.vec.Vec.deref v).length ≤ Std.Usize.max := by
          rw [deref_length]; omega
        step as ⟨again2, hagain2⟩
        have hj1' : j.val + 1 ≤ Std.Usize.max := by omega
        step as ⟨j1, hj1⟩
        try simp only [WP.spec_ok]
        have hlen2 : again2.val.length = ag.val.length + v.val.length := by simp [hagain2, deref_val]
        have h6 : again2.val.length = again2.length := rfl
        have h7 : ag.val.length = ag.length := rfl
        have h8 : v.val.length = v.length := rfl
        refine ⟨by omega, by rw [hj1]; exact hnewvals, by rw [hj1, hS]; omega, ?_, by omega⟩
        intro hok
        obtain ⟨ts, h1, h2, h3⟩ := hts hok
        have hP : bs again2.val = bs ag.val ++ enc (.str (bs s.val)) := by
          rw [hagain2, bs_append, deref_val, hv]; rfl
        have hy : txValue (.str (bs s.val)) = spanBytes txs (vspan t) := by simp [txValue, hsb]
        have hst := ts_step (fun it => spanBytes txs (vspan it)) (list.val.take j.val) t (bs ag.val) (bs again2.val) ts (.str (bs s.val))
          h1 h2 hP hy (by intro h; simp [isList] at h) h3
        rw [hj1, htake]
        exact ⟨ts ++ [.str (bs s.val)], hst⟩
    · simp only [hlt, if_false, WP.spec_ok]
      have hjn : j.val = list.length := by
        have : ¬ j.val < list.length := by simpa [UScalar.lt_equiv] using hlt
        omega
      have hall : list.val.take j.val = list.val := by
        rw [hjn]; exact List.take_length
      have hSall := hSle j.val
      have hcl : list.val.length = list.length := rfl
      refine ⟨by rw [hvs, hall], by omega, ?_⟩
      intro hok
      have := hts hok
      rwa [hall] at this
  · exact ⟨hi, hvals, hagain, hts0⟩

end zk_rlp.Proof
