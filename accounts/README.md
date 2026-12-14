# accounts

Post-quantum accounts for Ostia: an ERC-4337 smart account that only an ML-DSA-65 key can move or change. EntryPoint v0.9.0 and Nexus v1.2.0, both unmodified; our code is the validator that Nexus uses as its default and only validator, a recovery executor, and the factory. Apache-2.0. Deployed on Ostia TestNet (chain 770101): EntryPoint v0.9.0 at `0x3727f1a34a72c573f3420713197e5df5e2cf19d2`, `PqAccountFactory` at `0xb7773d6f5bef02e3bf84c5e406f6561368c0558d` and `PqValidator` at `0x650732b07cdb78ecb0fc10c9040a0dd594a6f15b` (the values are in [`../shared/pq/ostia.ts`](../shared/pq/ostia.ts)). The long explanation is at <https://docs.rome.builders/canton-zk-evm/quantum-safety>.

The ML-DSA-65 check is the precompile at `0x13` (the core crate `guest/mldsa/`, tag `ostia-mldsa-v0.1.0`). It has been live on TestNet since 13:42:00 UTC on 7 December 2026. The Foundry tests still run against a double of it, because forge has no ML-DSA precompile (see "Tests").

| Contract | What it does |
|---|---|
| `PqValidator` | The ERC-7579 validator, one singleton for all accounts, state keyed by the calling account. Checks ML-DSA-65 over `userOpHash`, and over the ERC-7739 digest for ERC-1271. Holds each account's key as the code of a small contract (SSTORE2) and its hash. The key can be replaced only by the account itself. |
| `PqRecoveryExecutor` | The ERC-7579 executor: a cold ML-DSA-65 key can replace the hot key after a delay (48 h by default); the account's hot key can cancel. |
| `PqAccountFactory` | One plain transaction from the user's EOA deploys and initialises the account (`PqAccountProxy`, Nexus's `NexusProxy` with its transient init flag cleared, over one implementation) with our validator as its only signer. |
| `MlDsa65` (library) | The call to `0x13`, the key as code, and the deploy-time known-answer check. |

## Pins

All in `PINS`; `deps.sh` clones each dependency at exactly its commit and fails on any other, nothing is changed after.

| What | Pin |
|---|---|
| EntryPoint | v0.9.0, `b36a1ed52ae00da6f8a4c8d50181e2877e4fa410` (eth-infinitism, GPL-3.0, test dependency only) |
| Nexus | v1.2.0, `8db1a6e41780dd0cc85298b0cbe6ab493adc6bb5` (Biconomy, MIT) |
| What Nexus itself builds with | the commits its `yarn.lock` resolves: ERC-4337 v0.7.0 interfaces `7af70c89...`, solady `1eb89b9a...` (v0.1.9), sentinellist `6dff696f...`, ExcessivelySafeCall `81cd99ce...`, PREP `73346412...`, composability `c4f072e1...`, OpenZeppelin 5.1.0 `69c8def5...` |
| ERC-7739 | the text of `ERCS/erc-7739.md` at commit `f95ce7f22bc2331e7f76a6268b7aff733cef839e` of ethereum/ERCs (status Draft), SHA-256 `2c2a0839...`; `check-pins.sh` fetches it and compares |
| ML-DSA vectors | `guest/mldsa/vectors/mldsa.json`, SHA-256 `fdb1749d...` |

**Nexus v1.2.0 on EntryPoint v0.9.0.** Nexus v1.2.0 was built against the ERC-4337 v0.7.0 interfaces (its `package.json`, and its own tests use EntryPoint v0.7). It runs unmodified on EntryPoint v0.9.0: the packed operation is the same, and Nexus treats `userOpHash` (an EIP-712 hash from v0.8 on) as opaque. Every operation test here goes through the real EntryPoint v0.9.0 and Nexus's real `validateUserOp`, `execute`, `installModule`, `uninstallModule`, `upgradeToAndCall` and `executeFromExecutor`. So no other EntryPoint version and no fallback account is needed. What is not shown: that our CREATE2 deployment of the EntryPoint lands the audited code at `0x433709009B8330FDa32311DF1C2AFA402eD8D009` (the code hash is checked at deploy).

