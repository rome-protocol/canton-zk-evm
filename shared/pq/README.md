# The post-quantum signer and operation builder

This is the code a dapp needs to give a person an Ostia post-quantum account. It is:

- the **ML-DSA-65 signer** (FIPS 204): a key from a 32-byte seed, a 24-word backup phrase, an encrypted copy in the browser, and signatures over an operation hash and over the ERC-7739 digests;
- the **ERC-4337 operation builder**: the account's address, the packed operation and its hash, the call data of one call or a batch of calls, the init code of a first use, the gas and the fees;
- the **bundler client**: it sends the signed operation to Ostia's public bundler and waits for its block, and gives the bundler's errors in plain words;
- the **frame builder** (`frame.ts`): the direct-signing send as a type 0x06 frame transaction, from an ML-DSA-65 or ML-DSA-87 key, with no account contract to call and no bundler. It reads and sends nothing: it returns the transaction's bytes and hash.

The account is a Nexus smart account made by `PqAccountFactory`. Its only signer is the ML-DSA-65 key, checked by `PqValidator` at precompile `0x13` ([`accounts/`](../../accounts)). The user signs the operation with that key and signs no ECDSA message. The Snap in [`../../snap`](../../snap) uses this code, and so does Ostia's Swap. [docs.rome.builders](https://docs.rome.builders/canton-zk-evm/quantum-safety) explains the account and the precompile.

It is TypeScript with no build step and no package of its own: copy or import the files. There is no npm package. It needs `@noble/post-quantum`, `@scure/bip39` and `viem`, which your project installs at the versions in [`snap/package.json`](../../snap/package.json). Imports carry the `.ts` extension (`./signer.ts`).

## The deployment (Ostia TestNet, chain 770101)

| What | Value |
|---|---|
| RPC | `https://ostia.testnet.romeprotocol.xyz/rpc` |
| Bundler | `https://ostia.testnet.romeprotocol.xyz/bundler` |
| EntryPoint (v0.9, not the usual `0x4337...` address) | `0x3727f1a34a72c573f3420713197e5df5e2cf19d2` |
| `PqAccountFactory` | `0xb7773d6f5bef02e3bf84c5e406f6561368c0558d` |
| `PqValidator` | `0x650732b07cdb78ecb0fc10c9040a0dd594a6f15b` |
| Gas coin | tROME (18 decimals), from the faucet at <https://ostia.testnet.romeprotocol.xyz> |

They are in one file, [`ostia.ts`](ostia.ts), with the gas figures of a real run.

## Use it in a dapp

Make or restore a key, find the account, and send one operation.

```ts
import { keyFromSeed, newSeed } from "./signer.ts";
import { phraseToSeed, seedToPhrase } from "./phrase.ts";
import { makeChain } from "./chain.ts";
import { accountAddress } from "./account.ts";
import { defaultDeps, sendCalls } from "./send.ts";

// 1. Make a key, or restore one from its 24 words.
const seed = newSeed();                          // 32 random bytes
const words = seedToPhrase(seed);                // show these once: they are the key itself
const key = keyFromSeed(phraseToSeed(words)!);   // phraseToSeed gives null for a bad phrase

// 2. The account's address. It is computed by the factory, so it is known before the account exists.
const account = await accountAddress(makeChain(), key);
// Send some tROME to `account` first: it pays its own network fee.

// 3. Build, sign and send one operation through https://ostia.testnet.romeprotocol.xyz/bundler.
const deps = defaultDeps(account, () => key);
const sent = await sendCalls(deps, [
  { to: "0x000000000000000000000000000000000000dEaD", value: 1_000_000_000_000n, data: "0x" },
]);
console.log(sent.transactionHash);               // the bundle's transaction on Ostia
```

`sendCalls` reads the nonce, the account's code, the balance, the EntryPoint deposit and the gas price, estimates each call from the account, builds the operation, refuses with plain words when the account cannot pay, signs the operation hash with the key, sends it and waits for the receipt. Several calls in the array are one ERC-7579 batch operation (`mode = 0x01 || 0...0`, `abi.encode(Execution[])`), so an approve and the call that needs it succeed or fail together. A call that cannot be estimated can carry a `gas` figure to assume instead.

