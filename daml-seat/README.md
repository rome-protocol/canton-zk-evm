# ostia-seat 1.0.0: the seat of an outside confirmer

A small Daml package for a validator that is not Rome's and checks Ostia's blocks on its own node. Rome's operator proposes a seat to the validator's party; the party accepts; from then on Rome's chain contract (`canton-zk-evm`, from 0.9.0) exercises `Check` on the seat for each block and `CheckFold` for each checkpoint. The seat party's participant confirms each exercise and makes the external call on its own sidecar, so a block commits only if that sidecar agrees with Rome's.

The package uses **no type, module or package of `canton-zk-evm`** and no token-standard package. Its choices take plain values. So the seat's node vets this package alone, and `canton-zk-evm` depends on this package, never the reverse. CI checks that it imports nothing of either.

## Templates

| Template | What it is |
|---|---|
| `SeatProposal` | Signed by the operator, seen by the seat party. `SeatProposal_Accept` (the seat party) makes the `Seat`; `SeatProposal_Decline` (the seat party) and `SeatProposal_Withdraw` (the operator) end it. The operator and the seat party must be different parties. |
| `Seat` | Signed by the operator and the seat party. Both choices are nonconsuming, are controlled by the operator alone, and create nothing: the seat party signs nothing per block. |

## The choices (the interface `canton-zk-evm` is built against)

```
nonconsuming choice Check (controller operator)
  with blockNumber : Int, verb : Text, verifyLine : Text, legsInputs : [Text]
  returns Party          -- the seat's party

nonconsuming choice CheckFold (controller operator)
  with firstNumber : Int, count : Int, verifyFoldLine : Text
  returns Party          -- the seat's party
```

`Check` makes the call `verb` (today `verify3`, the STARK check of a block) with `verifyLine` as the sidecar's line, then one `legs` call for each entry of `legsInputs` (a block carries at least one entry: an empty list is refused, and so is a `verify3` answer without a state root) (hexed with the same builtin, `DA.Crypto.Text.toHex`, that `canton-zk-evm` uses). `CheckFold` makes the `verifyFold` call with `verifyFoldLine`. The extension id is `canton-zk-evm`, so it is the same configuration line as Rome's own node has. The verb is taken from the caller, so a new proof kind needs no new version of this package: the seat's own sidecar decides which verbs and kinds it answers.

Each call must answer `ok`, or the choice aborts. Beyond that the choices compare the answer's own fields with their arguments, so the seat's ledger cannot record a check for a block the sidecar did not check (numbers are compared as whole numbers, so a zero-padded number is the same number):

| Call | Answer | Compared |
|---|---|---|
| `verify3` | `ok <programVK> <rootC> <blockHash> <parent> <number> ...` | `<number>` is `blockNumber` |
| `legs` | `ok <stateRoot> <number> <gateway> <count>` | `<number>` is `blockNumber`; `<stateRoot>` is the state root of the same `Check`'s own `verify3` answer |
| `verifyFold` | `ok <programVK> <rootC> <foldRoot> <first> <count>` | `<first>` is `firstNumber`, `<count>` is `count` |

The state root of each `legs` answer is tied to the one of the `verify3` answer inside the same `Check`, so the seat's ledger cannot record legs checked against another root than the one its own sidecar verified.

What `Check` does not compare: the `verify3` answer's parent (word 4) and block hash (word 3). No argument carries the chain's head, so the choice cannot tie them to anything. `Advance` checks the parent against the head and records the block hash from the answer to its **own** `verify3` call, a call in `Advance`'s view that the seat never sees; it does not check the seat's answer. The program key (word 1) and the root (word 2) are not compared by the choice either: the seat sidecar's own pins hold them. What ties the seat's answer to `Advance`'s own is shown below.

## The parent and the block hash

Rome's sidecar could answer `Advance`'s own `verify3` call with a parent equal to the head and the identical call inside `Check` truthfully, if the two calls were answered separately. The seat's sidecar would then verify a real proof of a block built on another parent, and `Check` would pass. The network test shows:

