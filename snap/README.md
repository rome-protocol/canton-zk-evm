# Ostia PQ Snap

A MetaMask account-management (keyring) Snap for Ostia TestNet (chain 770101). It keeps one ERC-4337 account for each seed. **Every signature is ML-DSA-65.** The user signs no ECDSA message and sends no ECDSA transaction from this account.

Ostia is the EVM chain that Canton assets flow through. This Snap gives a person a post-quantum account on it. [docs.rome.builders](https://docs.rome.builders/canton-zk-evm/quantum-safety) explains the account, the precompile and what stays classical.

## A developer demo for MetaMask Flask, and why

This Snap is a **developer demo that runs only in MetaMask Flask**, pinned to Flask 13.58.0-flask.0. It is not the way a person is meant to hold a post-quantum account on Ostia. It is published as source so that a builder can read it, build it and learn from it. Two things stop it from being more:

- **Regular MetaMask cannot install it.** In the regular extension, a Snap can manage accounts only if MetaMask has allowlisted it. In November 2026 MetaMask closed that door: it stopped accepting allowlisting requests for custom EVM account Snaps, and paused submissions of new Snaps from outside developers from 30 November 2026 ([Flask and regular MetaMask](#flask-and-regular-metamask)).
- **MetaMask removed ERC-4337 sends from its newer builds.** It removed its `UserOperationController` (and with it the `eth_prepareUserOperation` and `eth_signUserOperation` calls this Snap answers) in v13.59.0, in November 2026. On Flask 13.59 and later you can create and import the account, but a send fails ([Which Flask](#which-flask)).

**The main user path** is the post-quantum account built into Ostia's own apps, the Swap first. It uses the same signer as this Snap ([`../shared/pq`](../shared/pq)), the same 24-word phrase and the same account address, and it needs no MetaMask support at all. [`../shared/pq/README.md`](../shared/pq/README.md) shows how a dapp of your own does the same.

There is no npm package: Rome has no npm organisation. The manifest's `npm` location is the format MetaMask requires; you install the Snap from `local:http://localhost:8080` as the steps below show.

## What is proven and what is not

- **Proven.** The Snap's code runs in MetaMask's Snap sandbox (`npm run test:snap`). The operation hash it signs equals the hash the EntryPoint gives, for a real operation that ran on TestNet ([`../shared/pq/real-op.json`](../shared/pq/real-op.json)). The 24-word backup phrase gives the same key and the same account as the signer in `../shared/pq`.
- **Not proven yet.** The Snap has not been run end to end inside a real MetaMask Flask: create an account, fund it, send from the Swap. **A send from the Snap is refused by Ostia's bundler today:** Flask 13.58 names the v0.6 EntryPoint address in `eth_sendUserOperation`, and the bundler serves the v0.9 EntryPoint only (see "The bundler front must" below).

## Run it locally (MetaMask Flask)

1. Install **MetaMask Flask 13.58.0-flask.0** and no later build. Download `metamask-chrome-13.58.0-flask.0.zip` (or the Firefox build) from the [v13.58.0 release](https://github.com/MetaMask/metamask-extension/releases/tag/v13.58.0), unzip it and load it unpacked (`chrome://extensions`, Developer mode, Load unpacked). Use a browser profile of its own, or turn off regular MetaMask. A build loaded unpacked does not update itself. Do not put accounts that hold funds in it.
2. You need Node 22.18 or newer. In this folder:

   ```sh
   npm ci
   npm run build        # bundles the Snap and writes its shasum into snap.manifest.json
   npm run serve        # the Snap at http://localhost:8080  (leave it running)
   npm run site         # the companion page at http://localhost:8000  (another terminal)
   ```

   `npm run dev` runs the three in one terminal.
3. Open <http://localhost:8000> in the Flask profile.
   - **Install the Snap** (`local:http://localhost:8080`) and approve its permissions (manage accounts, network access, dialogs, state).
   - **Add Ostia TestNet to MetaMask** (chain 770101, RPC `https://ostia.testnet.romeprotocol.xyz/rpc`).
   - **Create an account.** MetaMask shows 24 words once. Write them down, then approve. Or **Import from 24 words**, typed in MetaMask's own window.
   - The page shows the account's address and its tROME balance.
4. **Fund the account first.** It pays its own gas in tROME and has no paymaster. Send tROME to its address from the faucet at <https://ostia.testnet.romeprotocol.xyz>. Until it holds tROME its first operation cannot pay for itself, and the bundler refuses it.
5. **Use it on the Swap.** In Flask 13.58.0-flask.0 choose the account, open the Swap, connect and send as usual. Each send is one UserOperation: MetaMask asks the Snap to prepare it, the Snap signs it with ML-DSA-65, and MetaMask sends it to the bundler. **Today the bundler refuses that send**, because MetaMask names the v0.6 EntryPoint address and the bundler serves v0.9 only (see "The bundler front must" below). **This step also fails on Flask 13.59 or later.**

Run `npm run build` again after any change under `src/`. The Snap at port 8080 is the built bundle.

## What it does

| MetaMask asks | The Snap answers |
|---|---|
| `keyring_createAccount` `{ options: { mode: "create" \| "import" } }` | A new seed (24 words shown once) or the phrase typed in the Snap's dialog. The address is `PqAccountFactory.computeAddress(EntryPoint.senderCreator(), publicKey)`, read from the chain. |
| `eth_prepareUserOperation` `[{ to, value, data }]` | `callData` is the account's `execute(bytes32 0, to ‖ value ‖ data)`. `nonce` is `EntryPoint.getNonce(account, 0)`. `initCode` is `factory ‖ createAccount(publicKey)` while the account has no code, and `0x` after. The gas fields are call 200,000, verification 600,000 and pre-verification 150,000; for a first operation, verification 1,800,000 and pre-verification 200,000. A larger inner call gets its `eth_estimateGas` times 1.3, plus 80,000. `dummySignature` is 3,309 bytes. `bundlerUrl` is `https://ostia.testnet.romeprotocol.xyz/bundler`. |
| `eth_patchUserOperation` | `{ paymasterAndData: "0x" }`: there is no paymaster. |
| `eth_signUserOperation` `[userOp]` | The 3,309-byte ML-DSA-65 signature over the EntryPoint v0.9 `userOpHash`, with the empty context and nothing in front of it. It is refused unless the sender is this account, there is no paymaster, and the init code is empty or exactly this account's own. |

The EntryPoint is v0.9 at `0x3727f1a34a72c573f3420713197e5df5e2cf19d2`, not the usual `0x4337...` address. The hash is the EIP-712 hash of the packed operation (domain `ERC4337`, version `1`, the chain id and the EntryPoint). MetaMask hands the Snap the operation unpacked, and the Snap packs it the way the EntryPoint does (`accountGasLimits` is verification then call, `gasFees` is priority fee then max fee).

**The account's address.** It comes from `computeAddress(senderCreator, publicKey)`. A transaction that calls `PqAccountFactory.createAccount` directly from a wallet makes an account at a different address, tied to that wallet. The Snap, the Swap and the bundler all use the sender-creator address.

## The first operation

A first operation (the one with the init code) cannot pass the bundler's ERC-7562 simulation: while the account is deployed, the validator's `onInstall` creates a contract and writes storage that belongs to the account, and the rules forbid both. So Rome's bundler front relays a first operation itself, as a direct `EntryPoint.handleOps([op], beneficiary)` from a relayer key, after an `eth_call` of exactly that call passes. The account has the same address, the user signs no ECDSA message, and the EntryPoint pays the relayer from the account's prefund. The account must hold tROME first. Every later operation goes through the bundler as usual. The relay is in [`../bundler`](../bundler).

The bundler cannot estimate the gas of a first operation, so the gas fields of a first operation come from the caller. The Snap sets them (verification 1,800,000, pre-verification 200,000), and they are part of the signed hash, so the bundler never changes them.

## Which Flask

MetaMask removed its `UserOperationController` in [metamask-extension #43871](https://github.com/MetaMask/metamask-extension/pull/43871) (merged 2026-11-19), and [MetaMask/core #11655](https://github.com/MetaMask/core/pull/11655) says that support "was never released in clients and is deprecated". The removal is in **v13.59.0** (2026-11-26) and **v13.60.0** (2026-12-04), including their `-flask.0` builds. In them a send from the Swap never reaches `eth_prepareUserOperation` or `eth_signUserOperation`, and the account has no `eth_signTransaction`, so the send fails. **13.58.0-flask.0 is the last build that routes ERC-4337 accounts to the controller.** So use that build. The companion page reads `web3_clientVersion` and warns on 13.59 or later. Creating and importing an account still work on newer builds; sending does not.

## Flask and regular MetaMask

- **Flask runs a local Snap.** Flask is "intended for developers building and testing Snaps locally or from npm" ([Install MetaMask Flask](https://docs.metamask.io/snaps/get-started/install-flask/)). The companion page installs the local Snap with `wallet_requestSnaps` for `local:http://localhost:8080`.
- **Regular MetaMask cannot run this Snap now.** Only a Snap on MetaMask's allowlist can use a protected permission such as `snap_manageAccounts` in the regular extension ([Get allowlisted](https://docs.metamask.io/snaps/how-to/get-allowlisted/)). MetaMask is not accepting allowlisting requests for custom EVM account Snaps ([Custom EVM accounts](https://docs.metamask.io/snaps/features/custom-evm-accounts/)), and since 30 November 2026 it has paused submissions of new Snaps from outside developers. So for now this is a Flask (developer) tool.
- A dapp may call only `keyring_listAccounts`, `keyring_getAccount`, `keyring_createAccount` and `keyring_filterAccountChains`. Only MetaMask's own origin may submit a request or remove an account. Export and update are not offered. `endowment:keyring` `allowedOrigins` is `http://localhost:8000`; a hosted page needs its origin added to `snap.manifest.json` and a rebuild.
- The ERC-4337 methods (`eth_prepareUserOperation`, `eth_patchUserOperation`, `eth_signUserOperation`, account type `eip155:erc4337`) are in `@metamask/keyring-api` 24.3.0 and in MetaMask's own [example](https://github.com/MetaMask/snap-account-abstraction-keyring). The Snap follows the example's shapes.

## What is still ECDSA

The user signs no ECDSA message and sends no ECDSA transaction from this account. These stay ECDSA, and none of them is the user's:

- The relayer's own transaction for a first operation.
- The bundler senders' own transactions, which carry every later operation.
- Whoever funds the account's address (the faucet, or another wallet) sends an ordinary transaction. The account needs none of its own to be created.
- MetaMask's own wallet accounts, if you hold any beside this one.

## Removing and re-importing an account

MetaMask removes the account from its own list even when the Snap's `keyring_deleteAccount` throws. So pressing Reject in the Snap's removal dialog leaves the seed in the Snap while the account leaves MetaMask. Importing the same 24 words then announces the stored account to MetaMask again (same id, no new seed). If MetaMask still lists the account, it refuses the second announcement and the error says so.

## The bundler front must

MetaMask sends the operation in the EntryPoint v0.6 shape (`initCode`, `paymasterAndData`, unpacked gas limits) and names the v0.6 EntryPoint address `0x5FF137D4b0FDCD49DcA30c7CF57E578a026d2789` in `eth_sendUserOperation`. It never calls `eth_supportedEntryPoints`, and it skips `eth_estimateUserOperationGas` when the Snap returns gas limits, which this Snap does. The bundler serves EntryPoint v0.9 only, and the Snap's signature is over the v0.9 hash. **Ostia's bundler front does not map the v0.6 address to the v0.9 one, so it refuses a send from the Snap today.** The first-use relay (`bundler/runner/relay.mjs`) refuses any entry point except the configured v0.9 one with `this entry point is not served` (tested in `bundler/runner/test/relay.test.mjs`). A later operation goes to Rundler with the address as sent, and Rundler serves v0.9 only. For a send from this Snap to work, a bundler front would have to accept the v0.6 shape and address MetaMask sends, translate them, and check and send the operation against the v0.9 EntryPoint, and relay a first operation as described above. Ostia's front does not do this yet.

Message signing (`personal_sign` and typed data through ERC-1271 and ERC-7739) is not offered by the Snap yet. The signer in `../shared/pq/erc7739.ts` can make those signatures.

## Tests

```sh
npm run typecheck    # tsc --noEmit
npm test             # unit tests (vitest), no network; also runs the signer and operation tests in ../shared/pq
npm run test:snap    # builds the Snap against a fake node and runs it in MetaMask's Snap sandbox
LIVE=1 npm run live-check   # read-only, public RPC: the init-code route on the real chain
```

- `../shared/pq/userop.test.ts` is the key check. `../shared/pq/real-op.json` holds the bundle transaction's input of a real operation that ran on TestNet (block 150,074). The test shows the code gives the same `userOpHash` as the chain, that its packing matches the chain byte for byte, and that the account's `callData` is rebuilt exactly. The hash is also checked against viem's independent EIP-712 hash. `test/shared.test.ts` shows the Snap's own import paths reach the same code.
- `test/keyring.test.ts` runs the keyring with fakes. `../shared/pq/chain.test.ts` runs the chain reads.
- `test/sandbox/` runs the built bundle in the Snap sandbox with `@metamask/snaps-simulation`. The simulation has no keyring controller, so `snap_manageAccounts` is answered by a mock.
- The CLI warns that the bundle "attempted to use the Node.js Buffer global". That is a dependency's guarded check, and no path the tests run needs it.

## Files

- `src/userop.ts`, `src/chain.ts` and most of `src/account.ts` re-export the shared code in [`../shared/pq`](../shared/pq) (operation packing, `userOpHash`, `execute` call data, init code, the chain reads, the signature). `src/keyring.ts`: the keyring. `src/index.tsx`: the entry point and the dialogs. `src/config.ts`: every address and number.
- `site/`: the companion page (`npm run site`). `scripts/`: the test script and the page's static server.

Licensed under the [Apache License 2.0](../LICENSE).