For more control use the pieces: `prepareOperation` gives the unsigned operation and what it needs, `signHash` ([`account.ts`](account.ts)) signs a hash and checks the signature with the same library before it leaves, `makeBundler` ([`bundler.ts`](bundler.ts)) sends and waits, and `feeReserve` says what must stay in the account when it sends all its tROME.

### Keep the key in the browser

`vault.ts` keeps only AES-GCM ciphertext of the seed, under a key made from the person's passphrase with PBKDF2-SHA-256 (600,000 rounds) through WebCrypto. The public key sits beside it and is bound into the ciphertext.

```ts
import { sealSeed, openSeed, saveRecord, loadRecord } from "./vault.ts";
import { holdKey, heldKey, lockKey } from "./session.ts";

saveRecord(await sealSeed(seed, key.publicKey, passphrase));       // at setup
const again = keyFromSeed(await openSeed(loadRecord()!, passphrase)); // later; a wrong passphrase throws WrongPassphraseError
holdKey(again);                                                    // in page memory only, overwritten by lockKey()
```

`session.ts` tells a listener when a key is held or locked (`onKeyChange`). The seed is random and is never derived from a wallet signature. The backup phrase is the seed as 24 words of the standard English list, with no stretching. It is not a wallet phrase, and a person who holds it holds the key.

### The first use of an account

The account is created inside its first operation (the operation carries the init code). The signer needs nothing special: `sendCalls` adds the init code while the account has no code. Ostia's bundler front sends that first operation itself, as a direct `EntryPoint.handleOps([op], beneficiary)` from a relayer key after an `eth_call` of the same call passes, because a standard bundler's ERC-7562 rules cannot simulate the account's creation. Every later operation goes through the bundler as usual. The account must hold tROME before its first operation, since the EntryPoint takes the prefund from it. [`bundler/README.md`](../../bundler/README.md) describes the front. The gas of a first operation comes from the caller (verification 1,800,000 and pre-verification 200,000 in [`ostia.ts`](ostia.ts)); the bundler does not change it, because it is part of the signed hash.

### What it signs

- **An operation:** the 32-byte `userOpHash` (EntryPoint v0.9: the EIP-712 hash of the packed operation, domain `ERC4337`, version `1`) as the ML-DSA message with the empty context. The raw 3,309-byte signature is the whole `signature` field, with nothing in front of it. That is what the validator checks at `0x13` (public key, signature, message).
- **A message or typed data (`erc7739.ts`):** for `isValidSignatureWithSender`, built exactly as [`accounts/README.md`](../../accounts/README.md) ("ERC-1271 and ERC-7739") and `accounts/src/PqValidator.sol` compute it. `signPersonal` signs the PersonalSign digest and returns the bare 3,309-byte signature. `signTypedData` signs the TypedDataSign digest (implicit and explicit description) and returns `sig || APP_DOMAIN_SEPARATOR || contents || contentsDescription || uint16(length)` with the `hash` to pass to `isValidSignature`. `withValidator` adds the 20-byte validator prefix Nexus reads. The ML-DSA message is the 32-byte digest with the empty context, never the bare hash, with no EIP-191 prefix. The contents name is checked as the validator checks it, so a signature the validator would refuse is never made.

## What stays classical

The user's operations and messages are signed with ML-DSA-65 only. These are still ordinary secp256k1 (ECDSA) transactions, and none of them is the user's signature:

- the bundler front's relayer transaction for a first operation, and the bundler senders' own transactions that carry every later operation;
- whoever funds the account's address (the faucet, or any wallet) sends an ordinary transaction;
- a wallet account the person holds beside the post-quantum one.

## The files

