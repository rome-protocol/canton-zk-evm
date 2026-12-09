-- Needs no review (see Proofs.lean). trie::node returns the encoding of the trie's node (OstiaRlp/Trie.lean).
import ZkRlp.TrieRec2
open Aeneas Aeneas.Std Result ControlFlow
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace zk_rlp.Proof
open zk_rlp OstiaRlp
open zk_rlp.Spec (bs)

theorem agreeAt_eq (keys : alloc.vec.Vec (alloc.vec.Vec Std.U8)) (KF : Nat → List Nat) (L : List Nat) (e0 d j : Nat)
    (hK : ∀ x ∈ L, kk keys x = KF x) (he0 : e0 ∈ L) :
    agreeAt keys L e0 d j = agreeK KF L e0 d j := by
  unfold agreeAt agreeK
  rw [Bool.eq_iff_iff]
  simp only [List.all_eq_true]
  constructor
  · intro h x hx
    have := h x hx
    rwa [hK x hx, hK e0 he0] at this
  · intro h x hx
    have := h x hx
    rwa [hK x hx, hK e0 he0]

theorem agree_all {KF : Nat → List Nat} {L : List Nat} {e0 d t : Nat} (h : agreeK KF L e0 d t = true) :
    ∀ x ∈ L, (KF x)[d + t]? = (KF e0)[d + t]? := by
  unfold agreeK at h
  rw [List.all_eq_true] at h
  intro x hx
  simpa using h x hx

