-- TRUSTED. A model of the chain's state machine in daml/src/Zk/Chain.daml (the template `ZkChain` and its checkpoint log), written to be read:
-- what `Advance`, `AddSeat`, `RemoveSeat`, `SetParties`, `SetProgram`, `SetChangeDelay`, `AddFoldKey` and `Checkpoint` do to the fields that decide the hash chain, as a function that
-- either refuses (`none`) or gives the next state. Text is a list of characters, numbers are natural numbers, and the hash is an abstract function.
-- The Daml tests replay the vector file this model writes (OstiaChain/Vectors.lean) against the real templates.
namespace OstiaChain

/-! ## Text. A hex digit is `0-9a-f`, as `isHex` and `hexOfLength` in Chain.daml. -/

abbrev Txt := List Char

def isHexChar (c : Char) : Bool := ('0' ≤ c && c ≤ '9') || ('a' ≤ c && c ≤ 'f')
def hexOfLength (n : Nat) (s : Txt) : Bool := s.length == n && s.all isHexChar
def hex64 (s : Txt) : Bool := hexOfLength 64 s

/-! ## The hash chain (`chainSeed` and `chainLink`). Every hash is the SHA-256 of the ASCII text of its input, written as 64 lowercase
hex digits; the model takes it as an unspecified function `H` on text. -/

/-- `hashChainTag`. -/
def tag : Txt := ['o', 's', 't', 'i', 'a', '-', 'h', 'a', 's', 'h', '-', 'c', 'h', 'a', 'i', 'n', '-', 'v', '1', ',']

/-- The text the seed is the hash of: the tag, the chain id in decimal, a comma and the hash of block N-1. -/
def seedInput (chainId : Nat) (parent : Txt) : Txt := tag ++ Nat.toDigits 10 chainId ++ ',' :: parent

section Hash
variable (H : Txt → Txt)

def seedOf (chainId : Nat) (parent : Txt) : Txt := H (seedInput chainId parent)

/-- The link over a block: the hash of the previous link and the block's hash, one text after the other. -/
def link (previous blockHash : Txt) : Txt := H (previous ++ blockHash)

/-- The link after a run of blocks, from `seed` (`foldl chainLink` in `Checkpoint`). -/
def chain (seed : Txt) (hashes : List Txt) : Txt := hashes.foldl (link H) seed

/-- The window check of `Checkpoint`: the record's stored link is the link recomputed over the supplied hashes from the log's last link. -/
def windowAccepts (last : Txt) (hashes : List Txt) (stored : Option Txt) : Bool :=
  decide (stored = some (chain H last hashes))

/-- The texts a chain over `seed` hashes, one per block: the previous link and the block's hash, one text after the other (`link`). -/
def chainInputs (seed : Txt) : List Txt → List Txt
  | [] => []
  | x :: xs => (seed ++ x) :: chainInputs (link H seed x) xs

/-- Every text hashed to get the link over `hashes` from the seed that is the hash of `input`: `input` itself, then one text per block. -/
def hashed (input : Txt) (hashes : List Txt) : List Txt := input :: chainInputs H (H input) hashes

/-- The hypothesis "H is collision resistant", in the form that can be stated for the two sets of texts a theorem is about: it holds when two different texts, one
from each set, have the same hash. (A collision among all texts, `∃ a b, a ≠ b ∧ H a = H b`, is no hypothesis at all: there are 2^256 outputs and infinitely many
texts, so it always holds, and a theorem that ended in it would prove nothing.) A theorem that ends in `∨ CollisionIn H A B` says: unless the hash maps two
different texts of `A` and `B`, the ones the two chains it is about actually hash, to one value, the result holds. -/
def CollisionIn (A B : List Txt) : Prop := ∃ a ∈ A, ∃ b ∈ B, a ≠ b ∧ H a = H b

/-- What `T.sha256` gives: 64 lowercase hex digits. -/
def HashIsHex : Prop := ∀ t : Txt, hex64 (H t) = true
end Hash

/-! ## The state: the fields of `ZkChain` and the checkpoint log that the hash chain reads or sets. -/

/-- What the sidecar answered for a block (`Verified`). -/
structure Block where
  number : Nat
  blockHash : Txt
  parentHash : Txt
  programVK : Txt
  rootC : Txt

/-- A `BlockRecord`: the number, the hash, the parent's hash and the link over the block (`hashChain`, none before block N). -/
structure Rec where
  number : Nat
  blockHash : Txt
  parentHash : Txt
  link : Option Txt
  deriving DecidableEq

/-- The `CheckpointLog`: the first block of the chain (`startNumber`), the last block a checkpoint covered and the link over it. -/
structure Log where
  startNumber : Nat
  lastNumber : Nat
  lastLink : Txt