| File | What it is |
|---|---|
| `signer.ts` | The key from a seed, `signUserOpHash`, `verifyUserOpHash` (the check the validator makes). |
| `phrase.ts` | The 24-word backup phrase and its checks. |
| `vault.ts`, `session.ts` | The encrypted copy in the browser, and the unlocked key in page memory. |
| `ostia.ts` | The deployment: chain, RPC, bundler, EntryPoint, factory, validator, gas. |
| `userop.ts` | The packed operation, `userOpHash`, init code, signature layout, and the account's `execute` call data (single and batch). |
| `chain.ts` | The reads: sender creator, computed address, nonce, code, estimate, gas price, balance and the EntryPoint deposit. It sends nothing. |
| `account.ts` | The address a key's account has, and the checked signature over an operation hash. |
| `operation.ts` | The unsigned operation of one or more calls, and what the account must hold (the EntryPoint's prefund). |
| `bundler.ts` | The bundler client (`eth_sendUserOperation`, the receipt, a bounded wait) with the bundler's errors in plain words: the -32504 throttle, no tROME for the fee (AA21), an earlier operation still pending (AA25), a refused signature (AA24), an account that could not be made, and the revert reason of a failed call. |
| `send.ts` | Reads, builds, checks the account can pay, signs, sends and waits. |
| `erc7739.ts` | The ERC-7739 digests and signatures. |
| `frame.ts` | The frame transaction of direct signing: the bytes, signature hash and transaction hash, the gas anchors, a key per level, the account address of a key, `unsignedSend` (proof, deploy on a first send, verify and sender frames, with the final fee and a zero signature, to show before signing) and `buildSend` (the same, signed). It reads the user account's deploy constants from `accounts/direct/template.json`: copy that file with it, at the same relative path. |
| `real-op.json` | A real operation that ran on TestNet, as the chain holds it (public data): the key check of the tests. |

## Tests

From the Snap's folder, with no network:

```sh
cd snap
npm ci
npm run typecheck
npm test            # runs ../shared/pq/*.test.ts and the Snap's own tests
```

`userop.test.ts` is the key check: it decodes the real operation in `real-op.json`, and shows the code gives the same `userOpHash` as the chain, packs it byte for byte as the chain does, rebuilds its `callData`, and agrees with viem's independent EIP-712 hash. `operation.test.ts`, `bundler.test.ts`, `send.test.ts`, `chain.test.ts` and `session.test.ts` run the builder, the bundler client, the send flow, the reads and the key session against fakes. `pq.test.ts` and `erc7739.test.ts` run the signer. `frame.test.ts` replays the frame crate's vector files (`guest/frames/vectors`) and the user account's vectors, reads a built send back with the explorer's frame reader (`explorer/server/frame-tx.ts`), and verifies its signature with the signing library.

## Pins

| What | Version | npm integrity (sha512) |
|---|---|---|
| `@noble/post-quantum` | 0.7.1 | `+P9981IiAnVh+rmcubozzVwrEy3XsN/tMhTnvsjV9VDaYpOnNCqWqKo2FLWxbu92YHfjGIlE5XnW175UK+ln+Q==` |
| `@scure/bip39` | 2.4.0 | `sha512-82dxFbZUYboyOf0AXiydsQrFQ5Q4h9mX+O2UkE91ROYmsc0BKMGZLwDmy96Jpa2+vrtoxomjUhy1RPIgH/r2nA==` |

`@noble/post-quantum` has no outside audit that Rome has checked. An outside security review of the signer is listed for MainNet.

## How the key and signature were checked

The tests pin a known answer for the public seed 0x00..0x1f and a fixed operation hash. The same seed and message were run through OpenSSL 4.1.0 (`genpkey -algorithm ML-DSA-65 -pkeyopt hexseed:...`, `pkeyutl -sign -rawin -pkeyopt deterministic:1`). The public key (1,952 bytes) and the deterministic signature (3,309 bytes) are byte for byte the same, and OpenSSL verifies the library's hedged signatures. The phrase is checked against the published BIP-39 vectors for 32 bytes of 0x00 and 0x7f. The envelope tests hold the worked digests of `accounts/README.md`, one more worked out with `cast`, and a TypeScript port of the validator's digest code. They do not run the Solidity validator itself.