- [V] Canton makes each call: Rome's sidecar is asked `verify3` once per call at submission, twice for the two seats' identical `Check` calls and three times when a stand-in choice makes its own `verify3` call first, as `Advance` does. The calls are not merged.
- [V] Rome's sidecar answering identical calls of one transaction differently is refused. Both cases are in the test: the call of `Advance`'s own against the seats' calls, and the two seats' calls against each other. Rome's participant refuses to build the confirmation request, with `MALFORMED_REQUEST` and "externalCallResults records conflicting outputs for the same external call" (extension id, function id, configuration and input are the key). So on an unmodified participant on Rome's side, the seat's answer to a call identical to `Advance`'s own is `Advance`'s own answer, and `Advance`'s checks of the parent and the block hash cover it.
- [E] That holds only for an identical call: `Advance` must pass as `verifyLine` and `verb` exactly the line and verb of its own call. A call that differs by one byte is another call and nothing ties its answer to the other. This belongs to the 0.9.0 work, with its own test on the real `Advance`.
- [U] Whether the seat's participant also refuses conflicting outputs when the participant that submits is modified. The test shows the refusal at Rome's participant only. The seat sees its own view and cannot see `Advance`'s call, so against a modified participant of Rome the gap stays open until this is shown.
- If the gap must be closed against a modified participant of Rome, the choice needs a new argument, and that must be decided before the DAR is final: `verifyAnswer : Text` (the answer `Advance` itself got, which `Check` asserts equal to the seat's answer), or the head's hash and the block hash `Advance` records. Not part of this package version.

## Two forms, as `canton-zk-evm` has

The only difference is the module `Ostia.SeatSidecar` (`sidecar/<form>.daml`).

- `build.sh stub` builds `ostia-seat-stub`, the form the Daml Script tests run against: Daml Script cannot make an external call, so the answer comes from a small table keyed by the line of the call.
- `build.sh external` builds `ostia-seat`, the form a node runs: the module calls `DA.ExternalCall`. It needs a Daml toolchain that has it: set `SDK_VERSION` and `TARGET` to `DAML_SDK_VERSION` and `DAML_TARGET` of `PINS`. `dist/ostia-seat-external.dar` is the DAR to vet.

## How it is tested

- `test.sh` runs `test/src/SeatTest.daml` on the stub form: the proposal, who may accept, decline and withdraw; that a seat needs both signatures; each refusal of `Check` and `CheckFold` (a `no`, a malformed or bare answer, an unknown verb, another block number, a refused leg, legs of another state root than the proof's, no legs at all, an answer without a state root); that the operator alone may exercise the choices; several seats in one list; and what a stale `Seat` id does (below). CI runs it on the SDK of `daml.yaml` and on the pinned toolchain (LF 2.4).
- `tests/seat_network.sh` runs three participants on one synchronizer on the pinned Canton: Rome's, with a test-only stand-in for `Advance` and `Checkpoint` (`caller/`, never shipped), and two seat participants that each hold this package alone and run a sidecar of their own (a stand-in that answers from files). It checks that:
  - the seat is proposed by the operator and accepted by the seat party on its own participant;
  - a block whose sidecars all say `ok` commits, and each seat's sidecar was asked `verify3` and `legs` in validation mode, with the line the operator gave, and was not asked at submission;
  - a `no` from one seat's sidecar alone refuses the transaction (whichever seat), for the proof, for the legs, for another block number, for a bare `ok`, for legs of another state root than the proof's, and for a checkpoint; so do Rome's own sidecar's `no` and a seat's sidecar being down (refused after about 7 s);
  - Rome's sidecar is asked `verify3` once for each call at submission (two for two seats' identical `Check` calls, three with a call of the operator's own first), and answering identical calls of one transaction differently is refused (above);
  - the seat participants hold this package and not the caller's package, and the transaction commits;
  - each seat's own ledger shows every check that committed, with its block number and line, and none that was refused, and never the caller's own exercise.

### What Canton does with a seat's `no`

When the seat's sidecar answers differently from Rome's, Canton refuses the transaction itself, with `LOCAL_VERDICT_EXTERNAL_CALL_RESULT_DISAGREEMENT` at the seat's participant, before the choice's own checks run. The choice's checks matter when every sidecar agrees on an answer that is wrong for the block (the test has that case), and when Rome's own sidecar says `no`. If a seat's sidecar is down, the seat's participant refuses with `CANNOT_PERFORM_ALL_VALIDATIONS`.

### A stale `Seat` id

`Archive` of a `Seat` needs both signatories, so neither the seat party alone nor Rome alone can archive it. If both do, an id left in a seat list makes the exercise fail (the contract is not there) and so refuses the block; the test shows it. `canton-zk-evm`'s seat removal is written to drop the id from the list.

## Not shown here

- The real `Advance` and `Checkpoint` calling these choices: they are written in `canton-zk-evm` against this package, with their own tests. The stand-in exercises the choices from a choice of the operator, as they will; that the seat's view is the same when the call sits inside `Advance`, whose signatories include other parties, is not shown here.
- A seat whose participant is down: the transaction then waits for Canton's confirmation timeout; this test stops a sidecar, not a participant.
- A modified participant of Rome: the refusal of conflicting answers for the same call is shown at Rome's own participant only (above).
- A real sidecar: the test's sidecars are stand-ins, so the line formats of `verify3` and `verifyFold` are not exercised here.
