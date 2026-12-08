-- The vector tool, run with `lake env lean --run OstiaValidator/Vectors.lean`: prints accounts/test/vectors/validator-authority.json,
-- which accounts/test/Authority.t.sol replays against the compiled PqValidator. Every expected outcome and every account's
-- entry after each call is computed from `step` in Spec.lean, the model the theorems in Proofs.lean are about.
-- Three accounts (callers 1 to 3) and three keys (ids 1 to 3; 0 is "no key").
import OstiaValidator.Spec
open OstiaValidator

namespace OstiaValidator.Vectors

/-- One call of the contract as the test makes it. `fn` is onInstall, onUninstall, replaceKey or replaceKeyFromPointer. For a key
    call, `key` is the key's id and `keyLen` the length of the data given. For replaceKeyFromPointer the pointer is a contract of
    `pointer` shape holding key `pointerKey` (good: STOP then the key; short: one byte short; long: one byte longer; nostop:
    first byte 0x01; eoa: no code) and `hash` is the id of the key whose hash is given. -/
structure Op where
  caller : Nat
  fn : String
  key : Nat := 0
  keyLen : Nat := keyLength
  pointer : String := ""
  pointerKey : Nat := 0
  hash : Nat := 0
  deriving Inhabited

def Op.call (o : Op) : Call :=
  if o.fn = "onInstall" then .onInstall o.keyLen o.key
  else if o.fn = "replaceKey" then .replaceKey o.keyLen o.key
  else if o.fn = "replaceKeyFromPointer" then
    .replaceKeyFromPointer (if o.pointer = "good" then some o.pointerKey else none) o.hash
  else .onUninstall

def errName : Err → String
  | .alreadyInstalled => "AlreadyInstalled" | .notInstalled => "NotInstalled" | .cannotUninstall => "CannotUninstall"
  | .badKeyLength => "BadKeyLength" | .badPointer => "BadPointer"

def outName : Outcome → String
  | .ok => "ok" | .reverted e => errName e

def accounts : List Nat := [1, 2, 3]

def held (σ : State) : String :=
  "[" ++ ",".intercalate (accounts.map fun a => toString ((σ a).getD 0)) ++ "]"

def Op.json (o : Op) (out : Outcome) (σ : State) : String :=
  s!"\{\"caller\":{o.caller},\"expect\":\"{outName out}\",\"fn\":\"{o.fn}\",\"hash\":{o.hash},\"held\":{held σ},\"key\":{o.key},\"keyLen\":{o.keyLen},\"pointer\":\"{o.pointer}\",\"pointerKey\":{o.pointerKey}}"

