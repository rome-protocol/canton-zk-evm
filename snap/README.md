# Ostia Quantum Account (MetaMask Snap)

A MetaMask Snap that keeps a post-quantum account for Ostia TestNet (chain 770101). The account's only signer is an **ML-DSA** key (FIPS 204), at level **ML-DSA-65** (the default) or **ML-DSA-87**. You hold the key inside MetaMask, in the Snap's encrypted storage, and every send and swap from the account is one transaction signed with it. You sign no ECDSA message for the account.

Ostia is the EVM chain that Canton assets flow through. [docs.rome.builders](https://docs.rome.builders/canton-zk-evm/quantum-safety) explains the account, the precompiles and what stays classical.

Version 0.3.0 asks for open permissions only, so it installs from npm in **regular MetaMask** (`^0.3.0`), with no allowlisting and no Flask; 0.4.0 adds `endowment:rpc` for the Swap page's origin, and regular MetaMask installs it once MetaMask allowlists it (Flask installs it now). Everything happens on the Snap's home page inside MetaMask: it takes you through your key, your account, a send and a swap.

## Install

You need MetaMask in a browser, and Ostia TestNet in it. A Snap cannot add a network, and it works on the network MetaMask has selected.

1. **Add Ostia TestNet.** Either press **Add Ostia TestNet** on the install page ([`site/`](site), a static page you can host anywhere), or add it by hand: Settings, Networks, Add a network manually.

   | Field | Value |
   |---|---|
   | Network name | Ostia TestNet |
   | RPC URL | `https://ostia.testnet.romeprotocol.xyz/rpc` |
   | Chain ID | `770101` |
   | Currency symbol | `tROME` |
   | Block explorer URL | `https://ostia.testnet.romeprotocol.xyz` |

2. **Install the Snap from npm**: `npm:ostia-pq-snap`. The install page has an **Install the Snap** button; any page can do the same with `wallet_requestSnaps({ "npm:ostia-pq-snap": { "version": "^0.3.0" } })`. MetaMask lists the permissions before it installs, and then shows a **Third-party software notice**: scroll to the end of it, then press **Accept**. Until you accept, the install does not finish.
3. **Open it.** In MetaMask open the menu, choose **Snaps**, then **Ostia Quantum Account**. Its home page opens.

## Use it: three steps

The home page says which step you are on.

**Step 1, your key.** Choose:

- **Create a new quantum key.** The Snap shows 24 words once. Write them down, in order, on paper. It then asks for 3 of them by place (for example word 4, word 11 and word 19) and keeps the key only when you type them right. Until then it is not your key: opening the Snap again starts over.
- **I already have my 24 words.** Type them (the field hides them). The same 24 words as on the Swap's Quantum accounts page give the same keys and the same accounts here.

The key lives only in the Snap's state, which MetaMask encrypts with your password. **Show my 24 words** (under More) shows them again in a MetaMask dialog of its own. **Remove my key from this Snap** forgets the key after a confirmation; the 24 words bring the account back.

**Step 2, your account.** One seed gives a key and an account at each level the Snap lists. Pick **ML-DSA-65** or **ML-DSA-87**. The page shows that level's account address at once (it follows from the key alone, with no read of the chain), and the balances (tROME, WtROME and CC). It checks that MetaMask is on Ostia. If not, **Switch to Ostia TestNet** switches it; if Ostia is not in your MetaMask, the page shows the values to add it by hand.

Fund the **account** with tROME, from the faucet at <https://ostia.testnet.romeprotocol.xyz/faucet> or from any wallet. The account pays its own network fee, so it needs tROME before it can send. The first send creates the account on the chain. Once the account exists, only a sender that estimates gas can fund it: a transfer fixed at 21,000 gas fails.

**Step 3, send or swap.**

- **Send.** Choose tROME, WtROME, CC or **Other ERC-20 token** (paste its address), the recipient and the amount.
- **Swap.** Choose what you pay with and what you get (tROME, WtROME or CC), the amount and the slippage (0.5 % by default). The Swap's router quotes the swap; a pair with no pool says "No pool for this pair". A token you pay with is approved for exactly the amount, and the approval and the swap go in one transaction, so they stand or fall together.

**Review and send** (or **Review and swap**) opens a confirmation in MetaMask with **Approve** and **Reject**. Its rows are read from the transaction's own frames, not from what the form asked for:

| Row | Meaning |
|---|---|
| From | The account and its level. |
| Send | The recipient and the amount, with the token. A token the Snap does not list also shows its contract. |
| Approval | The token, the spender and the amount; an approval of everything reads **unlimited**; a spender other than the Swap's router is marked. |
| Swap | What you pay, the least you get, the path, and the recipient, which is marked when it is not your account. |
| Unknown call | Anything else (target, value, the first bytes of the call) under a warning, never shown as a swap. |
| Network fee up to | The most the transaction can cost. |
| Network | Ostia TestNet. |
| Signature | **ML-DSA-65 (post-quantum)** or **ML-DSA-87 (post-quantum)**, and no other. |

**Reject** sends nothing: nothing is signed before you approve. **Approve** signs and sends the transaction once; the Snap does not retry. The result is saved, shown as a notification and on the Snap's home page, and **Refresh** settles a send that is not in a block yet from its receipt's status.

MetaMask replaces the home page with the confirmation while it is open, so after it you are back on MetaMask's own page, not on the Snap's home page: open the Snap again to see the account.

Errors are in plain words: the network could not be read (press **Refresh**), the public RPC's send limit (only when the network refuses the send itself), an account that does not hold enough tROME for the amount and the fee, an earlier send still being processed (send again), a fee the network refused (send again), a wrong network.

## The fee

The account pays the network fee out of its own tROME. A send reads the account's nonce, the base fee of the latest block and the network's tip (never below 100 gwei), sizes each call by the node's estimate from the account plus 30 %, or by a figure of the call's own, or by 300,000 gas, and shows the largest fee the transaction can cost. If the account's balance does not cover that fee and the amounts, the Snap says so before it asks you anything. The fee a transaction does not use is not charged.

## If you used version 0.2

Version 0.2 kept an ERC-4337 account, and a random key (the gas key) that sent its transactions. Version 0.3 makes no new gas key and sends nothing from one except for two things, which show as cards on the home page only while there is something to move:

- **Move to direct signing.** One last ERC-4337 operation, signed with ML-DSA-65 and sent by the gas key, moves what the old account holds to your ML-DSA-65 quantum account: every token the Snap lists, the tROME, and what the fee deposit holds beyond that operation's own fee. The card lists what moves and what stays (the unused part of the fee that is held returns to the old account's fee deposit, and tokens the Snap does not list).
- **Move the gas address's tROME.** When nothing is left to move and the gas address holds more than its own fee, one ordinary transfer sends the rest to your ML-DSA-65 quantum account.