Compile settings (`foundry.toml`): our sources solc 0.8.28, cancun, via IR, 200 runs. The sources of the EntryPoint and Nexus are theirs, unmodified, but the settings are chosen so each fits EIP-170 (24,576 bytes of runtime code; Ostia runs Osaka, which enforces it, and the test EVM here does not). The EntryPoint is compiled as eth-infinitism's `hardhat.config.ts` compiles `EntryPoint.sol` (0.8.28, cancun, via IR, 1,000,000 runs): 22,371 bytes. Nexus's files use the solc, runs and EVM version of its `foundry.toml` (0.8.27, prague, 777 runs) with via IR on, as its `hardhat.config.ts` does: 23,440 bytes. Nexus's `foundry.toml` as it stands (no IR) gives 29,265 bytes and its hardhat settings (via IR, 999 runs, cancun) 24,849, both over the limit. So the bytecode is built from their code, not with their test settings, and its code hash is that of this build. `Sizes.t.sol` fails if any contract the deploy places (EntryPoint, Nexus, NexusBootstrap, PqAccountProxy, PqValidator, PqRecoveryExecutor, PqAccountFactory) is over 24,576 bytes of runtime code or 49,152 bytes of init code (EIP-3860). The one exception is `NexusProxy.sol` (with `lib/Initializable.sol`), the proxy our factory deploys as `PqAccountProxy`: it is compiled with our settings, with the factory.

## The interface

### The call to 0x13

`STATICCALL` to the constant `0x13`, never a setting. Input: public key (1,952 B), then signature (3,309 B), then the message; empty context (EIP-8355). A check passes only if the call succeeds, `returndatasize() == 32` and the word is 1. An address with no code answers with no data, so before the precompile is active nothing passes.

**Deploy-time known-answer check.** `PqValidator`, `PqRecoveryExecutor` and `PqAccountFactory` each call `0x13` in their constructors with two built-in vectors from the core crate's file (`src/MlDsaKat.sol`, made by `gen-kat.mjs`; `check-pins.sh` fails if it differs from the file): the valid one must answer the word 1 and the invalid one the word 0, each with 32 bytes. Anything else reverts `KnownAnswerFailed`. Tests: no code at `0x13`, a precompile that answers 1 to everything, 0 to everything, 31 or 33 bytes, no data, a revert, or the word 2.

### User operations

The signer signs `userOpHash`, the 32 bytes `EntryPoint.getUserOpHash(op)` returns (EntryPoint v0.9.0: an EIP-712 hash that binds the EntryPoint and the chain id), with the ML-DSA-65 key and the empty context. `op.signature` is the 3,309 raw signature bytes and nothing else. Any other length fails before `0x13` is asked. The nonce key is 0 (Nexus: validation mode 0, the default validator, ours).

### ERC-1271 and ERC-7739

Nexus's `isValidSignature(hash, signature)` takes the first 20 bytes of `signature` as the validator's address (20 zero bytes means the default validator, ours), and passes the rest to `PqValidator.isValidSignatureWithSender(sender, hash, data)`. The signer signs a 32-byte digest, defined here exactly as the pinned ERC-7739 text defines it. **The signer in Rome's pages follows this section.**

The account's domain is the one its `eip712Domain()` (ERC-5267) gives; Nexus v1.2.0 gives `fields = 0x0f`, `name = "Nexus"`, `version = "1.2.0"`, `chainId` the chain's, `verifyingContract` the account, `salt = 0`. If the account gives other fields or a salt, or a chain id or a `verifyingContract` that is not this chain and this account, the validator gives no digest and the signature is invalid.

With `‖` for concatenation, `hash` the bytes32 given to `isValidSignature`, and `sig` the 3,309-byte ML-DSA signature:

```
DOMAIN_TYPEHASH   = keccak256("EIP712Domain(string name,string version,uint256 chainId,address verifyingContract)")
ACCOUNT_DOMAIN    = keccak256(abi.encode(DOMAIN_TYPEHASH, keccak256(name), keccak256(version), chainId, account))
```

**PersonalSign** (`data` = `sig`, 3,309 bytes, nothing added). The signed digest is

```
keccak256(0x1901 ‖ ACCOUNT_DOMAIN ‖ keccak256(abi.encode(keccak256("PersonalSign(bytes prefixed)"), hash)))
```

`hash` is the 32 bytes the application gave `isValidSignature`; the signer does not apply the `\x19Ethereum Signed Message` prefix itself: for an EIP-191 message the application already built `hash` from it.

