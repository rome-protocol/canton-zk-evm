-- TRUSTED. What the hash chain model's proof guarantees: the twenty top theorems, each under the name it has in Proofs.lean, with `sorry` as its proof.
-- This file imports only the spec, so nothing of Proofs.lean is loaded while it is read. `lake comparator` (formal/comparator.json) builds
-- it on its own, then requires each theorem of Proofs.lean to have exactly this statement as a kernel term, to rest on no axiom but propext,
-- Classical.choice and Quot.sound, and to be accepted by the kernel (formal/README.md, "How the statements are checked").
-- `Inv`, the invariant of every reachable state that Proofs.lean proves along the way (and `inv_reachable`, its theorem), is how the proofs are made and not a statement
-- of this list: what it gives is stated by the theorems below (`chain_links`, `log_iff_chain`, `seats_after_chain`, `checkpoint_binds`, `window_complete`).
import OstiaChain.Spec

namespace OstiaChain

variable {H : Txt → Txt}

theorem ratchet (hc : s.hashChain.isSome = true) (h : advance H s a = some s') : a.proofHash.isSome = true := sorry

theorem never_unset (h : step H s c = some s') (hc : s.hashChain.isSome = true) : s'.hashChain.isSome = true := sorry

theorem never_unset_steps (h : Steps H s s') (hc : s.hashChain.isSome = true) : s'.hashChain.isSome = true := sorry

theorem addSeat_needs_chain (h : addSeat s seat named = some s') : s.hashChain.isSome = true := sorry

theorem seats_after_chain (hr : Reachable H s) (hs : s.seats ≠ none) : s.hashChain.isSome = true := sorry

theorem log_iff_chain (hr : Reachable H s) : s.log.isSome = true ↔ s.hashChain.isSome = true := sorry

theorem setChangeDelay_keeps_log (h : setChangeDelay s named = some s') :
    s'.log = s.log ∧ (s.hashChain.isSome = true → named = true ∧ s.log.isSome = true) := sorry

theorem setChangeDelay_before_n (h : setChangeDelay s named = some s') (hn : s.hashChain = none) : named = false := sorry

theorem addFoldKey_keeps_log (h : addFoldKey s fromBlock = some s') :
    s'.log = s.log ∧ ∃ lg, s.log = some lg ∧ lg.lastNumber < fromBlock := sorry

theorem link_recurrence (seed : Txt) (hs : List Txt) (h : Txt) :
    chain H seed (hs ++ [h]) = link H (chain H seed hs) h := sorry

theorem chain_links (hr : Reachable H s) (hc : s.hashChain = some l) :
    ∃ r0 rest, chainRecs s = r0 :: rest ∧ Walk H (seedOf H s.chainId r0.parentHash) r0.number (r0 :: rest) ∧
      (∀ r ∈ r0 :: rest, hex64 r.blockHash = true) ∧ l = chain H (seedOf H s.chainId r0.parentHash) (hashesOf (r0 :: rest)) := sorry

theorem chain_inj (hF : HashIsHex H) :
    ∀ (n : Nat) (xs ys : List Txt) (ia ib : Txt), xs.length ≤ n →
      (∀ x ∈ xs, hex64 x = true) → (∀ y ∈ ys, hex64 y = true) →
      ia.head? = some 'o' → ib.head? = some 'o' →
      chain H (H ia) xs = chain H (H ib) ys → (xs = ys ∧ ia = ib) ∨ CollisionIn H (hashed H ia xs) (hashed H ib ys) := sorry

theorem chain_inj_of_no_collision (hF : HashIsHex H) {xs ys : List Txt} {ia ib : Txt}
    (hx : ∀ x ∈ xs, hex64 x = true) (hy : ∀ y ∈ ys, hex64 y = true) (hia : ia.head? = some 'o') (hib : ib.head? = some 'o')
    (hnc : ¬ CollisionIn H (hashed H ia xs) (hashed H ib ys))
    (h : chain H (H ia) xs = chain H (H ib) ys) : xs = ys ∧ ia = ib := sorry

theorem histories_agree (hF : HashIsHex H) (h1 : Reachable H s1) (h2 : Reachable H s2) (hc1 : s1.hashChain = some l) (hc2 : s2.hashChain = some l) :
    ∃ r1 rest1 r2 rest2, chainRecs s1 = r1 :: rest1 ∧ chainRecs s2 = r2 :: rest2 ∧
      ((hashesOf (r1 :: rest1) = hashesOf (r2 :: rest2) ∧ seedInput s1.chainId r1.parentHash = seedInput s2.chainId r2.parentHash) ∨
        CollisionIn H (hashed H (seedInput s1.chainId r1.parentHash) (hashesOf (r1 :: rest1)))
          (hashed H (seedInput s2.chainId r2.parentHash) (hashesOf (r2 :: rest2)))) := sorry

theorem histories_agree_same_chain (hF : HashIsHex H) (h1 : Reachable H s1) (h2 : Reachable H s2) (hid : s1.chainId = s2.chainId)
    (hc1 : s1.hashChain = some l) (hc2 : s2.hashChain = some l) :
    ∃ r1 rest1 r2 rest2, chainRecs s1 = r1 :: rest1 ∧ chainRecs s2 = r2 :: rest2 ∧
      ((hashesOf (r1 :: rest1) = hashesOf (r2 :: rest2) ∧ r1.parentHash = r2.parentHash) ∨
        CollisionIn H (hashed H (seedInput s1.chainId r1.parentHash) (hashesOf (r1 :: rest1)))
          (hashed H (seedInput s2.chainId r2.parentHash) (hashesOf (r2 :: rest2)))) := sorry

theorem window_iff (last : Txt) (hashes : List Txt) (stored : Option Txt) :
    windowAccepts H last hashes stored = true ↔ stored = some (chain H last hashes) := sorry

theorem checkpoint_iff (hl : s.log = some lg) :
    checkpoint H s count hashes record rest = some s' ↔
      ((2 ≤ count ∧ count = hashes.length ∧ (∀ x ∈ hashes, hex64 x = true) ∧ rest = true ∧ record ∈ s.records ∧
          record.number = lg.lastNumber + count ∧ record.link = some (chain H lg.lastLink hashes)) ∧
        s' = { s with log := some { lg with lastNumber := lg.lastNumber + count, lastLink := chain H lg.lastLink hashes } }) := sorry

theorem checkpoint_needs_link (hl : s.log = some lg) (h : record.link ≠ some (chain H lg.lastLink hashes)) :
    checkpoint H s count hashes record rest = none := sorry

theorem checkpoint_binds (hF : HashIsHex H) (hr : Reachable H s) (h : checkpoint H s count hashes record rest = some s') :
    ∃ r0 rest0 lg k, chainRecs s = r0 :: rest0 ∧ s.log = some lg ∧ record ∈ r0 :: rest0 ∧ record.number = r0.number + k ∧
      (hashes = ((hashesOf (r0 :: rest0)).take (k + 1)).drop (lg.lastNumber + 1 - r0.number) ∨
        CollisionIn H (hashed H (seedInput s.chainId r0.parentHash) ((hashesOf (r0 :: rest0)).take (lg.lastNumber + 1 - r0.number) ++ hashes))
          (hashed H (seedInput s.chainId r0.parentHash) ((hashesOf (r0 :: rest0)).take (k + 1)))) := sorry

theorem window_complete (hr : Reachable H s) (hl : s.log = some lg) (hP : chainRecs s = r0 :: rest0)
    (hk : (r0 :: rest0)[k]? = some record) (hjk : lg.lastNumber + 1 - r0.number ≤ k + 1) :
    windowAccepts H lg.lastLink (((hashesOf (r0 :: rest0)).take (k + 1)).drop (lg.lastNumber + 1 - r0.number)) record.link = true := sorry

end OstiaChain