/-- `parties` stands for the five parties of the chain (`ChainParties`), `programVK` and `rootC` for the keys a block is proven under, `records` for the
`BlockRecord`s on the ledger, oldest first. Every other field of `ZkChain` is left out: no choice of this model reads or sets one. -/
structure State where
  chainId : Nat
  parties : Nat
  headNumber : Nat
  headHash : Txt
  programVK : Txt
  rootC : Txt
  hashChain : Option Txt
  seats : Option (List Nat)
  log : Option Log
  records : List Rec

def initState (chainId : Nat) (genesisHash programVK rootC : Txt) (parties : Nat) : State :=
  { chainId, parties, headNumber := 0, headHash := genesisHash, programVK, rootC,
    hashChain := none, seats := none, log := none, records := [] }

/-- The most seats a chain may have (`maxSeats`). -/
def maxSeats : Nat := 8

/-! ## The choices -/

/-- The arguments of `Advance` and what the checks outside the model decided: `proofHash` is `proofSha256`, `proofHexEmpty` is `proofHex == ""`, and
`rest` is every other check of `Advance` (the legs, the gas cap, the withdrawal quota, the pause, each seat's check, the sidecar's answer). -/
structure AdvanceArgs where
  block : Block
  proofHash : Option Txt
  proofHexEmpty : Bool
  rest : Bool

/-- The checks of `Advance` that read the fields of this model, in the order of the choice. -/
def advanceOk (s : State) (a : AdvanceArgs) : Bool :=
  -- the ratchet: a chain whose hash chain is set takes a block with a proof hash only
  (s.hashChain.isNone || a.proofHash.isSome) &&
  -- a proof hash is 64 lowercase hex digits and the block carries no `proofHex`; the block's hash is 64 hex digits too, as the chain's link needs
  ((match a.proofHash with
    | none => true
    | some h => hex64 h && (a.proofHexEmpty && hex64 a.block.blockHash)) &&
  (a.block.programVK == s.programVK && (a.block.rootC == s.rootC &&
  (a.block.parentHash == s.headHash && (a.block.number == s.headNumber + 1 && a.rest)))))

section Choices
variable (H : Txt → Txt)

/-- The `BlockRecord` of a block, with the link over it (`none` before block N). -/
def recOf (b : Block) (l : Option Txt) : Rec :=
  { number := b.number, blockHash := b.blockHash, parentHash := b.parentHash, link := l }

/-- The state after a block: the head moves to it, the hash chain is `l`, and its record is made. -/
def push (s : State) (b : Block) (l : Option Txt) : State :=
  { s with headNumber := b.number, headHash := b.blockHash, hashChain := l, records := s.records ++ [recOf b l] }

/-- `Advance`. A block with no proof hash before block N leaves the hash chain unset. The first block with a proof hash starts the chain from the seed,
over the hash of the head, and makes the log, with the seed as its last link. Every later block extends the chain, and a block with no proof hash is
refused (the ratchet; the last case of the match is not reached after `advanceOk`). -/
def advance (s : State) (a : AdvanceArgs) : Option State :=
  if advanceOk s a then
    let seed := seedOf H s.chainId s.headHash
    match s.hashChain, a.proofHash with
    | none, none => some (push s a.block none)
    | none, some _ =>
        some { push s a.block (some (link H seed a.block.blockHash)) with
          log := some { startNumber := a.block.number, lastNumber := a.block.number - 1, lastLink := seed } }
    | some l, some _ => some (push s a.block (some (link H l a.block.blockHash)))
    | some _, none => none
  else none

/-- The log is named as `withLog` needs it: before block N no log, from block N the chain's own. -/
def logNamed (s : State) (named : Bool) : Bool :=
  match s.hashChain, named, s.log with
  | none, false, _ => true
  | some _, true, some _ => true
  | _, _, _ => false

/-- `AddSeat`: from block N on only, a seat once, at most `maxSeats`. -/
def addSeat (s : State) (seat : Nat) (named : Bool) : Option State :=
  let known := s.seats.getD []
  if s.hashChain.isSome && (logNamed s named && (!known.contains seat && decide (known.length < maxSeats))) then
    some { s with seats := some (known ++ [seat]) }
  else none

/-- `RemoveSeat`: a seat that is in the list. -/
def removeSeat (s : State) (seat : Nat) (named : Bool) : Option State :=
  let known := s.seats.getD []
  if known.contains seat && logNamed s named then
    some { s with seats := some (known.filter (fun x => x != seat)) }
  else none

/-- From block N the log has checkpointed every block: its last block is the head. -/
def logAtHead (s : State) : Bool :=
  match s.log with
  | none => true
  | some lg => lg.lastNumber == s.headNumber

/-- `SetParties`: other parties than the chain's, no seat listed, and from block N the log has checkpointed every block (`lastNumber` is the head).
`rest` is the rest of `checkPartyChange` and the fold-key proposals the call names. -/
def setParties (s : State) (new : Nat) (named rest : Bool) : Option State :=
  if new != s.parties && ((s.seats.getD []).isEmpty && (logNamed s named && (rest && logAtHead s))) then
    some { s with parties := new }
  else none

