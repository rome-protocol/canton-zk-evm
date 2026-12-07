# rwa

Contracts for an issuer's ERC-3643 asset that is locked on Canton and issued on EVM chains. Apache-2.0.

| Contract | What it does |
|---|---|
| `IssuerGate` | The issuer gate on Ostia. It claims a Canton deposit at the gateway, keeps the wrapped token as backing, mints the issuer's token to the holder the deposit's label names, burns it on a redemption, and sends it to and receives it from other chains. |
| `RemoteGate` | The gate on another chain. It mints the issuer's token on a message from the issuer gate and burns it to send back. |
| `BackingFeed` | An AggregatorV3-compatible feed: the sum of the net inflow of the channels the issuer lists. |
| `ReserveCapModule` | A compliance module that refuses any mint above the feed. |
| `PqClaimIssuer` | A claim issuer for ERC-3643 tokens whose KYC provider signs with ML-DSA-65. See below. |
| `OstiaMessageGateway` | An ERC-7786 gateway over the chain's bridge messages. It sends a message to the peer gateway on another chain and, when the message is claimed there, calls the recipient. It moves no tokens and takes no value. Its only setting is a table of chains (id, network id on the bridge, peer gateway, force-update flag) whose rows can be added and never changed or removed. |

A holder's send out on either gate asks the token's compliance first (as a redemption does), so a lockup or the deny list holds on every exit; the issuer exempts the gates as receivers on the receiver rules. A remote gate sends back over a route only what came in over it. A route replaced or closed still receives what is in flight from its former peer until the owner ends it (`endInbound`). Messages go through an ERC-7786 gateway that each route names; a route's peer is the recipient's ERC-7930 address on the other chain (`InteropAddress`). Every route, party and feed is a setting of the issuer.

The per-route verification pre-check is a proxy: it reads only this chain's identity registry, the destination chain's registry decides, and a message to a wallet not approved there waits until that wallet is approved.

## The post-quantum claim issuer

The post-quantum claim issuer is live on Ostia TestNet, where the ML-DSA-65 precompile has been live since 13:42:00 UTC on 7 December 2026. `PqClaimIssuer` answers ONCHAINID's `isClaimValid(address,uint256,bytes,bytes)` (selector `0xc0969a6e`), so T-REX and ONCHAINID work with it unmodified. It declares its own interface (`src/interfaces/IPqClaimIssuer.sol`) and imports no GPL file. It needs the ML-DSA-65 precompile at `0x13` (EIP-8355 layout, as on Ostia); the constructor reverts where the precompile does not pass a known-answer check.

- **`attest(identity, topic, data, keyId, signature)`.** Anyone submits the provider's 3,309-byte signature. The issuer builds the claim message, checks it once through `0x13` and records it. A check passes only if the call succeeds, returns exactly 32 bytes and the word is 1.
- **The claim.** `Identity.addClaim(topic, 3, issuer, abi.encode(keyId), data, uri)`: scheme 3, and a signature field of 32 bytes, the key id. `isClaimValid` then only reads storage; a transfer makes no ML-DSA call.
- **Claim message** (224 bytes, seven words): `keccak256("Rome PQ claim v1")`, chain id, issuer, identity, topic, `keccak256(data)`, key id. `attestationId = keccak256(message)`; a key id is the `keccak256` of the key's 1,952 bytes. `data` should carry an issue serial and date, for example `abi.encode(serial, issuedAt, payload)`, so a revoked claim can be issued again as a new one.
- **Keys.** There is no owner. `manage(action, argument, signer, nonce, deadline, newKey, signature)` takes an ML-DSA-65 signature of a management key over the admin message (256 bytes, eight words, tag `keccak256("Rome PQ claim admin v1")`): 1 add a claim key, 2 revoke a claim key, 3 revoke an attestation, 4 add a management key, 5 remove a management key. One management key may do any action; the last cannot be removed; the nonce is one counter and strictly in sequence; revoked and removed keys and revoked attestations are never unset. Keys are stored once as contract code.
- **Marker.** `pqClaimVersion()` returns the claim tag, so a console can tell this issuer from a plain one.
- **Signer tool and vectors.** `guest/mldsa/src/bin/pq-claim-signer.rs` builds both messages, signs them and prints the call inputs and the claim form (see `guest/mldsa/README.md`). `guest/mldsa/vectors/claims.json` holds signed vectors it made from fixed public seeds.
- **Deploy.** `script/DeployPqClaimIssuer.s.sol` (`PQ_MANAGEMENT_KEYS`, a comma-separated list of public keys).

The Foundry tests use a double of `0x13`, because forge has no ML-DSA precompile: `vm.mockCall` answers only the exact inputs of `guest/mldsa/vectors/mldsa.json` and `claims.json`; any other input gets success and no data, which is the missing-precompile case. The double can only repeat those files, and CI makes both again from the signer and fails on any difference. `src/PqKnownAnswer.sol` is made from entries 25 and 32 of `mldsa.json` by `gen-known-answer.py`.

## Tests

The tests deploy a real T-REX 4.1.3 suite on ONCHAINID 2.2.1, and the message gateway is tested between two real bridges, the published, unchanged compiled bridge contracts that Ostia runs, v12.2.3 (AGPL-3.0, read as artifacts from `lib/agglayer-contracts/compiled-contracts`). These are test dependencies, never imported by a file under `src/` (`check-licence.sh` fails if one is), and pinned by commit in `PINS`.

```
rwa/deps.sh                # clone the pinned test dependencies into rwa/lib
cd rwa && forge build && forge test
```

Run `forge build` first. A test selected with `--match-contract` deploys T-REX from the artifacts that `forge build` wrote.
