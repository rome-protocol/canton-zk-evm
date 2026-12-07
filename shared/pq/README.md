# The post-quantum signer

The key a person signs account operations with while MetaMask cannot hold one. It is the signing code for Ostia's post-quantum accounts ([`accounts/`](../../accounts)), and the Snap in [`../../snap`](../../snap) reuses it. A builder can import it to sign a user operation.

- **Key:** ML-DSA-65 (FIPS 204) from its own 32-byte seed (`signer.ts`). The seed is random. It is never derived from a wallet signature.
- **Backup phrase:** the seed as 24 words of the standard English list, the seed itself with no stretching (`phrase.ts`). It is not a wallet phrase.
- **Kept in the browser:** only AES-GCM ciphertext of the seed, under a key made from the passphrase with PBKDF2-SHA-256 (600,000 rounds), by WebCrypto (`vault.ts`). The public key sits beside it and is bound into the ciphertext. Nothing else is stored.
- **Unlocked key:** in page memory only (`session.ts`), overwritten on lock.
- **What it signs:** the 32-byte `userOpHash`, as the ML-DSA message with the empty context. It returns the raw 3,309-byte signature. That is what the validator checks at `0x13` (public key, signature, message), and it is the whole `signature` field of the operation.
- **ERC-7739 envelope (`erc7739.ts`):** for `isValidSignatureWithSender`, built exactly as [`accounts/README.md`](../../accounts/README.md) ("ERC-1271 and ERC-7739") and `accounts/src/PqValidator.sol` compute it. `signPersonal` signs the PersonalSign digest and returns the bare 3,309-byte signature. `signTypedData` signs the TypedDataSign digest (implicit and explicit description) and returns `sig || APP_DOMAIN_SEPARATOR || contents || contentsDescription || uint16(length)` with the `hash` to pass to `isValidSignature`. `withValidator` adds the 20-byte validator prefix Nexus reads. The ML-DSA message is the 32-byte digest with the empty context, never the bare hash, with no EIP-191 prefix. The contents name is checked as the validator checks it, so a signature the validator would refuse is never made.

## Use it

```ts
import { keyFromSeed, newSeed, signUserOpHash, toHex } from "./signer.ts";
import { seedToPhrase } from "./phrase.ts";

const seed = newSeed();                         // 32 random bytes
const words = seedToPhrase(seed);               // the 24 backup words: the key itself, keep them private
const key = keyFromSeed(seed);                  // key.publicKey is 1,952 bytes
const userOpHash = "0x...";                     // EntryPoint.getUserOpHash(op), read from the chain
const signature = signUserOpHash(key.signingKey, userOpHash); // 3,309 bytes: the operation's whole `signature` field
op.signature = toHex(signature);
```

The signer's tests run from the Snap's folder: `cd ../../snap && npm ci && npm test`. The libraries it needs (`@noble/post-quantum`, `@scure/bip39` and `viem`) are pinned in [`snap/package.json`](../../snap/package.json).

## Pins

| What | Version | npm integrity (sha512) |
|---|---|---|
| `@noble/post-quantum` | 0.7.1 | `+P9981IiAnVh+rmcubozzVwrEy3XsN/tMhTnvsjV9VDaYpOnNCqWqKo2FLWxbu92YHfjGIlE5XnW175UK+ln+Q==` |
| `@scure/bip39` | 2.4.0 | `sha512-82dxFbZUYboyOf0AXiydsQrFQ5Q4h9mX+O2UkE91ROYmsc0BKMGZLwDmy96Jpa2+vrtoxomjUhy1RPIgH/r2nA==` |

`@noble/post-quantum` has no outside audit that Rome has checked. An outside security review of the signer is listed for MainNet.

## How the key and signature were checked

The tests pin a known answer for the public seed 0x00..0x1f and a fixed operation hash. The same seed and message were run through OpenSSL 4.1.0 (`genpkey -algorithm ML-DSA-65 -pkeyopt hexseed:...`, `pkeyutl -sign -rawin -pkeyopt deterministic:1`). The public key (1,952 bytes) and the deterministic signature (3,309 bytes) are byte for byte the same, and OpenSSL verifies the library's hedged signatures. The phrase is checked against the published BIP-39 vectors for 32 bytes of 0x00 and 0x7f. The envelope tests hold the README's worked digests and one more worked out with `cast`, and a TypeScript port of the validator's digest code. They do not run the Solidity validator itself.
