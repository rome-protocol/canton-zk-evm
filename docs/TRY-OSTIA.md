# Try Ostia

Ostia is the EVM that Canton assets flow through. It runs on Canton TestNet, and it settles on Canton and composes with Canton. Ordinary Ethereum tools work on it: wallets, Foundry, Hardhat, ethers, viem. What is different is what happens after a block is made: a zero-knowledge proof of the block is made, and the block's record, with the proof, is written to Canton. This guide connects an existing Foundry or Hardhat project to Ostia. Before you start, have Foundry or Hardhat installed, a contract (and, for Hardhat, a deploy script), and a key to sign with. The guide shows how to fund that key from the faucet, deploy, verify, and see where your transaction becomes final on Canton.

Ostia is a TestNet. Its coin, tROME, has no value, and the chain can be reset. It ran on Canton DevNet from 22 October to 21 November 2026; the sections below that name DevNet describe that period.

Today Rome runs the prover, the bundler's relay of a first operation and the only confirming participant; Rome's participant holds the Canton Coin custody and the twin admin; the code and the ZisK prover (alpha) are unaudited; test networks only. What the proof covers, and what it does not: [the trust model](https://docs.rome.builders/canton-zk-evm/trust-model).

## The network

| Setting | Value |
|---|---|
| Network name | Ostia TestNet |
| Chain ID | `770101` |
| Currency | tROME (18 decimals) |
| RPC URL | `https://ostia.testnet.romeprotocol.xyz/rpc` |
| Explorer | `https://ostia.testnet.romeprotocol.xyz` |
| Explorer API (Etherscan-compatible) | `https://ostia.testnet.romeprotocol.xyz/api` |

In MetaMask or another wallet, add a custom network with these values. The gas price is about 100 gwei (a tip below that is refused), and a block holds up to 60,000,000 gas (30,000,000 until 27 October 2026).

## Get tROME

Open `https://ostia.testnet.romeprotocol.xyz/faucet`, connect your wallet and sign the message the faucet gives you. The faucet gives 1 tROME to an address once, and 5 tROME to a Quantum Safe account once it is made (its first send makes it), a claim the account signs with its own key on the Swap's Quantum Safe page, `https://swap.ostia.testnet.romeprotocol.xyz/quantum-safe`, with the other limits the same; the faucet page shows its limits. Requests go through the faucet page or the Swap's Quantum Safe page, which ask for a human check; a plain request to the API from a terminal is refused.

The payout is sent in the next block, so it arrives when that block is final (see below). One tROME pays for hundreds of ordinary transactions at today's gas price.

## Deploy with Foundry

```sh
export RPC=https://ostia.testnet.romeprotocol.xyz/rpc
forge create src/Counter.sol:Counter --rpc-url $RPC --private-key $PRIVATE_KEY --evm-version london --broadcast
```

What has run on Ostia so far: the kit in `load/mixed/` (solc 0.8.17, built for `london`), Uniswap V2 (solc 0.5.16 and 0.6.6, `istanbul`) and TACEO's Merces contracts (solc 0.8.37, `osaka`; their deposit and transfer transactions go through and the on-chain verifier accepts the proofs, but no MPC network runs, so nothing settles privately). DevNet ran Osaka from 12:00 UTC on 28 October 2026 (its genesis sets `osakaTime` to 1793188800). Rome checked it at 12:01 and 12:03 UTC: a transaction of more than 2^24 gas was refused, and a contract that uses `CLZ` and `P256VERIFY` was deployed in block 23389 and was final on Canton. Any target up to `osaka` is accepted, and `london` is still a safe choice. One notice: the BN254 precompiles at `0x06`, `0x07` and `0x08` (curve addition, multiplication and pairing, which many on-chain proof verifiers use) still answer, and will be disabled in a future upgrade. Do not build new contracts on them. A new local chain started from `network/genesis.json` runs Osaka from its first block.

Verify the source on the explorer. It speaks the Etherscan API, so `forge verify-contract` works with the Etherscan verifier and any API key text:

```sh
forge verify-contract <address> src/Counter.sol:Counter \
  --chain-id 770101 \
  --evm-version london \
  --verifier etherscan \
  --verifier-url https://ostia.testnet.romeprotocol.xyz/api \
  --etherscan-api-key any \
  --watch
```

Use the same compiler version, optimizer settings, EVM version and constructor arguments as in the deploy (settings in `foundry.toml` are shared by both). The explorer takes about 30 verifications an hour from one client. If it says so, wait and send the request again.

A large multi-file contract can be refused with HTTP 413. For Merces, the explorer's front proxy refused forge's url-encoded request (about 450 KB) and accepted the same input as JSON (about 265 KB). The kit's `load/mixed/scripts/verify-large.mjs` sends the compiler input and the contract's details to `POST /api/verify` as JSON. The front proxy takes about 300 KB a request, so a JSON input above that is still refused; the explorer itself takes a source of up to 500 KiB.

## Deploy with Hardhat

```js
// hardhat.config.js
module.exports = {
  solidity: { version: "0.8.17", settings: { evmVersion: "london" } },
  networks: {
    ostia: {
      url: "https://ostia.testnet.romeprotocol.xyz/rpc",
      chainId: 770101,
      accounts: [process.env.PRIVATE_KEY],
      timeout: 120000,
    },
  },
};
```

```sh
npx hardhat run scripts/deploy.js --network ostia
```

A receipt only comes back once the block is final (next section), so a deploy waits for it by polling. Hardhat's `timeout` above applies to each single request, not to that wait.

## Where a transaction becomes final

1. You send a transaction to the RPC. If the RPC accepts it, it enters the transaction pool. The builder chooses transactions for the blocks it makes next, so acceptance does not guarantee a place in the very next block.
2. The block is made. On 24 and 25 October a block was made about every 17 seconds at the median while there were transactions (23 seconds at the 95th percentile, over the 24 hours to 2026-10-25 11:54 UTC; full blocks took 20 to 23 seconds), with one block in flight. From 26 to 28 October DevNet ran three blocks in flight on two GPU provers: under a burst at the 60,000,000 gas cap (27 October) a full block was cut about every 14 seconds, its proof took 18 to 22 seconds, and a burst of 9,000 plain transfers reached its last final block 79 seconds after the first send. From 19:27 UTC on 28 October DevNet ran two blocks in flight on one GPU prover; on 29 October at 11:00 UTC, with a light load, proving and committing one block took 12.3 seconds at the median and 14.8 seconds at the 95th percentile (the last 1,286 blocks). A block takes as many transactions as fit under the gas cap of 60,000,000, counting the gas they use, and under a cap on their raw bytes (393,216 on DevNet; 30,000,000 gas and 196,608 bytes until 27 October). DevNet also ran the builder's pre-check, which cut a block short when its predicted proof time is over the budget, so a block could hold fewer transactions than these two caps allow. When no transaction waits, the builder makes an empty block once every five minutes (its heartbeat is 300 seconds), so the newest final block on a healthy chain can be a few minutes old. If a transaction the RPC accepted stays pending, check the status strip on the explorer's home page (or `/api/health`).
3. A zero-knowledge proof of the block is made. Since block 138,534 it is a Blake3 STARK, which Canton's confirmers check; a PLONK proof is refused from that block. Before it, the proof was a 1,344-byte PLONK proof. In the one-hour mixed load of 2026-10-24 on DevNet (PLONK), the median proof time was 9.03 seconds across 223 blocks of 11 to 100 transactions.
4. The block's record, with its proof, is written to Canton TestNet. That write is what makes the block final. In the same run, a block was final about 9 to 12 seconds after it was made (about 9 seconds for a small block, about 11 seconds, at most 13, with 70 transactions in a block).

The public RPC only shows final blocks. A transaction you have just sent does not show up in `eth_getTransactionReceipt` until its block is final, so a receipt takes roughly 10 to 30 seconds to appear. Tools that wait for a receipt just wait a little longer than on other chains.

On the explorer, open your transaction (`/tx/<hash>`) and then its block (`/block/<number>`). The block page shows the Canton update that holds the block's record, the time Canton recorded it, and the proof. For a STARK block the record holds the proof's SHA-256, and the explorer fetches the proof by that hash. The Verify button checks the proof in your browser, with no server involved. The same data is in the API, for example `GET /api/blocks/<number>` and `GET /api/canton/updates/<update id>`.

## Move tokens with the Bridge

Tokens move between Ostia and Canton, and between Ostia and other chains, on the Bridge site, https://bridge.ostia.testnet.romeprotocol.xyz. It is not part of this repository. The explorer links to it, and `/bridge` on the explorer sends a visitor there.

## Quantum safety

Ostia has post-quantum signatures built in. The ML-DSA precompiles have been live since 13:42:00 UTC on 7 December 2026: ML-DSA-44 at `0x12` (39,168 gas plus 42 for each 32-byte word of the message) and ML-DSA-65 at `0x13` (65,720 gas plus 42 for each word), in the EIP-8355 layout (public key, then signature, then message; the answer is one 32-byte word, 1 for a valid signature). The chain's proof covers them, under a new program key. A contract can call them like any precompile.

**A quantum account on the Swap.** Open `https://swap.ostia.testnet.romeprotocol.xyz`, go to the Quantum Safe page and make an ML-DSA key. The page shows 24 words once: they are the key, so write them down. It then shows the address of your account, an ERC-4337 account that only that key can move or change. The account pays its own gas in tROME and has no paymaster, so send tROME from the faucet to its address first, then swap from it. You sign no ECDSA message or transaction from the account.

**The bundler.** Operations go to `https://ostia.testnet.romeprotocol.xyz/bundler`. It takes the v0.7 and later shape and the v0.6 shape. The first operation of a new account creates the account, and Rome relays that one; later operations go through the bundler as usual.

| What | Address on Ostia |
|---|---|
| EntryPoint v0.9.0 | `0x3727f1a34a72c573f3420713197e5df5e2cf19d2` |
| `PqAccountFactory` | `0xb7773d6f5bef02e3bf84c5e406f6561368c0558d` |
| `PqValidator` | `0x650732b07cdb78ecb0fc10c9040a0dd594a6f15b` |

**For a dapp of your own.** [`shared/pq/`](../shared/pq/README.md) is the open-source signer, operation builder and bundler client (TypeScript, no npm package: copy the files). [`snap/`](../snap/README.md) is a MetaMask Snap that keeps such an account inside regular MetaMask: version 0.3.0 asks only for open permissions, so regular MetaMask installs it from npm (`npm:ostia-pq-snap`, range `^0.3.0`) with no allowlisting; 0.4.0 adds `endowment:rpc` for the Swap page's origin, and regular MetaMask installs it once MetaMask allowlists it; and its home page takes a person through a key, the account and a send.

**A post-quantum claim issuer.** It is live for ERC-3643 tokens: it takes the KYC provider's ML-DSA-65 signature once and records the claim, and a transfer then only reads storage ([`rwa/`](../rwa/README.md)).

The explanations are on the docs site: <https://docs.rome.builders/canton-zk-evm/quantum-safety>, and for the Canton assets, <https://docs.rome.builders/canton-zk-evm/move-canton-assets> and <https://docs.rome.builders/canton-zk-evm/issue-canton-assets>. Coming: checkpoints, and the explorer's Quantum Safe page and signature view.

## Deposit by memo

With Daml package 0.6.0 and the custody worker's intake switched on (`apps/custody`, off by default), a deposit is one Send from any Canton wallet that can send a token-standard transfer with a memo. Send the token to the gateway's party and put one EVM address, `0x` and 40 hex digits, in the memo (the standard reason). A mixed-case address must pass the EIP-55 checksum. Where a route is set up, the memo may instead be one route text `r1:<network>:<0x address>:<most fee>:<nonce>`.

The worker accepts the transfer for a registered token whose amount is at least that token's minimum. It makes a receipt that names the address; the deposit id is the one the Bridge page's Claim list shows, and `Gateway.claim` takes it. Anything else, such as no memo, a memo it cannot read, a token that is not registered or an amount below the minimum, is left pending: the token stays yours and you take the transfer back in your wallet. `demo/asset.py send-memo` and `demo/cc.py send-memo` make such a Send for any registered token and for Canton Coin; see [demo/README.md](../demo/README.md).

## Canton tokens on DevNet

The gateway's legs went live on DevNet. wTKB, at `0x294d3049874526910a69f6b61da14d10a8b1b3af`, was the wrapped form of TKB, a Canton test token, and it is an ordinary ERC-20 with 10 decimals; on TestNet the explorer marks it as left over from DevNet and not backed. The first deposits, payments and withdrawals (25 October 2026, blocks 780, 783 and 784, and again 1465, 1471 and 1473) were made by Rome with test parties it runs. On DevNet, Canton Coin and the Ostia tokens moved on the Bridge page; on TestNet the [Bridge](#move-tokens-with-the-bridge) moves Canton Coin. Open `https://ostia.testnet.romeprotocol.xyz/legs` to see every leg, or `GET /api/legs`. On DevNet, Rome cycled a deposit, a payment and a withdrawal every 10 minutes with its own test parties, so the block numbers above are only the first runs. On 27 October 2026 (15:55 UTC) an OTC app (`apps/otc`) swapped TKB for an ERC-20, TKA at `0xf4b69022b3e6501101600743f17fbe0659dd1af8`. The buyer's payment and the seller's TKB settled together in block 16816, in one Canton update, and the buyer claimed the wrapped TKB in block 16823.

## Canton twins and Canton Coin on DevNet

Since 29 October 2026 an ERC-20 on Ostia can stand on Canton as a twin, and Canton Coin can move onto Ostia and back. The twins went live in commit 4b4f63c, deployed at 10:33 UTC that day, under Daml package 0.5.0. DevNet ran commit 734b316 from 16 November 2026 (c350f87 from 8 November), with the same twin flows, the twin acceptance below and the Bridge page.

How these flows work (`demo/twin.py` and `demo/cc.py` show the Canton steps one by one):

- **Lock an ERC-20 for a Canton party.** You pay the ERC-20 into the vault, and the Canton party you named (on TestNet every Ostia party is on Rome's one participant, see below) holds the same amount of its twin, a CIP-0056 token with the instrument id `erc20:<token address>`. The twin follows the CIP-0056 standard, but a party can hold it only where its participant has vetted the twin package: today that is Rome's participant, so a Canton wallet on another validator cannot hold it yet. After each lock and redeem the twin's supply equals what the vault holds, and the explorer's token page compares the two.
- **Redeem it.** The holder of the twin signs a redeem request on Canton, `Vault.release` pays the ERC-20 to the EVM address in the request, and the twin is burnt.
- **Bring Canton Coin into Ostia and back.** A party deposits Canton Coin through the gateway and the recipient claims wCC (its symbol on Ostia is CC), the wrapped Canton Coin. Burning wCC through the gateway pays the Canton Coin back to the party.

The addresses:

| What | Address on Ostia |
|---|---|
| Vault | `0x69f13a94f986021f1a7650eb611bf9b717aa495a` (block 28208) |
| TKA, the ERC-20 that has a twin | `0xf4b69022b3e6501101600743f17fbe0659dd1af8` (18 decimals) |
| WtROME, wrapped tROME, the second twin | `0xc221fc4af51caa9d198e70e3cb3b8f3d9d2adc64` (18 decimals) |
| CC, wrapped Canton Coin on TestNet | `0x3a684295a13f3da05659e490c8d73acc8b0be6d0` (10 decimals) |

The twin registry service answers at `https://ostia.testnet.romeprotocol.xyz/twin-registry/`. It holds no key and writes nothing to Canton. These paths are public:

```sh
R=https://ostia.testnet.romeprotocol.xyz/twin-registry
curl $R/healthz                                  # ok, the twins, the vaults
curl $R/registry/metadata/v1/instruments         # the twins, each with its total supply
curl $R/registry/metadata/v1/instruments/erc20:f4b69022b3e6501101600743f17fbe0659dd1af8
curl $R/twin/v1/twins                            # token, instrument id, rules contract, vaults
```

`/registry/...` is the token standard's registry API (metadata, and the transfer and allocation factories with their choice contexts), so a wallet can send twins. `POST /twin/v1/lock-parts` takes `{"receiver": <Canton party id>, "ref": <text>}` before a lock and answers with the lock id and the registered vaults. The party id is a name, `::`, then `1220` and 64 lowercase hex digits. The answer also carries the contract id of the receiver's acceptance (`acceptance`), and the receiver must have accepted twins once; see the acceptance below. For example:

```sh
RECEIVER=alice::1220abababababababababababababababababababababababababababababababab
curl -X POST -H 'content-type: application/json' $R/twin/v1/lock-parts \
  -d "{\"receiver\":\"$RECEIVER\",\"ref\":\"my-first-lock\"}"
# {"lockId": "2317463a...01fd", "receiver": "alice::1220ab...", "ref": "my-first-lock", "acceptance": "00ab...", "vaults": ["69f13a94f986021f1a7650eb611bf9b717aa495a"]}
printf 'lock,%s,%s' "$RECEIVER" my-first-lock | shasum -a 256   # the same lockId
```

Check the id yourself, as the last line does (it is the SHA-256, in lowercase hex, of `lock,<receiver>,<ref>`), and take the vault from a source you trust, because the service is only a hint to the payer. The chain record, which names the registered vaults, is a Canton contract that only Rome's parties can read, so today there is no source outside Rome for which vault is registered: the table above and `curl $R/healthz` (under `vaults`) are both Rome's. What anyone can check is that the vault at that address is the reviewed build: `cast keccak $(cast code 0x69f13a94f986021f1a7650eb611bf9b717aa495a --rpc-url $RPC)` must equal `cast keccak 0x$(cat gateway/Vault.bin-runtime)`, which is `0x2fbcf33083dd26a360690a0d8d24cd333997b3c7000d950aa5e564e01460d4da` (the vault has no owner, no key and no upgrade).

What ran on 29 October 2026 (the blocks and Canton updates are in [DESIGN.md](DESIGN.md)):

- A lock of 5 TKA for a Canton party went into block 28389, and the party held 5 twin. 2 twin were sent to a second party on Canton. A redeem of those 2 went into block 28392. The twin's supply and the vault's balance were both 3 afterwards.
- A lock of a token with no twin was refused before anything was sent, and a payment into the vault with no announced parts was left out of block 28395.
- 5 Canton Coin went in through block 28473, so that the party held 15, the gateway held 5 and the wCC supply was 5 (DevNet's wCC, `0x4db3dea7c13116961fd3e438542ccfcca61a7547`). The withdrawal in block 28474 put all three back: 20, 0 and 0. DevNet charged no fee on these transfers.

A lock is for a Canton party on Rome's participant, which has vetted the twin package; on TestNet every Ostia party is on that one participant. Canton Coin goes to any Canton party.

The acceptance keeps a lock from stranding a payer. It has been in the twin package since 0.2.0 (on DevNet from 8 November 2026). A party signs a `TwinAcceptance` once (a contract of the twin package 0.2.0, `apps/twin`), and the service refuses to announce a lock for a party without one (409). The builder reads the receiver's acceptance itself, and a lock for a party without one, even if it is paid, is left out of the block before it is proven, so the ERC-20 stays with the payer. A participant that hosts twin receivers vets twin 0.1.0 and 0.2.0, because the chain mints twin 0.1.0 and the acceptance is in 0.2.0. On TestNet the twin registry service's `/healthz` shows `acceptances` 0 (checked on 4 December 2026), and there is no accounts service, so the Bridge page does not open accounts that sign acceptances. On DevNet an account opened on the Bridge page signed its acceptance as part of opening.

Redeeming, and every Canton Coin step, needs a signature of a Canton party as well. On DevNet the Bridge signed it with the account's own key. [DESIGN.md](DESIGN.md#ostia-on-devnet) lists the other known limits of the twins.

`demo/twin.py` shows each step of the twins (`deploy-vault`, `rules`, `lock`, `send`, `redeem`, `balances`), and `demo/cc.py` shows each step of Canton Coin (`register`, `fund`, `deposit`, `withdraw`, `balances`). Both print one JSON object per command and are described in [demo/README.md](../demo/README.md).

## Limits to know about

- The RPC allows about 300 calls a minute from one client. A batch counts every call in it, and a batch is at most 20 calls.
- The RPC is HTTP only: there is no WebSocket, and no `eth_newFilter` or `eth_subscribe`. To follow events, poll `eth_getLogs` (in ethers v6, create the provider with `{ polling: true }`).
- The nonce of a transaction must follow the account's last one with no gap, or the RPC refuses it.
- `maxFeePerGas` must cover the block's base fee (a few wei at the moment) plus the tip, and a tip below about 100 gwei is refused. Wallets and tools that read the gas price do this on their own.
- The explorer's REST API allows 20 requests a second with bursts of 60, and the Etherscan-compatible API 10 a second and 600 a minute.

## Something bigger to try

The `load/mixed/` folder in this repository deploys a set of contracts (ERC-20, ERC-721, ERC-1155, an ERC-3643 permissioned token, Uniswap V2, a RedStone price consumer, and TACEO's Merces contracts, with client-side proofs only; nothing settles) and drives an hour of mixed traffic through them. Its README has the commands and `load/mixed/RESULTS-2026-10-24.md` has what one run measured.
