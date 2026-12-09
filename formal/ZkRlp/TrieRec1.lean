-- Needs no review (see Proofs.lean). The pure side of the proof about trie::node: the equations of the trie's node, the shared run of the keys of a group, the sizes of what is written.
import ZkRlp.TrieProps
import ZkRlp.TrieKeys
set_option linter.unusedSimpArgs false
set_option linter.unusedTactic false
set_option linter.unreachableTactic false
set_option linter.deprecated false

namespace OstiaRlp

/-- The pairs (key, value) of the indexes of `L`. -/
def Ents (KF VF : Nat → List Nat) (L : List Nat) : List Entry := L.map fun i => (KF i, VF i)

/-- The slot of a branch node for the nibble `j`: the empty string, or the reference to the node of the pairs that have the nibble at `d`. -/
def slotOf (kc : List Nat → List Nat) (F d : Nat) (m : List Entry) (j : Nat) : List Nat :=
  match m.filter (fun x => x.1[d]? == some j) with
  | [] => enc (.str [])
  | c => ref kc (nodeF kc F (d + 1) c)

theorem nodeF_leaf (kc : List Nat → List Nat) (F d : Nat) (k v : List Nat) :
    nodeF kc (F + 1) d [(k, v)] = encList (enc (.str (hexPrefix true (k.drop d))) ++ enc (.str v)) := by
  simp [nodeF]

theorem nodeF_ext (kc : List Nat → List Nat) (F d : Nat) (e f : Entry) (es : List Entry) (h : 0 < sharedLen d (e :: f :: es)) :
    nodeF kc (F + 1) d (e :: f :: es) =
      encList (enc (.str (hexPrefix false ((e.1.drop d).take (sharedLen d (e :: f :: es))))) ++
        ref kc (nodeF kc F (d + sharedLen d (e :: f :: es)) (e :: f :: es))) := by
  simp [nodeF, h]

theorem nodeF_branch (kc : List Nat → List Nat) (F d : Nat) (e f : Entry) (es : List Entry) (h : sharedLen d (e :: f :: es) = 0) :
    nodeF kc (F + 1) d (e :: f :: es) =
      encList ((List.range 16).flatMap (slotOf kc F d (e :: f :: es)) ++ enc (.str (valueAt d (e :: f :: es)))) := by
  simp [nodeF, h]
  rfl

def agreeK (KF : Nat → List Nat) (L : List Nat) (e0 d j : Nat) : Bool :=
  L.all (fun x => (KF x)[d + j]? == (KF e0)[d + j]?)

theorem sharedLen_Ents (KF VF : Nat → List Nat) (e0 : Nat) (rest : List Nat) (d : Nat) :
    sharedLen d (Ents KF VF (e0 :: rest)) = run (agreeK KF (e0 :: rest) e0 d) ((KF e0).length - d) 0 := by
  have hk : agreeK KF (e0 :: rest) e0 d = fun j => rest.all fun x => (KF x)[d + j]? == (KF e0)[d + j]? := by
    funext j; simp [agreeK]
  rw [hk]
  simp only [Ents, List.map_cons]
  rw [sharedLen_eq_run]
  simp [List.all_map, Function.comp_def, List.getElem?_drop]

theorem length_packNibbles (l : List Nat) : (packNibbles l).length ≤ l.length := by
  induction l using packNibbles.induct with
  | case1 a b t ih => simp [packNibbles]; omega
  | case2 l h => simp [packNibbles]

theorem length_hexPrefix (leaf : Bool) (p : List Nat) : (hexPrefix leaf p).length ≤ p.length + 1 := by
  match p with
  | [] => simp [hexPrefix, packNibbles]
  | n :: t =>
    have h1 := length_packNibbles t
    have h2 := length_packNibbles (n :: t)
    by_cases h : (n :: t).length % 2 = 0
    · simp only [hexPrefix, h, if_true]
      simp only [List.length_cons] at h2 ⊢
      cases leaf <;> simp <;> omega
    · simp only [hexPrefix, h, if_false]
      simp only [List.length_cons] at h2 ⊢
      cases leaf <;> simp <;> omega

theorem length_lenHeader (c n : Nat) (h : n < 2 ^ 64) : (lenHeader c n).length ≤ 9 := by
  by_cases h56 : n < 56
  · rw [lenHeader_short h56]; simp
  · rw [lenHeader_long h56]; simp; have := be_length_le h; omega

theorem length_encStr (s : List Nat) (h : s.length < 2 ^ 64) : (encStr s).length ≤ s.length + 9 := by
  match s with
  | [] => simp [encStr, lenHeader]
  | [x] => by_cases hx : x < 128 <;> simp [encStr, hx, lenHeader]
  | a :: b :: t =>
    simp only [encStr, List.length_append]
    have := length_lenHeader 128 (a :: b :: t).length h
    omega

theorem length_encList (p : List Nat) (h : p.length < 2 ^ 64) : (encList p).length ≤ p.length + 9 := by
  simp only [encList, List.length_append]
  have := length_lenHeader 192 p.length h
  omega

theorem filter_ents (KF VF : Nat → List Nat) (L : List Nat) (d j : Nat) :
    (Ents KF VF L).filter (fun x => x.1[d]? == some j) = Ents KF VF (L.filter (fun i => (KF i)[d]? == some j)) := by
  simp only [Ents]
  rw [List.filter_map]
  rfl

end OstiaRlp
