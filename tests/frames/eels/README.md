# The EIP-8141 conformance port: EELS's frame tests on the Ostia fork

[EIP-8141](https://eips.ethereum.org/EIPS/eip-8141) frame transactions on Ostia (rule set 1) are checked against the Ethereum execution
spec tests ([EELS](https://github.com/ethereum/execution-specs), `ethereum/execution-specs`), made to run on Ostia's rules. This folder is
that port: the Python spec of the frame code re-derived on Osaka's interpreter and one gas dimension as a fork called Ostia, the test
framework's changes, EELS's own EIP-8141 test sources with the sender replaced, and the fixtures they fill. The node and the proven
program replay the fixtures later (they are not part of this folder).

Nothing of EELS is copied into this repository. `build.sh` takes EELS at its pinned commit from GitHub, makes the base of the port
(`prepare_base.py`), and applies the patches in `patches/`. What is committed is the difference, and the fixtures.

```
tests/frames/eels/build.sh WORKDIR                       # EELS at the pin + the base + the patches, in WORKDIR/execution-specs
tests/frames/eels/fill.sh WORKDIR/execution-specs OUT    # fill the sources with the Ostia fork (about a minute on four cores)
python3 tests/frames/eels/pack.py check OUT              # the fill is the committed fixtures, byte for byte
cd WORKDIR/execution-specs && uv run python REPO/tests/frames/eels/check_vectors.py REPO
tests/frames/eels/collect.sh WORKDIR/execution-specs IDS     # the test ids of EELS's sources and of the port
python3 tests/frames/eels/groups.py groups WORKDIR/execution-specs IDS   # GROUPS.md (and `cases`: CASES.md)
```

Run any of it on a machine that has `uv` (0.13.4 or later) and Python 3.12. A single file fills in seconds:
`uv run fill --fork Ostia tests/ostia/eip8141_frame_transactions/test_hasclaim.py -n 4 --output OUT`.

## What the Ostia fork is

`src/ethereum/forks/ostia` is Osaka's module tree with the frame code added. EELS's own frame code sits in `forks/bogota` and stands on
Amsterdam's gas model (two gas dimensions, a reservoir, a state journal with a block access list), which Osaka does not have, so it
could not be moved by changing imports: it is re-derived. Osaka's `State` journal, `Evm` and `Message` take the place of Amsterdam's,
the gas is one number, and the rules of Ostia's profile are in:

- one gas dimension: every frame's `limits.state` is 0 (a static rule), all gas is execution gas at Osaka's prices, the calldata floor
  is Osaka's 10 gas per token, and the block counts what the payer is charged (no EIP-7778, no EIP-7708 transfer logs);
- where the EIP charges state gas for an account that does not exist, 25,000 execution gas is charged for an account that is dead in
  EIP-161's sense (no code, nonce 0, balance 0): for value sent to one, after the balance check and before its code runs, and at an
  `APPROVE` with payment when `tx.sender` is dead;
- `blob_versioned_hashes` must be empty;
- two protocol verifiers, ML-DSA-65 at `0x7713` (gas 37,700) and ML-DSA-87 at `0x7714` (57,300), in place of the EIP's three (`0x81a1`
  to `0x81a3` are ordinary accounts, so the default code of an account without code cannot approve);
- the ML-DSA checks of EIP-8355 as precompiles at `0x12`, `0x13` and `0x14` (`vm/precompiled_contracts/mldsa.py`);
- the two changes the EIP made after the EELS pin: the proof commit flag is gone (its bit is reserved), and `nonce_keys` is in the
  payload (`[chain_id, nonce_keys, nonce, sender, frames, fees, blob_versioned_hashes]`) and must be empty.

The pure-Python ML-DSA of `dilithium-py` 1.5.1 (pinned) signs in the framework and verifies in the fork.

`check_vectors.py` holds the Python spec to the Rust crates, with the vectors they work out from their own writers and plain
arithmetic:

- `guest/frames/vectors/frames.json` (123): the signature and transaction hashes (8), which transactions decode (45), which pass the
  static rules and with which intrinsic cost, calldata floor, standard gas limit and maximum gas (52), the fee budget (9) and the
  settlement (9);
- `claims65.json` and `claims87.json` (36): the signature hash of each transaction and whether the first proof frame's claim holds;
- `guest/mldsa/vectors/mldsa-prices.json` (72): the output word and the gas of each vector through the fork's precompiles (the prices of the release);
- the framework's form of the test account is the bytes of `accounts/test/vectors/frame-account.json`.

A difference fails the run. There is none, but one thing is worth knowing: three transactions that the Rust codec refuses (a nonce of
2^64, a 33-byte fee, 65 frames) the Python spec decodes and then refuses in its static rules; both make the transaction invalid.

## The framework

Changes to EELS's test framework (`packages/testing`) and spec tools, in `patches/0002` and `patches/0003`:

- the `Ostia` fork (Osaka and the frame EIP's mixin, `eips/ostia/eip_8141.py`) and the `OsakaToOstiaAtTime15k` transition; the
  mixin carries the two verifiers, the three precompiles, the frame gas constants and the factory the tests deploy accounts with;
- `MlDsa65Signer` and `MlDsa87Signer`: a seed gives the key, the claim's `key` is the keccak-256 of the public key, the proof is the
  public key and the signature, and signing is deterministic. Each signature is cached in a file outside the repository (a fill with
  a cold cache signs about 800 signatures in a minute; `OSTIA_MLDSA_CACHE_DIR` moves the cache);
  `sign_message_hedged(message, rnd)` makes another valid signature from a fixed 32-byte `rnd` (FIPS 204's `Sign_internal`), reproducible too;
- `DEFAULT_FRAME_STATE_GAS_LIMIT` is 0, the proof commit flag is gone, `nonce_keys` is a field of the transaction (in the signature
  hash and the encoding), and the loader of the spec tools reads it;
- a frame transaction adds a leading proof frame for a sender that holds an ML-DSA signer, and none for an EOA key (there is no
  secp256k1 verifier); a frame whose target is an account the tests registered is priced by that account's code;
- the settlement counts one dimension (the header's `gas_used` is what the payer is charged);
- the automatic frame variants of state tests are off for the Ostia fork.

## The senders

EELS's tests send from EOAs that approve through the EIP's default code, and in rule set 1 that code cannot approve (the claim it needs
is a secp256k1 one). Each sender is now an account that approves on an ML-DSA claim: the test account of `accounts/frames/`, an
`APPROVE(0, 0, scope the frame allows * HASCLAIM(verifier, keccak256(public key), signature hash))`, in one straight line, because the
framework prices a frame's `code` as the sum of its opcodes. `account.py` makes it (`ml_sender`): ML-DSA-65 by default, ML-DSA-87
with `level=87`, and the no-claim variant (`no_claim=True`) that approves with no claim, for the tests where an ML-DSA proof would
change the rule under test (the floor and the gas of one frame). The sender is a contract at nonce 0, so each module carries
`pytest.mark.pre_alloc_mutable`: these fixtures replay in an engine and cannot run through EELS's execute mode.

A protocol-verifier test that does not carry the framework's `with_all_protocol_verifiers` marker is run by `conftest.py` against both
protocol verifiers and against `0x81a1` as an ordinary account (the id `ordinary_account_0x...81a1`).

Two things follow from the sender having code. A frame that calls the sender with no approval scope reverts (it runs `APPROVE` with
scope 0), so the frames that targeted the sender and had to succeed now target the entry point, or are expected to revert. And the
account cannot receive a transfer once it is deployed, so a test that tops up a payer does it with `SELFDESTRUCT` of a donor.

## The split into groups, and what could not be carried

`GROUPS.md` has one row for each of EELS's 218 test functions and each new one, with its group and what became of it. The table it comes
from, `groups.tsv`, was settled by reading each test (an earlier version came from a keyword search of the test text, and put tests in
the wrong group). `groups.py` holds the table to EELS's sources, to the port and to the collected test ids, and CI writes `GROUPS.md` and
`CASES.md` again and compares. `CASES.md` is the same for each case: of EELS's 1,434 cases (in the native test formats) 765 are carried
under the same id, 323 are re-pointed to a verifier of the profile and 20 are renamed (the three sets are kept apart from the dropped
ones, which are 326 and each have a reason), and the port adds 140 new. Of the 218 functions, **178 are carried**, **2 are renamed**
(`test_secp256k1_proof_of_another_account` and `test_secp256k1_claim_proved_by_two_signatures`, whose rules hold for any verifier, now
with ML-DSA keys; the second signature is a hedged one made from a fixed `rnd`), **38 are not carried**, and **6 are new**: the port has 186.

| Group | What | Carried | Renamed | Not carried | New |
|---|---|---|---|---|---|
| 1 | the three verifiers' own behaviour | 0 | 0 | 1 | 0 |
| 2 | claims to `0x81a1` to `0x81a3` | 0 | 0 | 0 | 1 |
| 3 | default-code approval | 5 | 0 | 6 | 2 |
| 4 | the canonical paymaster | 1 | 0 | 0 | 0 |
| 5 | tests for any verifier or any claim, pointed at `0x7713` and `0x7714` | 61 | 2 | 9 | 2 |
| 6 | everything else, with the sender replaced | 111 | 0 | 22 | 1 |

- **Group 1.** The whole test only where every case is one verifier's variant (`test_protocol_verifier_claims`). The three verifiers' own
  cases in the parametrized tests are dropped or re-pointed (`test_protocol_verifier_gas`, the schemes of `test_proof_accounts.py`, the
  operand cases of `test_hasclaim.py`), and the helpers of their rules are gone from `proof_helpers.py`. The EIP's third verifier has no
  counterpart: the profile has two.
- **Groups 2, 3 and 4: refusal tests, each beside a valid twin.** EELS expects one exception for every frame failure, so a refusal with an
  ML-DSA sender would still pass if the sender's own proof frame failed instead of the rule under test. Each refusal is a case of a test
  whose other case is the same transaction with the rule met, which fills as valid, and `groups.tsv` names both for every function of
  these groups (`groups.py` checks that the collected ids hold them). Each refusal was also filled with the fork's
  `FrameTransactionExecutionError` message logged, to see that it is the rule under test that refuses: a proof frame to each of `0x81a1`,
  `0x81a2` and `0x81a3` with the EIP's own valid proof (twin: an ML-DSA proof; refused at the proof frame of the address); the `VERIFY`
  frame of an EOA and of a codeless sponsor (twin: an account that approves; refused at that `VERIFY` frame); an explicit-digest proof
  to an account that tests for the signature hash (twin: the proof over the signature hash); the canonical paymaster, which approves only
  on its owner's secp256k1 claim (twin: the same code with an ML-DSA owner; with the owner's proof frame to `0x81a1` the transaction is
  refused at that proof frame, and in the case with no proof frame at the paymaster's `VERIFY` frame); and the sender that designates a
  protocol verifier (twin: a designation of an account that approves, with an ML-DSA proof that holds, so it is the `VERIFY` frame that
  refuses: it runs nothing and approves nothing). For each ML-DSA level: a wrong key hash, a proof one byte short or long, one gas too
  little, a claim over another message, and the other level's proof.
- **Group 5 against `0x81a1` as an ordinary account (AR14).** Each of the 37 tests that ran against the EIP's verifiers was to run also
  against `0x81a1`, now an account with no code. 14 are carried with the parameter `ordinary_account_0x...81a1` (the calls, the
  designations, the warmth of the address; `test_verifier_call_consumes_all_gas` calls `0x81a1` in its `codeless_account` case), and each
  of the other 23 is listed in `GROUPS.md` with its reason (the block access list tests are dropped; a proof frame to `0x81a1` never
  holds, which is group 2; a frame or a value call to an account with no code is Osaka's rule, or covered by a test named there).
  `test_eips_verifier_addresses_are_ordinary` checks the cold access (the measured gas of the first call), a call, `HASCLAIM` and the code
  size of the three addresses.
- **Not carried, by reason (38 functions).**
  - one gas dimension, no state gas: `test_state_gas.py` (8 of its 10), the two refill tests of `test_gas_settlement.py`, the two
    state-gas-cap tests of `test_static_validity.py`; and in carried tests the cases with a state reservation or a pre-refund boundary
    (EIP-7778), and the cases that pin an EIP-7708 transfer log;
  - the sender has code, so it is never dead at a payment approval and the new-account charge of an absent sender is reached by no
    transaction: `test_approve_creates_sender`, `test_approve_sender_creation_unaffordable` and
    `test_sender_creation_shortfall_halts_payment_approval` (see the findings);
  - blob hashes must be empty: the three blob files (7 functions), and the blob cases of `test_fee_budget.py`;
  - Osaka has no block access list: all of `test_block_access_lists.py` (8). The `BlockAccessListExpectation`s that remain in other
    sources have no effect on this fork;
  - the default code cannot approve: the five `test_default_code_*` tests of `test_proof_frames.py` and
    `test_default_code_approves_only_in_verify_frame` (replaced by group 3's refusals);
  - the proof commit flag is gone: `test_committed_protocol_verifier_claim`, and the committed cases elsewhere.
- Static rules: the static tests are carried, with new cases for the profile (`test_static_validity.py`: a state limit of 1, a
  non-empty `nonce_keys`, one blob hash) and the commit variants of the proof-frame cases replaced by the reserved flag bit 3 on a
  proof, a `VERIFY` and a `DEFAULT` frame (`test_proof_frames.py`).

## Size of the port

Measured on the tree `build.sh` makes, at the pin. The line counts of the patches are git's own (`git apply --numstat`).

| | Lines |
|---|---|
| Osaka's fork, the base of the port (copied by the build) | 11,255 |
| EELS's frame code taken from the Bogota fork as the base of the re-derivation (copied by the build): `frame_processing` 336, `frame_transaction` 780, `frame_interpreter` 855, `instructions/frame` 373, two protocol-verifier modules 103 | 2,447 |
| EELS's EIP-8141 tests (copied by the build) | 16,220 |
| Committed: the five patches, lines added / lines removed | 3,102 / 1,246 |
| of which new files (the two ML-DSA modules of the fork, 151 lines; `account.py`, `conftest.py`, `test_ostia_refusals.py`, 603) | 754 |
| Taken out before the patches (the build removes them, so the patches do not show them): `deleted.txt`, 5 files | 2,158 |
| `removed.txt`, 40 top-level definitions of the tests | 1,277 |
| the Ostia fork after the port | 14,325 |
| the tests after the port | 13,702 |

By patch (added / removed, files):

- the fork, 1,211 / 588 over 23 files: the six frame files re-derived from the Bogota fork's (`frame_transaction` 760 lines from 780,
  `frame_processing` 296 from 336, `frame_interpreter` 794 from 855, `instructions/frame` 374 from 373, `protocol_verifiers/mapping` 56
  from 65, `protocol_verifiers/__init__` 38 from 38); fifteen of Osaka's shared modules edited; and the two new modules (151 lines);
- the spec tools, 6 / 0 over 1 file (the loader reads `nonce_keys`);
- the framework, 362 / 64 over 13 files;
- the tests, 1,503 / 586 over 28 files: three new files (603 lines) and the rest edited, which is the sender rewrite (153 `ml_sender` calls make
  senders and payers; 50 of EELS's 245 `fund_eoa` calls remain, for recipients, delegated EOAs and the EOAs that send other transaction
  types), the cases of the three verifiers, the ordinary-account cases, the twins, and the state-gas and blob cases;
- the build's dependency list and lock, 20 / 8 over 2 files.

The size of the port was not known in advance. The shared modules took far fewer changed lines against Osaka than the 1,813 that the
Bogota fork changes against Amsterdam: Osaka lacks most of what those changes touch (the state-gas reservoir and its refills, the block
access list, Amsterdam's call and meter types), and the frame code was re-derived on Osaka's own `State`, `Evm` and `Message`.

## The fixtures

`fixtures/` holds what the fill writes, pinned by the SHA-256 of each file (`MANIFEST.sha256`, 530 lines; `PINS` holds the SHA-256
of the manifest): one archive per format, for the engines to replay.

| Format | Files | Cases |
|---|---|---|
| `state_tests` | 168 | 1,149 |
| `blockchain_tests` | 177 | 1,173 |
| `blockchain_tests_engine` | 177 | 1,173 |
| `transaction_tests` | 8 | 77 |
| **all** | **530** | **3,572** |

3,575 test items filled with no failure. A fill is deterministic: eight workers with a warm signature cache and one worker with a cold
cache write the same 530 files, byte for byte. `python3 tests/frames/eels/pack.py unpack DIR` unpacks the archives into the layout
of a fill. The fixtures name the Ostia fork (`Ostia`, and `OsakaToOstiaAtTime15k` for the transition tests), whose rules the engines
must carry; the pre-state of most holds a contract at nonce 0.

## Findings

- **`APPROVE` with payment cannot find `tx.sender` dead in rule set 1** (the new-account charge of an absent sender, AR9 ii). A sender
  approves execution only by running code at its own address (a frame to the sender), and an account with code is never dead, so the
  charge is made on no valid transaction. It is reachable below the transaction (a unit test of the approval function), not through a
  transaction, so the adapter vectors of that charge (`ar9-sponsor-dead-sender`, `ar9-approve-charge-oog`) cannot be transactions. The
  rule stays in the Python fork (`attempt_approval`) as the EIP words it, beside the value-to-dead charge, which is reachable and which
  `test_dead_target_entry_charge` fills.
- **Where the EIP's frame code and Ostia differ in a number**, found by the port: the 6,000 gas of a value-carrying frame belongs to
  frame transactions alone and is kept (Osaka's schedule has no such charge); the 12,500 gas refund of a set-code authorization to an
  existing account now comes off the gas of a failed transaction (no EIP-7778); a calldata floor with an ML-DSA proof (225,950 for a
  65 sender) is above the execution of most small tests, which is why the floor tests use the no-claim account.
- **`TXPARAM(0x0b)`, `FRAMEPARAM(0x09)` and `FRAMEPARAM(0x0b)` are 0** and the receipts' state gas is 0, as the profile says.
- The EIP's `PROOF` frame cannot carry a commit flag any more, so a proof is never signed, only its length: the hash vectors of the EIP
  at the pin (`test_transaction_hash.py`) pass, and the three that carry a blob hash are valid hashes and invalid transactions here.

## Licence

See `NOTICE`. The EELS lines that remain in the patches keep EELS's notices.