theorem node_main {K : Type} {KI : Keccak K} {kc : List Nat → List Nat} {keys : alloc.vec.Vec (alloc.vec.Vec Std.U8)} {data : Slice Std.U8}
    {spans : alloc.vec.Vec rlp.Span} {KF VF : Nat → List Nat} (env : Env KI kc keys data spans KF VF) :
    ∀ (μ : Nat) (idxs : alloc.vec.Vec Std.Usize) (depth : Std.Usize) (F : Nat), 18 - depth.val = μ → depth.val ≤ 18 →
      TInv keys.length spans.length KF (idxs.val.map (·.val)) depth.val →
      (∀ x ∈ idxs.val.map (·.val), (KF x).length + 1 ≤ F + depth.val) →
      NodeOk KI kc keys data spans KF VF idxs depth F := by
  intro μ
  induction μ using Nat.strong_induction_on with
  | _ μ IH =>
  intro idxs depth F hμ hd18 hinv hF
  unfold NodeOk
  rw [trie.node]
  have hbig := usize_max_big
  have hdl := env.dlen
  by_cases h1 : alloc.vec.Vec.len idxs = 1#usize
  · -- a leaf
    simp only [h1, if_true]
    have hl1 : idxs.length = 1 := by
      have := congrArg UScalar.val h1
      simpa using this
    obtain ⟨x, hx⟩ := List.length_eq_one_iff.mp hl1
    try simp only [alloc.vec.Vec.index_slice_index]
    step with (alloc.vec.Vec.index_usize_spec idxs 0#usize (by simp [hl1])) as ⟨i1, hi1⟩
    have h3 : idxs.val[0]? = some i1 := by
      rw [hi1]; simp [List.getElem?_eq_getElem (show 0 < idxs.val.length by simp [hx])]
    have hxi1 : x = i1 := by rw [hx] at h3; simpa using h3
    have hxi : idxs.val = [i1] := by rw [hx, hxi1]
    have hLi : idxs.val.map (·.val) = [i1.val] := by rw [hxi]; rfl
    have hxL : i1.val ∈ idxs.val.map (·.val) := by rw [hLi]; simp
    obtain ⟨hxk, hxs⟩ := hinv.inb _ hxL
    have hKx := env.keyv i1.val hxk
    have hdv : depth.val ≤ (KF i1.val).length := hinv.ag.1 _ hxL
    have h18x := env.k18 i1.val hxk
    obtain ⟨sp, hsp, hsp1, hsp2, hVx⟩ := env.spanv i1.val hxs
    try simp only [alloc.vec.Vec.index_slice_index]
    step with (alloc.vec.Vec.index_usize_spec keys i1 hxk) as ⟨v, hv⟩
    have hvk0 : kk keys i1.val = bs v.val := by
      simp [kk, Kd, hv, List.getElem?_map, List.getElem?_eq_getElem hxk]
    have hvk : bs v.val = KF i1.val := by rw [← hvk0, hKx]
    have hvl : v.length = (KF i1.val).length := by
      have := congrArg List.length hvk
      simpa [bs] using this
    have hrf : ({ start := depth } : core.ops.range.RangeFrom Std.Usize).start ≤ v.length := by
      show depth.val ≤ v.length
      omega
    step with (alloc.vec.Vec.index_RangeFrom_spec v { start := depth } hrf) as ⟨s, hs, hsl⟩
    have hbs : bs s.val = (KF i1.val).drop depth.val := by
      rw [hs, ← hvk]
      simp [bs, List.map_drop]
    have hsl18 : s.length ≤ 100 := by
      omega
    have hn16 : ∀ n ∈ bs s.val, n < 16 := by
      rw [hbs]
      intro n hn
      exact env.k16 _ hxk n (List.mem_of_mem_drop hn)
    step with (hex_prefix_spec s true hsl18 hn16) as ⟨v1, hv1⟩
    have hhp := length_hexPrefix true ((KF i1.val).drop depth.val)
    have hdrop : ((KF i1.val).drop depth.val).length ≤ 18 := by simp; omega
    have hv1len : v1.length ≤ 20 := by
      have h2 := congrArg List.length hv1
      have h3 : (bs v1.val).length = v1.length := by simp [bs]
      rw [hbs] at h2
      omega
    step with (string_spec (alloc.vec.Vec.deref v1) (by rw [deref_length]; omega)) as ⟨leaf, hleaf⟩
    have hleafv : bs leaf.val = encStr (hexPrefix true ((KF i1.val).drop depth.val)) := by
      rw [hleaf, deref_val, hv1, hbs]
    have hleafl : leaf.length ≤ 40 := by
      have h2 := length_encStr (hexPrefix true ((KF i1.val).drop depth.val)) (by omega)
      have h3 : (bs leaf.val).length = leaf.length := by simp [bs]
      rw [hleafv] at h3
      omega
    try simp only [alloc.vec.Vec.index_slice_index]
    step with (alloc.vec.Vec.index_usize_spec spans i1 hxs) as ⟨sp', hsp'⟩
    have h2 : spans.val[i1.val]? = some sp' := by
      rw [hsp']; simp [List.getElem?_eq_getElem hxs]
    have hsp'sp : sp' = sp := Option.some.inj (h2.symm.trans hsp)
    have hr0 : sp'.start.val ≤ sp'.«end».val := by rw [hsp'sp]; exact hsp1
    have hr1 : sp'.«end».val ≤ data.length := by rw [hsp'sp]; exact hsp2
    have hr0' : ({ start := sp'.start, «end» := sp'.«end» } : core.ops.range.Range Std.Usize).start ≤
        ({ start := sp'.start, «end» := sp'.«end» } : core.ops.range.Range Std.Usize).«end» := by
      show sp'.start.val ≤ sp'.«end».val
      exact hr0
    have hr1' : ({ start := sp'.start, «end» := sp'.«end» } : core.ops.range.Range Std.Usize).«end» ≤ data.length := by
      show sp'.«end».val ≤ data.length
      exact hr1
    step with (core.slice.index.SliceIndexRangeUsizeSlice.index.step_spec { start := sp'.start, «end» := sp'.«end» } data hr0' hr1') as ⟨s3, hs3, hs3l⟩
    have hs3v : bs s3.val = VF i1.val := by
      rw [hVx, ← hsp'sp, hs3]
      simp [bs, List.slice, List.map_drop, List.map_take]
    have hs3len : s3.length ≤ data.length := by
      omega
    step with (string_spec s3 (by omega)) as ⟨v2, hv2⟩
    have hv2v : bs v2.val = encStr (VF i1.val) := by rw [hv2, hs3v]
    have hv2l : v2.length ≤ data.length + 9 := by
      have h2 := length_encStr (VF i1.val) (by
        have h5 : (bs s3.val).length = s3.length := by simp [bs]
        rw [hs3v] at h5
        have := usize_max_lt
        omega)
      have h3 : (bs v2.val).length = v2.length := by simp [bs]
      rw [hv2v] at h3
      have h5 : (bs s3.val).length = s3.length := by simp [bs]
      rw [hs3v] at h5
      omega
    have hext : leaf.length + (alloc.vec.Vec.deref v2).length ≤ Std.Usize.max := by
      rw [deref_length]; omega
    step as ⟨leaf1, hleaf1⟩
    have hl1l : leaf1.length ≤ data.length + 49 := by
      have : leaf1.val.length = leaf.val.length + v2.val.length := by simp [hleaf1, deref_val]
      have h5 : leaf1.val.length = leaf1.length := rfl
      have h6 : leaf.val.length = leaf.length := rfl
      have h7 : v2.val.length = v2.length := rfl
      omega
    step with (list_of_spec (alloc.vec.Vec.deref leaf1) (by rw [deref_length]; omega)) as ⟨r, hr⟩
    obtain ⟨F', rfl⟩ : ∃ F', F = F' + 1 := ⟨F - 1, by have := hF _ hxL; omega⟩
    have hPb : bs (alloc.vec.Vec.deref leaf1).val =
        enc (.str (hexPrefix true ((KF i1.val).drop depth.val))) ++ enc (.str (VF i1.val)) := by
      rw [deref_val, hleaf1, bs_append, hleafv, deref_val, hv2v]
      rfl
    have hlen : (alloc.vec.Vec.deref leaf1).length = (enc (.str (hexPrefix true ((KF i1.val).drop depth.val))) ++ enc (.str (VF i1.val))).length := by
      rw [← hPb]; simp [bs]
    rw [hLi]
    show bs r.val = nodeF kc (F' + 1) depth.val [(KF i1.val, VF i1.val)]
    rw [nodeF_leaf, hr, hPb, hlen]
    rfl
  · -- not a leaf
    simp only [h1, if_false]
    have hl1' : idxs.length ≠ 1 := fun h => h1 (by apply UScalar.eq_of_val_eq; simp [h])
    obtain ⟨i0, rest, hidx0⟩ : ∃ i0 rest, idxs.val = i0 :: rest :=
      List.exists_cons_of_ne_nil (fun h => hinv.ne (by rw [h]; rfl))
    obtain ⟨i1, rest', hrest⟩ : ∃ a r, rest = a :: r := by
      cases rest with
      | nil => exact absurd (show idxs.length = 1 by show idxs.val.length = 1; rw [hidx0]; rfl) hl1'
      | cons a r => exact ⟨a, r, rfl⟩
    have hLfull : idxs.val.map (·.val) = i0.val :: i1.val :: rest'.map (·.val) := by rw [hidx0, hrest]; rfl
    have hmem0 : i0.val ∈ idxs.val.map (·.val) := by rw [hLfull]; simp
    have hmem1 : i1.val ∈ idxs.val.map (·.val) := by rw [hLfull]; simp
    have hne01 : i0.val ≠ i1.val := by
      have := hinv.nodup
      rw [hLfull] at this
      intro h
      rw [h] at this
      simp at this
    have hlong := longer_of_two hinv.pf hinv.ag hmem0 hmem1 hne01
    have hdep17 : depth.val ≤ 17 := by
      have := hlong _ hmem0
      have := hinv.le18 _ hmem0
      omega
    have hpos : 0 < idxs.length := by show 0 < idxs.val.length; rw [hidx0]; simp
    have hi0 : idxs.val[0]? = some i0 := by rw [hidx0]; rfl
    have hInB : InB keys idxs := by
      unfold InB
      intro x hx
      exact (hinv.inb x.val (List.mem_map.mpr ⟨x, hx, rfl⟩)).1
    have hk : ∀ x ∈ idxs.val.map (·.val), kk keys x = KF x := fun x hx => env.keyv x (hinv.inb x hx).1
    have h18k : ∀ x ∈ idxs.val, (kk keys x.val).length ≤ 18 := by
      intro x hx
      have hxL : x.val ∈ idxs.val.map (·.val) := List.mem_map.mpr ⟨x, hx, rfl⟩
      rw [hk _ hxL]
      exact hinv.le18 _ hxL
    have hsafe : SafeAt keys idxs i0.val depth.val := by
      unfold SafeAt
      intro s hall hlt x hx
      have hxL : x.val ∈ idxs.val.map (·.val) := List.mem_map.mpr ⟨x, hx, rfl⟩
      rw [hk _ hxL]
      have hall' : ∀ t < s, ∀ y ∈ idxs.val.map (·.val), (KF y)[depth.val + t]? = (KF i0.val)[depth.val + t]? := by
        intro t ht
        have := hall t ht
        rw [agreeAt_eq keys KF _ _ _ _ hk hmem0] at this
        exact agree_all this
      rw [hk _ hmem0] at hlt
      exact hsafe_of_pf hinv.pf hinv.ag hmem0 s hall' hlt x hxL
    step with (shared_outer_spec keys idxs depth i0 hi0 hInB hd18 h18k hsafe) as ⟨shared, hsh⟩
    have hagfun : agreeAt keys (idxs.val.map (·.val)) i0.val depth.val = agreeK KF (idxs.val.map (·.val)) i0.val depth.val := by
      funext j
      exact agreeAt_eq keys KF _ _ _ _ hk hmem0
    rw [hagfun, hk _ hmem0, hLfull] at hsh
    have hshE : sharedLen depth.val ((KF i0.val, VF i0.val) :: (KF i1.val, VF i1.val) :: Ents KF VF (rest'.map (·.val))) = shared.val := by
      have : shared.val = sharedLen depth.val (Ents KF VF (i0.val :: i1.val :: rest'.map (·.val))) := by
        rw [sharedLen_Ents]; exact hsh
      exact this.symm
    have hrs := run_spec (agreeK KF (i0.val :: i1.val :: rest'.map (·.val)) i0.val depth.val) ((KF i0.val).length - depth.val) 0
    rw [← hsh] at hrs
    obtain ⟨hshn, hshall, _⟩ := hrs
    obtain ⟨F', rfl⟩ : ∃ F', F = F' + 1 := ⟨F - 1, by have := hF _ hmem0; have := hlong _ hmem0; omega⟩
    have hl18 := hinv.le18 _ hmem0
    by_cases hsp : shared > 0#usize
    · -- an extension node
      simp only [hsp, if_true]
      have hshpos : 0 < shared.val := by simpa [UScalar.lt_equiv] using hsp
      have hdsh : depth.val + shared.val ≤ Std.Usize.max := by omega
      step as ⟨j, hj⟩
      have hjv : j.val = depth.val + shared.val := hj
      have hag' : Ag KF (idxs.val.map (·.val)) j.val := by
        rw [hjv]
        refine Ag_ext hinv.ag hmem0 (by omega) (fun t ht x hx => ?_)
        have h5 := agree_all (hshall t ht)
        simp only [Nat.zero_add] at h5
        exact h5 x (by rw [hLfull] at hx; exact hx)
      have tinv' : TInv keys.length spans.length KF (idxs.val.map (·.val)) j.val :=
        ⟨hinv.ne, hinv.nodup, hinv.inb, hinv.pf, hag', hinv.le18⟩
      have hF' : ∀ x ∈ idxs.val.map (·.val), (KF x).length + 1 ≤ F' + j.val := by
        intro x hx
        have := hF x hx
        omega
      have hIH : trie.node KI keys data spans idxs j ⦃ r => bs r.val = nodeF kc F' j.val (Ents KF VF (idxs.val.map (·.val))) ⦄ :=
        IH (18 - j.val) (by omega) idxs j F' rfl (by omega) tinv' hF'
      step with hIH as ⟨v, hv⟩
      step with (reference_spec KI kc env.hk v) as ⟨child, hchild⟩
      try simp only [alloc.vec.Vec.index_slice_index]
      step with (alloc.vec.Vec.index_usize_spec idxs 0#usize (by simpa using hpos)) as ⟨i2, hi2⟩
      have hi2e : i2 = i0 := by
        have h4 : idxs.val[0]? = some i2 := by
          rw [hi2]; simp [List.getElem?_eq_getElem (show 0 < idxs.val.length from hpos)]
        rw [hi0] at h4
        exact (Option.some.inj h4).symm
      have hk0 : i0.val < keys.length := (hinv.inb _ hmem0).1
      try simp only [alloc.vec.Vec.index_slice_index]
      step with (alloc.vec.Vec.index_usize_spec keys i2 (by rw [hi2e]; exact hk0)) as ⟨vk, hvkk⟩
      have hvk0 : kk keys i0.val = bs vk.val := by
        subst hi2e
        simp [kk, Kd, hvkk, List.getElem?_map, List.getElem?_eq_getElem hk0]
      have hvk : bs vk.val = KF i0.val := by rw [← hvk0, hk _ hmem0]
      have hvkl : vk.length = (KF i0.val).length := by
        have := congrArg List.length hvk
        simpa [bs] using this
      have hr0 : ({ start := depth, «end» := j } : core.ops.range.Range Std.Usize).start ≤
          ({ start := depth, «end» := j } : core.ops.range.Range Std.Usize).«end» := by
        show depth.val ≤ j.val
        omega
      have hr1 : ({ start := depth, «end» := j } : core.ops.range.Range Std.Usize).«end» ≤ vk.length := by
        show j.val ≤ vk.length
        omega
      step with (alloc.vec.Vec.index_Range_spec vk { start := depth, «end» := j } hr0 hr1) as ⟨sk, hsk, hskl⟩
      have hjd : j.val - depth.val = shared.val := by omega
      have hbsk : bs sk.val = ((KF i0.val).drop depth.val).take shared.val := by
        rw [hsk, ← hvk]
        simp [bs, List.slice, hjd, List.map_drop, List.map_take]
      have hn16 : ∀ n ∈ bs sk.val, n < 16 := by
        rw [hbsk]
        intro n hn
        exact env.k16 _ hk0 n (List.mem_of_mem_drop (List.mem_of_mem_take hn))
      have hskl' : sk.length ≤ 100 := by
        show sk.length ≤ 100
        omega
      step with (hex_prefix_spec sk false hskl' hn16) as ⟨v2, hv2⟩
      have hhp := length_hexPrefix false (((KF i0.val).drop depth.val).take shared.val)
      have htk : (((KF i0.val).drop depth.val).take shared.val).length ≤ 18 := by simp; omega
      have hv2l : v2.length ≤ 20 := by
        have h2 := congrArg List.length hv2
        have h3 : (bs v2.val).length = v2.length := by simp [bs]
        rw [hbsk] at h2
        omega
      step with (string_spec (alloc.vec.Vec.deref v2) (by rw [deref_length]; omega)) as ⟨ext, hextS⟩
      have hextv : bs ext.val = encStr (hexPrefix false (((KF i0.val).drop depth.val).take shared.val)) := by
        rw [hextS, deref_val, hv2, hbsk]
      have hextl : ext.length ≤ 40 := by
        have h2 := length_encStr (hexPrefix false (((KF i0.val).drop depth.val).take shared.val)) (by omega)
        have h3 : (bs ext.val).length = ext.length := by simp [bs]
        rw [hextv] at h3
        omega
      have hchildl : child.length ≤ 41 := by
        have h1 := length_ref env (alloc.vec.Vec.deref v)
        have h2 : (bs child.val).length = child.length := by simp [bs]
        have h3 : bs (alloc.vec.Vec.deref v).val = bs v.val := by rw [deref_val]
        rw [h3] at h1
        have h4 := congrArg List.length hchild
        omega
      have hxx : ext.length + (alloc.vec.Vec.deref child).length ≤ Std.Usize.max := by
        rw [deref_length]; omega
      step as ⟨ext1, hext1⟩
      have hl1l : ext1.length ≤ 81 := by
        have : ext1.val.length = ext.val.length + child.val.length := by simp [hext1, deref_val]
        have h5 : ext1.val.length = ext1.length := rfl
        have h6 : ext.val.length = ext.length := rfl
        have h7 : child.val.length = child.length := rfl
        omega
      step with (list_of_spec (alloc.vec.Vec.deref ext1) (by rw [deref_length]; omega)) as ⟨r, hr⟩
      have hPb : bs (alloc.vec.Vec.deref ext1).val =
          enc (.str (hexPrefix false (((KF i0.val).drop depth.val).take shared.val))) ++
            ref kc (nodeF kc F' j.val (Ents KF VF (idxs.val.map (·.val)))) := by
        rw [deref_val, hext1, bs_append, hextv, deref_val, hchild, hv]
        rfl
      have hlen : (alloc.vec.Vec.deref ext1).length = (bs (alloc.vec.Vec.deref ext1).val).length := by simp [bs]
      rw [hjv] at hPb
      rw [hLfull] at hPb
      rw [hLfull]
      show bs r.val = nodeF kc (F' + 1) depth.val ((KF i0.val, VF i0.val) :: (KF i1.val, VF i1.val) :: Ents KF VF (rest'.map (·.val)))
      rw [nodeF_ext kc F' depth.val _ _ _ (by rw [hshE]; exact hshpos), hshE, hr]
      simp only [encList]
      rw [hlen, hPb]
      rfl
    · -- a branch node
      have hsh0 : shared.val = 0 := by
        have : ¬ 0 < shared.val := by simpa [UScalar.lt_equiv] using hsp
        omega
      simp only [hsp, if_false]
      have hN : ∀ (g : alloc.vec.Vec Std.Usize) (dp : Std.Usize), dp.val = depth.val + 1 →
          TInv keys.length spans.length KF (g.val.map (·.val)) dp.val →
          (∀ i ∈ g.val.map (·.val), (KF i).length + 1 ≤ F' + dp.val) → NodeOk KI kc keys data spans KF VF g dp F' := by
        intro g dp hdp tg hFg
        exact IH (18 - dp.val) (by omega) g dp F' rfl (by omega) tg hFg
      have hbr := branch_slots_main env idxs depth F' hinv hlong hdep17 hF hN 16 0#u8 (alloc.vec.Vec.new Std.U8) (by simp) (by simp)
      step with hbr as ⟨slots, hslots, hslotsl⟩
      have hslotsl' : slots.length ≤ 41 * 16 := by simp at hslotsl; omega
      step as ⟨slots1, hslots1⟩
      have hs1l : slots1.length ≤ 41 * 16 + 1 := by
        have : slots1.val.length = slots.val.length + 1 := by simp [hslots1]
        have h5 : slots1.val.length = slots1.length := rfl
        have h6 : slots.val.length = slots.length := rfl
        omega
      step with (list_of_spec (alloc.vec.Vec.deref slots1) (by rw [deref_length]; omega)) as ⟨r, hr⟩
      have hva : valueAt depth.val (Ents KF VF (idxs.val.map (·.val))) = [] := by
        apply valueAt_nil
        intro e he
        simp only [Ents, List.mem_map] at he
        obtain ⟨i, hi, rfl⟩ := he
        obtain ⟨a, ha, hai⟩ := hi
        rw [← hai]
        exact hlong _ (List.mem_map.mpr ⟨a, ha, rfl⟩)
      have hPb : bs (alloc.vec.Vec.deref slots1).val =
          (List.range 16).flatMap (slotOf kc F' depth.val (Ents KF VF (idxs.val.map (·.val)))) ++ enc (.str []) := by
        have hn : bs (alloc.vec.Vec.new Std.U8).val = [] := by simp [bs, alloc.vec.Vec.new]
        rw [deref_val, hslots1, bs_append, hslots, hn, List.nil_append, List.range_eq_range']
        simp [bs, enc, encStr, lenHeader]
      have hlen : (alloc.vec.Vec.deref slots1).length = (bs (alloc.vec.Vec.deref slots1).val).length := by simp [bs]
      rw [hLfull] at hPb hva
      rw [hLfull]
      show bs r.val = nodeF kc (F' + 1) depth.val ((KF i0.val, VF i0.val) :: (KF i1.val, VF i1.val) :: Ents KF VF (rest'.map (·.val)))
      rw [nodeF_branch kc F' depth.val _ _ _ (by rw [hshE]; exact hsh0), hr]
      simp only [encList]
      rw [hlen, hPb]
      have hva' : valueAt depth.val ((KF i0.val, VF i0.val) :: (KF i1.val, VF i1.val) :: Ents KF VF (rest'.map (·.val))) = [] := hva
      rw [hva']
      rfl

end zk_rlp.Proof