**TypedDataSign** (`data` = `sig ‖ APP_DOMAIN_SEPARATOR ‖ contents ‖ contentsDescription ‖ uint16(contentsDescription.length)`, all fixed and packed, the length big-endian). It applies when `data` has exactly that length (3,309 + 32 + 32 + the length it states + 2) and `hash == keccak256(0x1901 ‖ APP_DOMAIN_SEPARATOR ‖ contents)`. `contents` is `hashStruct(originalStruct)`. `contentsDescription` is either `contentsType` (implicit mode: it ends with `)` and starts with `contentsName`, which ends at the first `(`) or `contentsType ‖ contentsName` (explicit mode: `contentsType` ends at the last `)`, and the name after it has none). The signed digest is

```
typeHash   = keccak256("TypedDataSign(" ‖ contentsName ‖ " contents,string name,string version,uint256 chainId,address verifyingContract,bytes32 salt)" ‖ contentsType)
structHash = keccak256(abi.encode(typeHash, contents, keccak256(name), keccak256(version), chainId, uint256(uint160(account)), bytes32(0)))
digest     = keccak256(0x1901 ‖ APP_DOMAIN_SEPARATOR ‖ structHash)
```

The ERC's recommended checks are enforced: `contentsName` must not be empty, must not start with `a` to `z` or `(`, and must not contain `,`, a space, `)` or a zero byte. Data that has the TypedDataSign shape and rebuilds `hash` is never read as PersonalSign: if it fails, the signature is invalid.

The ML-DSA message is the 32-byte digest, empty context, in both workflows. The validator never signs or checks the bare `hash`: a signature over it does not pass.

Worked values (the tests hold them, worked out with `cast`, not with our code): chain id 31337, account `0x00000000000000000000000000000000000A11CE` with domain `Nexus` / `1.2.0`, `hash = keccak256("hello") = 0x1c8aff95...deac8`:

| Case | Digest |
|---|---|
| PersonalSign | `0xb10b9464d9baab03638f2b4f2df0109060bd5d5b19e580bdba95fd9c5ea7e597` |
| TypedDataSign, implicit: `APP_DOMAIN_SEPARATOR = keccak256("app domain separator example")`, `contents = keccak256("contents example")`, `contentsType = "Mail(address from,address to,string message)"` | `0xc686b31970b10b489a36b668fb6c466a931b9869eeaace5a73818a56b1998d36` |
| TypedDataSign, explicit: the same, `contentsDescription = "Person(string name,address wallet)Mail(Person from,Person to,string message)" ‖ "Mail"` | `0x2d5e833416c9474fce61132f95b764822435c4f67552783b2000bf1fd03acdc2` |

(For the TypedDataSign cases the `hash` given to `isValidSignature` is `keccak256(0x1901 ‖ APP_DOMAIN_SEPARATOR ‖ contents)` = `0xbd8d9e3f...9718`.)

Support detection: `isValidSignature(0x7739773977397739773977397739773977397739773977397739773977397739, "")` on the account returns `0x77390001`.

### Keys and signatures

- The public key is the 1,952 raw bytes (FIPS 204 `pkEncode`), the signature the 3,309 raw bytes, the context empty.
- `PqValidator.onInstall(data)`: `data` is the public key. One key per account; a second install reverts `AlreadyInstalled`. `onUninstall` always reverts: the account's key can be replaced, never removed. The key is written once as the code of a new contract (a STOP byte, then the key), so a check reads it with one `EXTCODECOPY`.
- `replaceKey(bytes newPublicKey)` and `replaceKeyFromPointer(address pointer, bytes32 newKeyHash)` change the calling account's own key only (the state is keyed by `msg.sender`; a caller with no key reverts `NotInstalled`). The pointer form, used by the recovery executor, accepts only a contract whose code is a STOP byte and 1,952 bytes that hash to `newKeyHash`.

### Recovery

The cold key signs six 32-byte words (192 bytes, empty context), the ABI encoding of:

