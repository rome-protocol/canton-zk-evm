# rwa

Contracts for an issuer's ERC-3643 asset that is locked on Canton and issued on EVM chains. Apache-2.0.

| Contract | What it does |
|---|---|
| `IssuerGate` | The issuer gate on Ostia. It claims a Canton deposit at the gateway, keeps the wrapped token as backing, mints the issuer's token to the holder the deposit's label names, burns it on a redemption, and sends it to and receives it from other chains. |
| `RemoteGate` | The gate on another chain. It mints the issuer's token on a message from the issuer gate and burns it to send back. |
| `BackingFeed` | An AggregatorV3-compatible feed: the sum of the net inflow of the channels the issuer lists. |
| `ReserveCapModule` | A compliance module that refuses any mint above the feed. |
| `OstiaMessageGateway` | An ERC-7786 gateway over the chain's bridge messages. It sends a message to the peer gateway on another chain and, when the message is claimed there, calls the recipient. It moves no tokens and takes no value. Its only setting is a table of chains (id, network id on the bridge, peer gateway, force-update flag) whose rows can be added and never changed or removed. |

A holder's send out on either gate asks the token's compliance first (as a redemption does), so a lockup or the deny list holds on every exit; the issuer exempts the gates as receivers on the receiver rules. A remote gate sends back over a route only what came in over it. A route replaced or closed still receives what is in flight from its former peer until the owner ends it (`endInbound`). Messages go through an ERC-7786 gateway that each route names; a route's peer is the recipient's ERC-7930 address on the other chain (`InteropAddress`). Every route, party and feed is a setting of the issuer.

The per-route verification pre-check is a proxy: it reads only this chain's identity registry, the destination chain's registry decides, and a message to a wallet not approved there waits until that wallet is approved.

## Tests

The tests deploy a real T-REX 4.1.3 suite on ONCHAINID 2.2.1, and the message gateway is tested between two real bridges, the published, unchanged compiled bridge contracts that Ostia runs, v12.2.3 (AGPL-3.0, read as artifacts from `lib/agglayer-contracts/compiled-contracts`). These are test dependencies, never imported by a file under `src/` (`check-licence.sh` fails if one is), and pinned by commit in `PINS`.

```
rwa/deps.sh                # clone the pinned test dependencies into rwa/lib
cd rwa && forge build && forge test
```

Run `forge build` first. A test selected with `--match-contract` deploys T-REX from the artifacts that `forge build` wrote.
