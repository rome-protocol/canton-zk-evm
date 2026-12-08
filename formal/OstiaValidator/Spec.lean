-- TRUSTED. A model of the authorization state of accounts/src/PqValidator.sol, written to be read, and what it must keep true.
-- The contract is one singleton for every account. Its only state is `_keys`, a map from the calling account (msg.sender) to the
-- account's key (the code of a small contract, and its keccak256 hash). The model keeps what decides who may change it: for each
-- account, whether a key is installed and which. Every state-changing entry point of the contract is one `Call`; `step` is what the
-- contract does for it, with the same checks in the same order. The contract has no other entry point that writes (the ABI is
-- checked in accounts/test/Authority.t.sol), and the replay of the vectors (formal/OstiaValidator/Vectors.lean) checks the model
-- against the compiled contract.
-- Two keys are the same exactly when their keccak256 hashes are: that is the one assumption about the hash (collision resistance).
namespace OstiaValidator

/-- An address (the caller of the validator, which is the account). -/
abbrev Addr := Nat
/-- A public key, named by its hash. -/
abbrev KeyId := Nat

/-- The 1,952 bytes of an ML-DSA-65 public key. -/
def keyLength : Nat := 1952

/-- The authorization state: for each account the key it holds, or none when no key is installed (`pointer == address(0)`). -/
abbrev State := Addr → Option KeyId

/-- The state with entry `a` set to `k` and every other entry as it was. -/
def State.set (σ : State) (a : Addr) (k : KeyId) : State := fun b => if b = a then some k else σ b

/-- Account `a` has a key installed. -/
def Installed (σ : State) (a : Addr) : Prop := ∃ k, σ a = some k

/-- The state-changing entry points of PqValidator, with the arguments that decide what they do.
    `keyLen` is the length of the key data given. A pointer is `some p` when it is a contract whose code is the STOP byte and
    exactly the key `p` (1,953 bytes), and `none` for any other address (no code, another length, no leading STOP byte). -/
inductive Call where
  | onInstall (keyLen : Nat) (key : KeyId)
  | onUninstall
  | replaceKey (keyLen : Nat) (key : KeyId)
  | replaceKeyFromPointer (pointer : Option KeyId) (hash : KeyId)

/-- The errors of the contract that a call can end in. -/
inductive Err where
  | alreadyInstalled | notInstalled | cannotUninstall | badKeyLength | badPointer
  deriving DecidableEq

inductive Outcome where
  | ok
  | reverted (e : Err)
  deriving DecidableEq

/-- What PqValidator does when `caller` makes the call in state `σ`: the outcome, and the state after it (a revert undoes everything,
    so a revert returns `σ`). The only entry that is ever written is the caller's own. -/
def step (σ : State) (caller : Addr) : Call → Outcome × State
  | .onInstall n k =>
    match σ caller with
    | some _ => (.reverted .alreadyInstalled, σ)
    | none => if n = keyLength then (.ok, σ.set caller k) else (.reverted .badKeyLength, σ)
  | .onUninstall => (.reverted .cannotUninstall, σ)
  | .replaceKey n k =>
    match σ caller with
    | none => (.reverted .notInstalled, σ)
    | some _ => if n = keyLength then (.ok, σ.set caller k) else (.reverted .badKeyLength, σ)
  | .replaceKeyFromPointer p h =>
    match σ caller with
    | none => (.reverted .notInstalled, σ)
    | some _ => if p = some h then (.ok, σ.set caller h) else (.reverted .badPointer, σ)

/-- A sequence of calls, each with its caller, run from a state. -/
def run : State → List (Addr × Call) → State
  | σ, [] => σ
  | σ, (a, c) :: cs => run (step σ a c).2 cs

end OstiaValidator