| # | Word | What it stops |
|---|---|---|
| 1 | `keccak256("Rome PQ recovery v1")` | use of the signature for anything else the key signs |
| 2 | `block.chainid` | replay on another chain |
| 3 | the recovery executor's address | replay to another executor with the same key |
| 4 | `account` | replay on another account with the same cold key |
| 5 | `newKeyHash`, the `keccak256` of the new ML-DSA-65 public key (the hash the validator stores) | a change of the new key |
| 6 | `nonce`, the executor's recovery nonce for this account | replay of a used or cancelled request |

- `onInstall(abi.encode(bytes coldPublicKey, uint48 delay))`; delay 0 means 48 hours. The cold key is stored like the hot one, as code, with its hash.
- `startRecovery(account, newPublicKey, signature)`: anyone, a plain transaction. Checks the signature at `0x13` (65,972 gas for the 192 bytes, provisional), writes the new key as code, records `readyAt = now + delay`, increments the nonce. Refused while a request is pending.
- `cancelRecovery()`: only the account itself (its state is the caller's), so an operation its hot key signed. Deletes the request and increments the nonce, so the cancelled request's signature is dead.
- `finishRecovery(account)`: anyone, after `readyAt`. The one call the executor ever makes on an account: its `executeFromExecutor`, single call, to `PqValidator.replaceKeyFromPointer`.
- `setColdKey(coldPublicKey, delay)` and the executor's install and uninstall are the account's own. The recovery nonce is kept across an uninstall.
- The cold key never signs operations or ERC-1271: it is not the validator's key.

### Onboarding

`PqAccountFactory.createAccount(publicKey)`, from the user's EOA, as the EOA's own transaction. It deploys a `PqAccountProxy` (Nexus's `NexusProxy`, runtime code unchanged) over the factory's implementation by CREATE2 with `salt = keccak256(abi.encode(msg.sender, keccak256(publicKey)))`. The proxy's init call is Nexus's `initializeAccount`, with Nexus's own `NexusBootstrap` as bootstrap, which installs the key in our validator. The address (`computeAddress(owner, publicKey)`) is a function of the factory, the EOA and the key, so nobody else can deploy it and nobody can deploy it with another key. The account is created and initialised in that one constructor, and the proxy's constructor then clears Nexus's transient init flag, which `NexusProxy` leaves set until the end of the transaction: while it is set, `initializeAccount` accepts any caller, so in the ERC-4337 init-code flow a later operation of the same bundle could initialise the new account with its own bootstrap and take it over. With the flag cleared nobody can call `initializeAccount` on the account, in that transaction or later (`Factory.t.sol` replays the attack and fails it, with a control that shows it works on a plain `NexusProxy`). In the init-code flow the factory's caller is the EntryPoint's sender creator, so the address is a function of the factory, the sender creator and the key: anyone may deploy it, and it always has the key it was computed from. The factory keeps no right over the account afterwards. The account holds no ETH yet: with no paymaster the EntryPoint takes each operation's prefund from the account's deposit, so the user funds the account (deposit) before its first operation.

**Call the factory directly from the EOA.** Nexus leaves its init flag (a transient storage slot) set until the end of the deploying transaction, so a contract that deploys an account can re-initialise it again in the same transaction. That is why the EOA is part of the address: only the EOA that onboards can deploy its address, and a contract that onboards only gets an address of its own.

**Deploy order and wiring.** The Nexus implementation and Nexus's `NexusBootstrap` are each deployed with our validator as their default validator and a key nobody holds (a pseudo-random 1,952 bytes, not derived from any secret), which Nexus's constructors install in the validator for themselves, the way Nexus blocks its own implementation. The factory's constructor refuses to deploy unless both have a key in the validator, unless `INexus(implementation).isInitialized()`, and unless the known-answer check passes. Order: EntryPoint, validator, implementation, bootstrap, factory, executor.

## Frame-transaction test account

Test code, not a user account and not audited: the sender of an EIP-8141 frame transaction in the tests of Ostia's frame-transaction support (`frames/`, never deployed for users). It approves a VERIFY frame on a claim to a protocol verifier (ML-DSA or SLH-DSA): one instance per scheme and level, key = `keccak256(public key)`, held in its code. The opcodes (`APPROVE` `0xaa`, `TXPARAM` `0xb0`, `FRAMEPARAM` `0xb3`, `HASCLAIM` `0xb4`) are the numbers of EIP-8141 at `d44d2fd4`; solc has no names for them, so the Yul sources carry them with `verbatim`.

| Account | Source | Verifier | Creation argument |
|---|---|---|---|
| ML-DSA-65 | `frames/FrameAccount65.yul` | `0x7713` | the 32-byte key hash |
| ML-DSA-87 | `frames/FrameAccount87.yul` | `0x7714` | the 32-byte key hash |
| SLH-DSA-SHA2-128s | `frames/FrameAccountSlh128s.yul` | `0x7715` | the 32-byte key hash |
| no claim (test-only) | `frames/FrameAccountNoClaim.yul` | none | none |

The code is one straight line (no jump, no revert path, no stop, no state or call opcode), because the EELS test framework prices `code=` as the static sum of its opcodes. It runs `APPROVE(0, 0, FRAMEPARAM(TXPARAM(0x0a), 0x06) * HASCLAIM(verifier, keyHash, TXPARAM(0x08)))`: the scope the frame allows, times 1 if the transaction proves this account's ML-DSA claim over its signature hash. With no such claim the scope is 0 and `APPROVE` reverts, so a wrong key hash, another message or the other level's proof approve nothing. (a short proof fails its own proof frame, so the transaction is invalid before the account runs.) The no-claim account runs `APPROVE(0, 0, FRAMEPARAM(TXPARAM(0x0a), 0x06))`.

Runtime code (50 bytes for a claim account, `V` = `7713`, `7714` or `7715`; 9 bytes for the no-claim account):

```
6008 b0              PUSH1 0x08, TXPARAM         msg = the signature hash
7f <key hash>        PUSH32                      key (byte 4 to 35)
61 V                 PUSH2                       verifier
b4                   HASCLAIM                    0 or 1
6006 600a b0 b3      PUSH1 6, PUSH1 0x0a, TXPARAM, FRAMEPARAM   the frame's allowed scope
02                   MUL
5f 5f aa             PUSH0, PUSH0, APPROVE
```

No-claim: `6006 600a b0 b3 5f 5f aa` = `0x6006600ab0b35f5faa`.

**As an EELS `Op` expression** (execution-specs at `fe2dd431`), these two forms render to exactly the reference bytes (`V` the verifier as an int, `KEY` the 32-byte key hash):

```
Op.APPROVE(Op.PUSH0, Op.PUSH0, Op.MUL(Op.FRAMEPARAM(Op.TXPARAM(0x0a), 0x06), Op.HASCLAIM(V, Op.PUSH32[KEY], Op.TXPARAM(0x08))))
Op.APPROVE(Op.PUSH0, Op.PUSH0, Op.FRAMEPARAM(Op.TXPARAM(0x0a), 0x06))
```

EELS pushes an int argument at its minimal width, and the int 0 as `PUSH1 0x00`, not `PUSH0` (`_stack_argument_to_bytecode`, `vm/opcodes.py`). So a literal `0` in place of `Op.PUSH0` gives 52 and 11 bytes and prices at 35 and 16, and a key hash passed as an int with a leading zero byte becomes `PUSH31`; hence `Op.PUSH0` and `Op.PUSH32[KEY]`. The framework's gas for the four frame opcodes (`forks/forks/eips/bogota/eip_8141.py`) is the one counted below.

The creation code of each account is in `test/vectors/frame-account.json`, built from the Yul by `check-frame-account.sh` (solc 0.8.28, no optimizer, cancun; the optimizer adds a `DUP1` and a `STOP`). Creation code followed by the 32-byte key hash makes the claim account; a creation with any other argument length reverts.

**Gas, by counting** (`FrameAccount.t.sol` counts it from the bytes): the VERIFY frame's code costs 33 for a claim account (PUSH1 3, TXPARAM 2, PUSH32 3, PUSH2 3, HASCLAIM 3, PUSH1 3, PUSH1 3, TXPARAM 2, FRAMEPARAM 2, MUL 5, PUSH0 2, PUSH0 2, APPROVE 0) and 14 for the no-claim account. Add the frame's entry access to the account: 100 when it is `tx.sender` (warm at the start of the transaction), 2,600 when it is another account, such as a paymaster. So a VERIFY frame uses 133 (sender, claim), 114 (sender, no claim), 2,633 (other account, claim) and 2,614 (other account, no claim), before the per-frame cost the transaction itself charges. The ML-DSA check is not in these: it is the proof frame's.

**The deploy frame, measured.** The account is deployed by `CREATE2` from a DEFAULT frame through a factory: `frames/Create2Factory.yul`, this folder's own test fixture (21 bytes of runtime code, straight-line, no storage, no `GAS` and no other opcode the validation trace rules ban, so it passes them as the deploy frame's callee; its bytes are in the vector file and in `FrameAccount.t.sol`). Its calldata is a 32-byte salt, then the creation code (followed by the key hash for a claim account); it returns the address `CREATE2` gave, or 0 if the creation failed. The deploy frame's whole execution gas is measured in forge (`FrameAccount.t.sol`: a call to the factory between two `GAS` reads, calibrated by a cold call to an address with no code) and equals the count, to the gas:

| Account | factory's entry access | factory's code | `CREATE2` | hashing and word cost | constructor | code deposit (200 per byte) | total gas used, and the least limit |
|---|---|---|---|---|---|---|---|
| claim (65, 87 or SLH-DSA-SHA2-128s) | 2,600 | 66 | 32,000 | 24 + 8 | 92 | 50 B: 10,000 | **44,790** (the creation alone: 42,124); limit at least **44,940** |
| no claim | 2,600 | 48 | 32,000 | 6 + 2 | 44 | 9 B: 1,800 | **36,500** (the creation alone: 33,852); limit at least **36,519** |

The creation is 120 B of initcode for a claim account (88 B of code, 32 B argument) and 31 B for the no-claim account. The factory's entry access is always cold, 2,600: only proof frames (with their own access sets) and an expiry frame can come before the deploy frame. The frame's data (salt and creation code) is not in these figures: it is charged in the transaction's intrinsic cost (`frame_data_cost` inside `frame_tx_intrinsic_gas`), not from the frame's execution gas limit. Forge runs Cancun's rules; none of these prices differs in Osaka. What stays open is the re-check on the node image's CI run.

**The deploy frame's limit is not the gas it uses.** `CREATE2` hands the constructor and the code deposit all but 1/64 of the gas left after its own charge (EIP-150). A claim account's constructor and deposit need 10,092 (92 + 10,000), a no-claim account's 1,844 (44 + 1,800). The frame's `limits.execution` must therefore be at least **44,940** for a claim account and **36,519** for the no-claim account, not the 44,790 and 36,500 it uses. The factory runs with the limit less its entry access (2,600): 42,340 and 33,919. Below that, `CREATE2` returns 0 and the deploy frame still succeeds with no code at `tx.sender`; nothing fails at the deploy, and the VERIFY frame then runs the default code, which reverts, so the transaction is invalid. The validation-prefix budget (`MAX_VERIFY_GAS`) adds up frame limits, not gas used, so these are the figures to hand to it. `FrameAccount.t.sol` calls the factory with 42,340 and 33,919 (deploys the account) and with one gas less (returns address 0, no revert). The account's constructor runs in the same frame: its executed path (the length check's jump taken, then `RETURN`) has no banned opcode, and the `INVALID` byte after `RETURN` never runs; a test pins that.

