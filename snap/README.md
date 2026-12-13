# Ostia Quantum Account (MetaMask Snap)

A MetaMask Snap that keeps a post-quantum account for Ostia TestNet (chain 770101). The account is an ERC-4337 smart account whose only signer is an **ML-DSA-65** key (FIPS 204). You hold the key inside MetaMask, in the Snap's encrypted storage, and every send from the account is signed with it. You sign no ECDSA message for the account.

Ostia is the EVM chain that Canton assets flow through. [docs.rome.builders](https://docs.rome.builders/canton-zk-evm/quantum-safety) explains the account, the precompile and what stays classical.

The Snap asks for open permissions only, so it installs from npm in **regular MetaMask**, with no allowlisting and no Flask. Everything happens on the Snap's home page inside MetaMask: it takes you through your key, your account and a send.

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

2. **Install the Snap from npm**: `npm:ostia-pq-snap`. The install page has an **Install the Snap** button; any page can do the same with `wallet_requestSnaps({ "npm:ostia-pq-snap": {} })`. MetaMask lists the permissions before it installs, and then shows a **Third-party software notice**: scroll to the end of it, then press **Accept**. Until you accept, the install does not finish.
3. **Open it.** In MetaMask open the menu, choose **Snaps**, then **Ostia Quantum Account**. Its home page opens.

## Use it: three steps

The home page says which step you are on.

**Step 1, your key.** Choose:

- **Create a new quantum key.** The Snap shows 24 words once. Write them down, in order, on paper. It then asks for 3 of them by place (for example word 4, word 11 and word 19) and keeps the key only when you type them right. Until then it is not your key: opening the Snap again starts over.
- **I already have my 24 words.** Type them (the field hides them). The same 24 words as on the Swap's Quantum accounts page give the same key and the same account here.

The key lives only in the Snap's state, which MetaMask encrypts with your password. **Show my 24 words** (under More) shows them again in a MetaMask dialog of its own. **Remove my key from this Snap** forgets the key after a confirmation; the 24 words bring the account back.

**Step 2, your account.** The page shows the account address (copy it), the balances (tROME, WtROME and CC), the account's fee deposit, and the **gas address**. It checks that MetaMask is on Ostia. If not, **Switch to Ostia TestNet** switches it; if Ostia is not in your MetaMask, the page shows the values to add it by hand.

Fund the **gas address** with tROME, from the faucet at <https://ostia.testnet.romeprotocol.xyz/faucet> or from any wallet. That is the one address you must fund. The page says how much the next send needs and how much the gas address holds. Your tokens (CC, WtROME, tROME you want to send) go to the **account address**.

**Step 3, send.** Choose tROME, WtROME, CC or **Other ERC-20 token** (paste its address), the recipient and the amount. **Review and send** opens the confirmation in MetaMask (a dialog the Snap shows, with **Approve** and **Reject**), with:

| Row | Meaning |
|---|---|
| From, To, Amount | The account, the recipient, and the amount with its token. |
| Network fee up to | The most the account sets aside for the fee. What the send does not use stays in the account's fee deposit. |
| Fee paid from | The account's fee deposit, the account's tROME, or the gas address (which first moves the fee into the account's deposit). |
| Network | Ostia TestNet. |
| Signature | **ML-DSA-65 (post-quantum).** |

**Reject** sends nothing: nothing is signed before you approve. **Approve** signs the operation with ML-DSA-65 and sends it, and the same dialog shows the progress and then the result, with a link to the explorer and MetaMask's **Close** button. If the network is slow, it says "Sent, waiting for the network" and the next **Refresh** settles it. Every outcome, sent or not, is also saved and shown as a notification and on the Snap's home page, so closing the dialog early loses nothing.

MetaMask replaces the home page with the dialog while it is open, so after **Close**, **Reject** or **Remove my key** you are back on MetaMask's own page, not on the Snap's home page: open the Snap again to see the account.

Errors are in plain words: the network could not be read (press **Refresh**), the public RPC's send limit (only when the network refuses the send itself), not enough tROME on the gas address or in the account, a wrong network, a call that reverted.

## How much tROME

The numbers of the real run on TestNet at a gas price of 100 gwei (the page computes them live):

- The first send creates the account inside the operation. The EntryPoint sets aside about **0.29 tROME** for it (the account's *prefund*), uses about 0.095, and keeps the rest in the account's fee deposit, which only the account can take out.
- The gas address sends the transaction and pays its fee up front, up to about **0.18 tROME**; the EntryPoint refunds the fee that was used to the gas address as the transaction's beneficiary. In the real run the refund covered the gas address's fee with 0.0095 tROME to spare.
- So the first send needs about **0.5 tROME on the gas address**: it moves the 0.29 into the account's deposit, pays a second small transaction for that, and holds the 0.18 for its own fee. The faucet's 1 tROME covers it.
- Later sends are paid from the fee deposit, so the gas address needs only the 0.18 up front, most of which comes back.
- If the account itself holds tROME (more than the send needs plus the fee), it pays its own fee and the gas address only sends.

## What is post-quantum, and what is not

Post-quantum: the account moves only with an ML-DSA-65 signature. The account's validator checks it on the chain, in the precompile at `0x13`. A signature of the old kind (ECDSA) cannot move the account. The key is a 32-byte seed, written as 24 words.

Not post-quantum, and said plainly:

- **The outer transaction is signed by an ordinary key.** A send is `EntryPoint.handleOps([operation], beneficiary)`, sent as an ordinary transaction from the Snap's **gas key**, a random secp256k1 key the Snap keeps in its state. A bundler's own transactions are signed the same way. This key signs nothing of the account and cannot move it; it can only spend what the gas address holds. A quantum attacker who breaks it could spend that small balance, and nothing else.
- Whoever funds an address (the faucet, you) sends an ordinary transaction.
- The rest of MetaMask (your other accounts, the Snap's installation) is ordinary cryptography.
- `@noble/post-quantum` has no outside security review that Rome has checked, and nor has this Snap. This is TestNet software.

## Limits

- Ostia TestNet only (chain 770101). One key and one account per Snap.
- It sends tROME and ERC-20 tokens, one send at a time. It does not sign messages or typed data, and it does not appear as an account that dapps can use: MetaMask does not offer that to a Snap on regular MetaMask without allowlisting.
- It reads and sends through the network MetaMask has selected (`endowment:ethereum-provider`), so MetaMask must be on Ostia. The public RPC limits sends to 60 an hour and 20 at once for each network address.
- A Snap request is bounded in time, so a send waits about 20 seconds for each of its transactions. If the network is slower, the page says so and **Refresh** settles it.
- Uninstalling the Snap deletes its state. The 24 words restore the account. The gas address (a random key) is not restored, so take any tROME out of it first, or accept the loss: it is a small TestNet balance.
- The gas address's balance and the account's are public on the chain, like any address.

## How it works

- The Snap builds one ERC-4337 UserOperation for EntryPoint v0.9, signs its hash with ML-DSA-65, wraps it in `handleOps([op], beneficiary = the gas address)` and sends that as a type-2 transaction signed by the gas key, with `eth_sendRawTransaction` through MetaMask's provider. It does not use a bundler. `eth_sendUserOperation` is refused for Snaps, `eth_sendRawTransaction` is not. The first run of this route on TestNet is [transaction `0xbcbea5032e9efe38e555986e01ed830ee74610d2a8d1a25129f7ccab0e731e69`](https://ostia.testnet.romeprotocol.xyz/tx/0xbcbea5032e9efe38e555986e01ed830ee74610d2a8d1a25129f7ccab0e731e69) (block 154,053); the tests rebuild its input byte for byte ([`test/fixtures`](test/fixtures)).
- A first operation (the account does not exist yet) carries the factory's init code and creates the account. The account's address is `PqAccountFactory.computeAddress(EntryPoint.senderCreator(), publicKey)`.
- Before sending, the Snap estimates the transaction with `eth_estimateGas` and does not send one the network says would fail.
- Permissions: `endowment:ethereum-provider`, `endowment:page-home`, `snap_dialog`, `snap_manageState`, `snap_notify`. All are allowed on regular MetaMask without allowlisting. The Snap asks for none of the protected ones (`endowment:keyring`, `endowment:rpc`, `endowment:network-access`, `snap_manageAccounts`, `snap_getEntropy`), and the manifest test checks that.
- The operation arithmetic, the signer and the chain reads are the shared code in [`../shared/pq`](../shared/pq), the same signer as Ostia's Swap, so the same 24 words give the same account.
- The Snap is built for Snaps platform 13.0.0, which MetaMask 13.59.0 and later support. Older MetaMask cannot install it.

## Run and test it yourself

You need Node 22.18 or newer.

```sh
cd snap
npm ci
npm run typecheck    # tsc --noEmit
npm test             # unit tests: the operation, handleOps against the real transaction, the dialog gate, the state, the screens and their buttons, the manifest, the workflows
npm run test:snap    # builds the Snap and runs it in MetaMask's Snap sandbox, against a fake node
npm run build        # bundles the Snap and writes its shasum into snap.manifest.json
LIVE=1 npm run live-check   # read-only, public RPC: a first operation's init code on the real chain
```

To try a local build, MetaMask Flask is needed (regular MetaMask installs a Snap from npm only): `npm run build && npm run serve`, `npm run site`, and open `http://localhost:8000/?snap=local:http://localhost:8080`.

## Publishing to npm

The package is `ostia-pq-snap`. [`.github/workflows/snap-publish.yml`](../.github/workflows/snap-publish.yml) publishes it with npm **trusted publishing**: GitHub gives the run a short-lived OIDC token, npm checks which repository and workflow it came from, and `npm publish --provenance --access public` publishes with a provenance statement. **No npm token exists** anywhere. The workflow runs only when started by hand (Actions, snap-publish, Run workflow, on `main`). It never runs on a push, a tag or a pull request. Its job runs in the GitHub environment `npm-publish`, which npm's trusted publisher names and which allows deployments from `main` only: npm checks the repository, the workflow filename and the environment, so an edited copy of the workflow on another branch cannot get a token that publishes. Before it publishes, it runs the tests and the sandbox tests in the pinned Node image, builds, and stops if the build changes `snap.manifest.json` (what is published is what was reviewed).

**One-time settings.** First, a repository admin creates the GitHub environment (Settings, Environments, New environment, name `npm-publish`) before the first run, with **Deployment branches and tags** set to selected branches only, `main` the one rule (add no tag rule). Then the owner of the npm user account that holds the package (no npm organisation is needed) sets:

1. In the package's settings on npmjs.com, under **Trusted Publisher**, choose **GitHub Actions** and enter: Organization or user `rome-protocol`, Repository `canton-zk-evm`, Workflow filename `snap-publish.yml`, Environment name `npm-publish`.
2. Under **Publishing access**, choose **Require two-factor authentication and disallow tokens**. Then no token can publish the package, only the trusted publisher.
3. If npm does not accept a trusted publisher for a package that does not exist yet, publish the first version once by hand from that account (`npm publish --access public`, signing in with two-factor authentication, which creates no token), then make the settings above. Every later release goes through the workflow.

To release: raise `version` in `package.json` and `snap.manifest.json` together (`npm run build` rewrites the manifest's shasum), merge, then run the workflow on `main`.

## Files

- `src/index.tsx`: the entry points (`onHomePage`, `onUserInput`) and the wiring to MetaMask. `src/app.tsx`: what each button and form does. `src/ui.tsx`: the screens and the send dialog. `src/submit.ts`: `handleOps` and the gas key's transactions. `src/funding.ts`: who pays what. `src/rpc.ts`: the provider. `src/tokens.ts`, `src/amount.ts`, `src/state.ts`, `src/config.ts`. `src/account.ts`, `src/chain.ts`, `src/userop.ts` re-export the shared signer code.
- `site/`: the install page. `scripts/`: the sandbox test script and the page's static server for development.
- `test/`: unit tests (`*.test.ts`, `*.test.tsx`), the fake node (`fake-chain.ts`), the real transaction (`fixtures/`), the sandbox tests (`sandbox/`).

Licensed under the [Apache License 2.0](../LICENSE).