/-- `SetProgram`: the program key and the ZisK root are each 64 lowercase hex digits. -/
def setProgram (s : State) (vk root : Txt) : Option State :=
  if hex64 vk && hex64 root then some { s with programVK := vk, rootC := root } else none

/-- `Checkpoint`, on the log: `count` blocks after the log's last one, their `hashes`, and the `BlockRecord` of the window's last block. `rest` is the rest
of the choice (the fold key that covers the window, the sidecar's `verifyFold`, each seat's check). The window check is `windowAccepts`. -/
def checkpoint (s : State) (count : Nat) (hashes : List Txt) (record : Rec) (rest : Bool) : Option State :=
  match s.log with
  | none => none
  | some lg =>
    if decide (2 ≤ count) && (count == hashes.length && (hashes.all hex64 && (rest && (decide (record ∈ s.records) &&
        (record.number == lg.lastNumber + count && windowAccepts H lg.lastLink hashes record.link))))) then
      some { s with log := some { lg with lastNumber := lg.lastNumber + count, lastLink := chain H lg.lastLink hashes } }
    else none

/-- `SetChangeDelay` (also through `AcceptChangeDelay`, which exercises it): the delay is set on the chain and on the log in one transaction, so the log is
archived and made again with its first block, its last block and its last link as they were (`withLog`). The log is named as `logNamed` says. The range of the
delay (`delayInRange`) is outside the model, which accepts more than the code does. -/
def setChangeDelay (s : State) (named : Bool) : Option State :=
  if logNamed s named then some s else none

/-- `AddFoldKey` (also through `AcceptFoldKey`, which exercises it): it is a choice of the log itself, so there must be a log, and the entry starts above the log's
last block; the log is made again with its first block, its last block and its last link as they were. That the entry's three keys are 64 hex digits
(`foldKeyOk`) is outside the model, which accepts more than the code does. The fold keys themselves are not modelled: `Checkpoint` reads them in its `rest`. -/
def addFoldKey (s : State) (fromBlock : Nat) : Option State :=
  match s.log with
  | none => none
  | some lg => if decide (lg.lastNumber < fromBlock) then some s else none

/-- Every choice of `ZkChain` and `CheckpointLog` that is not above sets none of the modelled fields: `SetGasCap`, `AddContract`, `AddTwin`, `AddPin`,
`ChangePin`, `PauseLegs`, `UnpauseLegs`, `RenewPause`, `SetLegLimits` and the proposals. The model lets `other` always succeed, which only gives more behaviours
than the code has. (`SetChangeDelay` and `AddFoldKey` archive and make the log again, so each has a choice of its own.) -/
inductive Choice
  | advance (a : AdvanceArgs)
  | addSeat (seat : Nat) (named : Bool)
  | removeSeat (seat : Nat) (named : Bool)
  | setParties (new : Nat) (named rest : Bool)
  | setProgram (vk root : Txt)
  | checkpoint (count : Nat) (hashes : List Txt) (record : Rec) (rest : Bool)
  | setChangeDelay (named : Bool)
  | addFoldKey (fromBlock : Nat)
  | other

def step (s : State) : Choice → Option State
  | .advance a => advance H s a
  | .addSeat seat named => addSeat s seat named
  | .removeSeat seat named => removeSeat s seat named
  | .setParties new named rest => setParties s new named rest
  | .setProgram vk root => setProgram s vk root
  | .checkpoint count hashes record rest => checkpoint H s count hashes record rest
  | .setChangeDelay named => setChangeDelay s named
  | .addFoldKey fromBlock => addFoldKey s fromBlock
  | .other => some s

/-- The states a chain can be in: the one `ChainProposal.Accept` makes, and what any choice does to a state it can be in. -/
inductive Reachable : State → Prop
  | start (chainId : Nat) (g vk rc : Txt) (p : Nat) : Reachable (initState chainId g vk rc p)
  | next {s s' : State} (c : Choice) : Reachable s → step H s c = some s' → Reachable s'

/-- A run of choices from one state to another. -/
inductive Steps : State → State → Prop
  | refl (s : State) : Steps s s
  | tail {s t u : State} (c : Choice) : Steps s t → step H t c = some u → Steps s u
end Choices

/-! ## What the model reads off a state -/

/-- The records that carry a link: block N and every block after it. -/
def chainRecs (s : State) : List Rec := s.records.filter (fun r => r.link.isSome)
def hashesOf (rs : List Rec) : List Txt := rs.map (·.blockHash)

/-- The records of a chain, from the one before the first (`prev` is the link before it, `n` its number): each record has the next number and its link is
the link over its hash after the link before it. -/
def Walk (H : Txt → Txt) : Txt → Nat → List Rec → Prop
  | _, _, [] => True
  | prev, n, r :: rs => r.number = n ∧ r.link = some (link H prev r.blockHash) ∧ Walk H (link H prev r.blockHash) (n + 1) rs

end OstiaChain