Both are interim paths kept in modules of their own (`src/move.tsx`, `src/submit.ts`, `src/funding.ts`, `src/userop.ts`), which a later version deletes with the gas key. A test checks that the send, review and handler modules reach none of them.

## What is post-quantum, and what is not

Post-quantum: the account moves only with an ML-DSA signature, checked on the chain by the verifier for its level. A signature of the old kind (ECDSA) cannot move it. A send carries no ECDSA signature at all: the transaction is a type 0x06 (EIP-8141) frame transaction, whose sender is the account. The key is a 32-byte seed, written as 24 words.

Not post-quantum, and said plainly:

- Whoever funds an address (the faucet, you) sends an ordinary transaction.
- The rest of MetaMask (your other accounts, the Snap's installation) is ordinary cryptography.
- `@noble/post-quantum` has no outside security review that Rome has checked, and nor has this Snap. This is TestNet software.

## Limits

- Ostia TestNet only (chain 770101). One seed, so one key and one account at each level, per Snap.
- It sends tROME and ERC-20 tokens and swaps through the Swap's router, one send at a time. It does not sign messages or typed data, and it does not appear as an account that dapps can use: MetaMask does not offer that to a Snap on regular MetaMask without allowlisting.
- It reads and sends through the network MetaMask has selected (`endowment:ethereum-provider`), so MetaMask must be on Ostia. The public RPC limits sends to 60 an hour and 20 at once for each network address.
- Uninstalling the Snap deletes its state. The 24 words restore the accounts.
- The balance of an account is public on the chain, like any address.

## How it works

- The Snap builds one type 0x06 transaction for the account of the chosen level: a proof frame with the ML-DSA public key and signature, a deploy frame while the nonce is 0 (the standard deployer creates the account, whose address follows from the key), a verify frame, and one sender frame for each call, all but the last flagged atomic so that the calls are one batch. The frame builder is [`../shared/pq/frame.ts`](../shared/pq/frame.ts); `unsignedSend` gives the transaction with its final fee and a zero signature, which is what the confirmation is decoded from, and `buildSend` signs exactly that.
- It is sent with `eth_sendRawTransaction` through MetaMask's provider, and the node's answer is the transaction's hash.
- The levels are the Snap's own list (ML-DSA-65, ML-DSA-87); a level reaches Snap users only through a change in this Snap.
- Permissions of 0.3.0: `endowment:ethereum-provider`, `endowment:page-home`, `snap_dialog`, `snap_manageState`, `snap_notify`. All are allowed on regular MetaMask without allowlisting. 0.4.0 adds `endowment:rpc` for the Swap page's origin, and asks for none of the other protected ones (`endowment:keyring`, `endowment:network-access`, `snap_manageAccounts`, `snap_getEntropy`); the manifest test checks that.
- The signer, the frame builder and the chain reads are the shared code in [`../shared/pq`](../shared/pq), the same signer as Ostia's Swap, so the same 24 words give the same accounts.
- The Snap is built for Snaps platform 13.0.0, which MetaMask 13.59.0 and later support. Older MetaMask cannot install it.

## The Swap page's handler (0.4.0)

The Snap exports `onRpcRequest` with three methods, for a web page to use:

| Method | Params | Result |
|---|---|---|
| `account` | none | `{ address, level }` of the key, or an error when the Snap holds no key. |
| `sendCalls` | `{ calls: [{ to, value, data, gas? }] }`, at least one call, with `value`, `data` and `gas` as hex | `{ hash }` once the node accepts the transaction (it does not wait for a block). The calls are one transaction; the confirmation shows what they do, decoded from the frames. Reject is `UserRejectedRequestError`; bad params are `InvalidParamsError`. |
| `version` | none | `{ version }`. |

Any other method is `MethodNotFoundError`. The handler checks no origin of its own: MetaMask lets only the origins in the manifest's `endowment:rpc` call it. Version 0.3.0 does not ask for `endowment:rpc`; 0.4.0 does, for the Swap page's origin (`https://swap.ostia.testnet.romeprotocol.xyz`) and nothing else. Regular MetaMask refuses to install a Snap that asks for a protected permission until MetaMask allowlists it, so there the handler cannot be reached before then. The **Flask build** is the same bundle, with a manifest derived from snap.manifest.json:

```sh
npm run build:flask    # writes .flask (git-ignored): the manifest derived from snap.manifest.json, the bundle, package.json and the icon
npm run serve:flask    # serves .flask on http://localhost:8081
```

Install it in MetaMask Flask from `local:http://localhost:8081`.

## Run and test it yourself

You need Node 22.18 or newer.

```sh
cd snap
npm ci
npm run typecheck    # tsc --noEmit
npm test             # unit tests: the frame send, the review, the swap, the handler, the move, the screens, the manifest, the imports of the interim modules, the workflows
npm run test:snap    # builds both bundles (npm and Flask) and runs them in MetaMask's Snap sandbox, against a fake node
npm run build        # bundles the Snap and writes its shasum into snap.manifest.json
LIVE=1 npm run live-check   # read-only, public RPC: a first ERC-4337 operation's init code on the real chain
```

To try a local build in MetaMask Flask (regular MetaMask installs a Snap from npm only): `npm run build && npm run serve`, `npm run site`, and open `http://localhost:8000/?snap=local:http://localhost:8080`.

## Publishing to npm

The package is `ostia-pq-snap`. [`.github/workflows/snap-publish.yml`](../.github/workflows/snap-publish.yml) publishes it with npm **trusted publishing**: GitHub gives the run a short-lived OIDC token, npm checks which repository and workflow it came from, and `npm publish --provenance --access public` publishes with a provenance statement. **No npm token exists** anywhere. The workflow runs only when started by hand (Actions, snap-publish, Run workflow, on `main`). It never runs on a push, a tag or a pull request. Its job runs in the GitHub environment `npm-publish`, which npm's trusted publisher names and which allows deployments from `main` only: npm checks the repository, the workflow filename and the environment, so an edited copy of the workflow on another branch cannot get a token that publishes. Before it publishes, it runs the tests and the sandbox tests in the pinned Node image, builds, and stops if the build changes `snap.manifest.json` (what is published is what was reviewed).

**One-time settings.** First, a repository admin creates the GitHub environment (Settings, Environments, New environment, name `npm-publish`) before the first run, with **Deployment branches and tags** set to selected branches only, `main` the one rule (add no tag rule). Then the owner of the npm user account that holds the package (no npm organisation is needed) sets:

1. In the package's settings on npmjs.com, under **Trusted Publisher**, choose **GitHub Actions** and enter: Organization or user `rome-protocol`, Repository `canton-zk-evm`, Workflow filename `snap-publish.yml`, Environment name `npm-publish`.
2. Under **Publishing access**, choose **Require two-factor authentication and disallow tokens**. Then no token can publish the package, only the trusted publisher.
3. If npm does not accept a trusted publisher for a package that does not exist yet, publish the first version once by hand from that account (`npm publish --access public`, signing in with two-factor authentication, which creates no token), then make the settings above. Every later release goes through the workflow.

To release: raise `version` in `package.json` and `snap.manifest.json` together (`npm run build` rewrites the manifest's shasum), merge, then run the workflow on `main`.

**The npm dist-tag.** The workflow has one input, `dist_tag`, with the options `latest` (the default) and `next`. A run with the default publishes exactly as before, with no `--tag`, so npm's own refusals of a prerelease and of a version at or below the highest release stay on; only a `next` run adds `--tag`. `npm install` gets the version under `latest`; MetaMask reads no dist-tag and picks by the requested range (hence `^0.3.0`). 0.4.0 is published with `dist_tag` `next` (operator, 2026-12-15); after MetaMask allowlists 0.4.0, `latest` moves to 0.4.0: the package owner, signed in with two-factor authentication, runs `npm dist-tag add ostia-pq-snap@0.4.0 latest` (trusted publishing cannot run `npm dist-tag`; it covers publish only).

## Files

- `src/index.tsx`: the entry points (`onHomePage`, `onUserInput`, `onRpcRequest`) and the wiring to MetaMask. `src/app.tsx`: what each button and form of the home page does. `src/ui.tsx`: the home page's screens. `src/frame-send.ts`: reads, refuses, shows, signs and sends a frame transaction. `src/review.tsx`: the confirmation, decoded from the frames. `src/handler.ts`: the Swap page's three methods. `src/send.tsx`, `src/swap.tsx`: the Send and Swap screens of the home page. `src/move.tsx`, `src/submit.ts`, `src/funding.ts`, `src/userop.ts`: the move and the sweep for a 0.2 key. `src/plain.ts`: plain words. `src/router.ts`, `src/tokens.ts`, `src/amount.ts`, `src/seed.ts`, `src/rpc.ts`, `src/chain.ts`, `src/state.ts`, `src/config.ts`.
- `site/`: the install page. `scripts/`: the sandbox test script, the Flask build, and the page's static server for development. `snap.flask.config.ts`: the Flask build's configuration.
- `leansphincs/`: a WebAssembly leanSPHINCS (160-bit) signer, not wired into the Snap yet; `src/leansphincs.ts` is its loader, and `test/leansphincs.test.ts` tests the built file.
- `test/`: unit tests (`*.test.ts`, `*.test.tsx`), the fake node (`fake-chain.ts`), the real transaction of the ERC-4337 route (`fixtures/`), the sandbox tests (`sandbox/`).

Licensed under the [Apache License 2.0](../LICENSE).