/-- A sequence, run from the empty state, as a JSON object with one line for each call. -/
def seqJson (name : String) (ops : List Op) : String := Id.run do
  let mut σ : State := fun _ => none
  let mut lines : List String := []
  for o in ops do
    let (out, σ') := step σ o.caller o.call
    σ := σ'
    lines := lines ++ [Op.json o out σ]
  return s!"  \{\"name\":\"{name}\",\"steps\":[\n" ++ ",\n".intercalate (lines.map ("    " ++ ·)) ++ "\n  ]}"

def install (c k : Nat) (len : Nat := keyLength) : Op := { caller := c, fn := "onInstall", key := k, keyLen := len }
def uninstall (c : Nat) : Op := { caller := c, fn := "onUninstall" }
def replace (c k : Nat) (len : Nat := keyLength) : Op := { caller := c, fn := "replaceKey", key := k, keyLen := len }
def ptr (c : Nat) (shape : String) (p h : Nat) : Op :=
  { caller := c, fn := "replaceKeyFromPointer", pointer := shape, pointerKey := p, hash := h }

/-- By hand: each rule broken once and kept once, and the attacks on an account by the others. -/
def named : List (String × List Op) := [
  ("no key yet: replace, pointer and uninstall all revert", [replace 1 1, ptr 1 "good" 1 1, uninstall 1]),
  ("install, then a second install is refused", [install 1 1, install 1 2, install 1 1]),
  ("install with a key of the wrong length", [install 1 1 0, install 1 1 1951, install 1 1 1953, install 1 1]),
  ("replace with a key of the wrong length keeps the key", [install 1 1, replace 1 2 1951, replace 1 2 1953, replace 1 2 0]),
  ("replace changes the key, again and again", [install 1 1, replace 1 2, replace 1 3, replace 1 1]),
  ("replace by the same key", [install 1 1, replace 1 1]),
  ("uninstall always reverts, installed or not", [uninstall 1, install 1 1, uninstall 1, uninstall 2, replace 1 2, uninstall 1]),
  ("pointer: a good pointer with its key's hash replaces the key", [install 1 1, ptr 1 "good" 2 2]),
  ("pointer: a hash that is not the pointer's key's is refused", [install 1 1, ptr 1 "good" 2 3, ptr 1 "good" 2 1]),
  ("pointer: a pointer of any other shape is refused, whatever its hash", [install 1 1, ptr 1 "short" 2 2, ptr 1 "long" 2 2, ptr 1 "nostop" 2 2, ptr 1 "eoa" 2 2]),
  ("pointer: another account's key as the pointer", [install 1 1, install 2 2, ptr 1 "good" 2 2, ptr 2 "good" 1 1]),
  ("two accounts, each moves only its own key", [install 1 1, install 2 2, replace 1 3, replace 2 1, ptr 1 "good" 2 2]),
  ("a caller with no key cannot touch the others'", [install 1 1, install 2 2, replace 3 3, ptr 3 "good" 1 1, uninstall 3, install 3 1, replace 3 2]),
  ("the same key in two accounts", [install 1 1, install 2 1, replace 1 2, replace 2 3]),
  ("a failed call changes nothing, in the middle of a run", [install 1 1, install 2 2, install 1 3, replace 2 3 7, uninstall 1, ptr 2 "eoa" 3 3, replace 2 3])
]

/-- The calls the exhaustive part uses, each for one caller. -/
def alphabet (c : Nat) : List Op := [
  install c 1, install c 2, install c 1 1951, uninstall c, replace c 1, replace c 2, replace c 2 1953,
  ptr c "good" 1 1, ptr c "good" 2 2, ptr c "good" 1 2, ptr c "short" 1 1 ]

/-- Every call by either of two accounts, alone and then every pair of them, from the empty state. -/
def exhaustive : List (String × List Op) :=
  let all := alphabet 1 ++ alphabet 2
  let one := all.map fun a => ("every call: one", [a])
  let two := all.flatMap fun a => all.map fun b => ("every call: two in a row", [a, b])
  one ++ two

/-- Every call, of every shape, for caller `c`, for the random part. -/
def wide (c : Nat) : List Op :=
  [install c 1, install c 2, install c 3, install c 1 0, install c 2 1951, install c 3 1953,
   uninstall c,
   replace c 1, replace c 2, replace c 3, replace c 1 0, replace c 2 1951, replace c 3 1953] ++
  (["good", "short", "long", "nostop", "eoa"].flatMap fun sh =>
    [ptr c sh 1 1, ptr c sh 2 2, ptr c sh 3 3, ptr c sh 1 2, ptr c sh 3 1])

/-- A fixed generator, so the file is always the same. -/
def next (s : Nat) : Nat := (s * 6364136223846793005 + 1442695040888963407) % 2 ^ 64

def randoms (count len : Nat) : List (String × List Op) := Id.run do
  let ops := wide 1 ++ wide 2 ++ wide 3
  let mut s := 20261208
  let mut out : List (String × List Op) := []
  for _ in List.range count do
    let mut seq : List Op := []
    for _ in List.range len do
      s := next s
      seq := seq ++ [ops[(s / 2 ^ 32) % ops.length]!]
    out := out ++ [("random run", seq)]
  return out

def file : String :=
  let all := named ++ exhaustive ++ randoms 100 7
  "{\n  \"source\": \"formal/OstiaValidator/Spec.lean\",\n" ++
  "  \"about\": \"Calls to PqValidator from three accounts (callers 1 to 3), run from a validator with no key installed. Key ids 1 to 3 name three distinct public keys; `held` lists the key id each account holds after the call, 0 for none. `expect` is ok or the name of the error the call reverts with.\",\n" ++
  "  \"sequences\": [\n" ++ ",\n".intercalate (all.map fun (n, ops) => seqJson n ops) ++ "\n  ]\n}\n"

end OstiaValidator.Vectors

def main (_ : List String) : IO UInt32 := do
  IO.print OstiaValidator.Vectors.file
  pure 0