**The code outside a VERIFY frame, and funding in advance.** The code runs `TXPARAM` first in every call, then reads the allowed scope of the frame that runs it. In any other transaction type the first `TXPARAM` halts exceptionally and uses all the gas passed in. Inside a frame transaction the approval-scope bits are valid on DEFAULT and SENDER frames as well as on VERIFY frames (EIP-8141's Flags table), so what a call does depends on its frame. A call with no scope (a frame whose allowed scope is 0) reverts, because `APPROVE` is given scope 0. A call from another contract reverts too, but not for that reason: the code reads the allowed scope of the transaction frame that runs it, and that scope can be nonzero. `APPROVE` reverts there because `ADDRESS` is not the resolved target of the frame. A DEFAULT or SENDER frame to the account that carries a scope runs `APPROVE` as a VERIFY frame does: with the claim it approves where `APPROVE`'s rules allow (for example payment in a SENDER frame after a VERIFY frame approved execution only), and otherwise it reverts. So a plain transfer or call cannot fund the account once it is deployed. An instance is therefore **funded at its address before it is deployed** (an ETH transfer to the computed `CREATE2` address, which has no code yet): every self-paid send in the open list depends on it, and so does the TestNet deploy of the instances ahead of activation.

`FrameAccount.t.sol` also runs the real bytes in a small interpreter of the four frame opcodes, with EIP-8141's stack orders, and checks what reaches `APPROVE` for every allowed scope and for a claim that holds, a wrong key hash, another message, the other level's verifier and a verifier word with upper bits.

## The user account of frame transactions

`direct/DirectAccount.yul` is the account a user signs EIP-8141 frame transactions with. Its runtime is 102 bytes, and it has no storage, no admin, no upgrade and no Rome key. In a VERIFY frame (the top-level call is from `0xaa`, the frame's mode is 1) it runs `APPROVE(0, 0, FRAMEPARAM(cur, 0x06) * HASCLAIM(V, KEY, TXPARAM(0x08)))`: the scope the frame allows, if the transaction proves its own key's claim over its signature hash, and scope 0 (a revert) if not. A top-level call from `0xaa` in any other frame (a DEFAULT frame) reverts. A call from anyone else reverts if it has data and stops if it has none, with or without value. The path a transfer runs costs 41 gas, so a transfer whose gas limit is exactly 21,000 (the transaction's own cost) leaves it none and fails once the account exists.

One template serves every scheme and level. `V` (the protocol verifier's address, 20 bytes) and `KEY` (`keccak256` of the public key, 32 bytes) follow the creation code as its two arguments, and the constructor writes them into the runtime as the operands of its `PUSH20` (byte 61) and `PUSH32` (byte 28); a creation with any other length reverts. The address is the standard deployer's (`0x4e59b44847b379578588920cA78FbF26c0B4956C`) `CREATE2` address at salt 0, so it follows from `V` and `KEY` alone, and the deploy frame's data is 32 zero bytes, then the creation code, `V` and `KEY`. Anyone can create the account that way; it has the same code whoever does. Levels now: ML-DSA-65 (`0x7713`) and ML-DSA-87 (`0x7714`).

`test/vectors/direct-account.json` holds the creation code (`check-frame-account.sh` writes it from the Yul), and `../load/mixed/scripts/direct-account.mjs` writes the rest: the deployer's bytes, the template and template hash of each level, the gas of the transfer path (41) and the least deploy-frame limit (55,564, with the deployer's 2,600 entry access), and address vectors (three seeds at each level). `direct-account.mjs` also writes `direct/template.json`, the production file of the deploy constants that `shared/pq/frame.ts` reads. `direct-account.mjs --check` recomputes all of it, and the tests below measure the two gas figures.

## Tests

```
accounts/deps.sh                 # clone the pinned dependencies into accounts/lib
accounts/check-licence.sh        # sources are Apache-2.0 and import no GPL file
accounts/check-pins.sh           # the ERC text, the vector file, the known-answer file
accounts/check-frame-account.sh  # the frame test account's and the user account's Yul compile to their vector files (solc 0.8.28)
cd accounts && forge build && forge test
```

Run `forge build` first: the tests deploy the EntryPoint and Nexus from the artifacts it wrote (`out/EntryPoint.sol/EntryPoint.json` and the like).

**The double of `0x13`** (`test/MldsaDouble.sol`). Forge has no ML-DSA precompile, so a small contract is etched at `0x13`. It answers a 32-byte word for the exact `keccak256` of the whole input and no data for any other input, as an address with no code does. (Not `vm.mockCall`: it matches any call whose data only starts with the mocked bytes, so a longer message would pass on a shorter one's answer. `test/Double.t.sol` shows the difference matters.) It is kept honest by the vector file: every `0x13` vector of `guest/mldsa/vectors/mldsa.json` is loaded with the file's own answer, and `Double.t.sol` checks that each one answers as the file says, that the file is the pinned one, and that the two built-in known-answer vectors are in it. A test that needs an input to pass that only it knows (the hash of an operation) says so with `accept`, one exact `public key ‖ signature ‖ message` at a time, and the key and signature there are filler of the right size. So the tests show what our contracts send to `0x13` and what they do with the answer; they cannot show that real signatures verify. That is the integration level on the real node, now that the precompile is live (the same suite, with `0x13` the real precompile, and real signatures from the signer).

| File | What it shows |
|---|---|
| `Double.t.sol` | the double answers what the vector file says and nothing else |
| `Erc7739.t.sol` | the digests above for both workflows, implicit and explicit; bound to the account and the chain; never the bare hash; the sanitising of `contentsName`; wrong lengths and shapes; an account whose domain lies; support detection |
| `Validator.t.sol` | the deploy-time check on all three contracts; install and replace; user operations through the real EntryPoint (valid, wrong, short and long signatures, another account's, no precompile); the 3,309-byte signature reaching the validator unchanged; ERC-1271 through Nexus (PersonalSign, TypedDataSign, replay on another account or chain, the bare hash) |
| `Recovery.t.sol` | start, wait and finish; the delay; a signature for another chain, executor, account, nonce or new key refused; cancel by the account only and the old signature dead; the cold key signing nothing else; uninstall |
| `Factory.t.sol` | the address bound to the EOA and the key; the wiring checks; gas |
| `Authority.t.sol` | replays `test/vectors/validator-authority.json`, which the Lean model of the validator's key control writes (`../formal/`, SHA-256 in `../PINS`): 621 call sequences by three accounts, and after each call the outcome, every account's key and the storage the call wrote (only the caller's own entry, nothing on a revert); and that the three entry points that are not `view` or `pure` are the model's and the contract has no `fallback` or `receive` |
| `Invariant.t.sol` | the account's invariant, below |
| `FrameAccount.t.sol` | the frame test account: its bytes, gas by counting, straight-line shape, creation argument, and what it hands to `APPROVE`; the CREATE2 factory of the deploy frame (bytes, trace rules) and the deploy frame's whole gas, measured |
| `DirectAccount.t.sol` | the user account: creation lengths; the runtime on every input it branches on (caller, mode, data, allowed scope, claim) by an interpreter; no claim approves nothing; transfers and calls with data on the real code, and the gas of the path; the opcode scan; the least deploy-frame limit; the address vectors and the templates |
| `Sizes.t.sol` | every contract the deploy places is within 24,576 bytes of runtime code and 49,152 bytes of init code (EIP-170, EIP-3860) |

**The invariant test.** Holding the user's former ECDSA key (its EOA), and again as the factory, the deployer and a Rome key, it tries: every direct entry of Nexus (`execute`, `executeFromExecutor`, `executeUserOp`, `executeComposable`, `validateUserOp`, `installModule` and `uninstallModule` of every module type, `upgradeToAndCall`, `initializeAccount`, `setRegistry`, `emergencyUninstallHook`, the fallback with owner and upgrade selectors), each of which must fail with the error that closes that path (not a wrong encoding); a user operation signed with ECDSA, and one with a 3,309-byte signature `0x13` does not accept, under every validation mode (validate, module enable, PREP, an undefined one) and every nonce key (validator `address(0)`, our validator, an ECDSA validator, the former key's address, the factory, a Rome key); ERC-1271 with ECDSA signatures; our validator's and executor's entries as these callers; a recovery for another account, chain, executor or nonce. Controls show the same calls open to the EntryPoint and to the account itself. The authority set is read two ways and compared with the expected one: the account's state and its events (the proxy's implementation slot is the account's only storage write at onboarding; the admin and beacon slots are empty; no validator beside ours, no executor, no hook, no fallback handler; the only events are `Upgraded`, `KeyInstalled` and `AccountCreated`). With a valid ML-DSA signature the same paths pass where they should: funds, install and uninstall of an executor, an upgrade (only through the account itself, and only the account can upgrade again), key replacement. Nexus meets the invariant, so the fallback accounts (Safe and Kernel) are not needed.

## Gas

Measured in forge with the double (it adds a few thousand gas of its own; the check at `0x13` is not in the numbers; add its 65,762 gas for a 32-byte hash, 65,972 for the 192-byte recovery message, provisional until the chain config's gas values are final):

| | Gas |
|---|---|
| `createAccount` (the key written as code is about 400k of it) | about 576,000 |
| One operation through `handleOps` (a transfer) | about 130,000, plus the check |

## Not here

- The deploy script and the EntryPoint's code-hash check at deploy. The contracts are deployed on TestNet (see the top of this page).
- The integration level on our reth build with `0x13` active (a local-network test with real signatures). The signer in Rome's pages, [`../shared/pq`](../shared/pq/README.md), follows the layouts above.
- A Lean 4 model of the invariant and its workflow.
- The bundler: [`../bundler`](../bundler/README.md).
- An outside audit of the validator, the recovery executor and the factory wiring, before MainNet.
