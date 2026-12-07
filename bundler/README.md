# bundler

The ERC-4337 bundler for post-quantum accounts on Ostia: [Rundler](https://github.com/alchemyplatform/rundler) at a pinned release, with one change to its validation tracer.

## Why Rundler needs a change

ERC-7562 (rule OP-062) lets an account's validation call only the precompiles 0x01 to 0x11 and P256VERIFY. A post-quantum account checks its ML-DSA-65 signature at precompile 0x13 during validation, so a standard bundler refuses every operation it sends. Rundler's rule is hard-coded in its tracer (`crates/sim/tracer/src/validationTracerV0_7.ts`), and its mempool allowlist is per account, so it cannot name 0x12 and 0x13 for accounts that anyone creates. The patch changes that one line.

## What is here

| File | What it is |
|---|---|
| `PINS` | Rundler release `v0.11.0`, commit `2a3db23724bc995e3d7fcf7ee270fa2b759612aa`; the build and runtime images by digest; Yarn and Forge by SHA-256 (Node is the one in the PINS at the top of the repository). |
| `patches/0001-tracer-allow-precompiles-0x0a-to-0x13.diff` | The patch: `addressInt < 10` becomes `addressInt < 20`, so validation may call 0x01 to 0x13 (and 0x100 as before). 0x0a to 0x11 are allowed by ERC-7562 already; 0x12 and 0x13 are ours. |
| `fetch.sh` | Fetches Rundler at the pinned commit (it fails if the tag moved), then applies the patches. |
| `Dockerfile`, `build.sh` | Build the image from that source. After the compile, the tracer that went into the binary runs `test/tracer.test.mjs`. A full Rust build: run it on a build machine. |
| `config/ostia-chain.toml` | Rundler's chain spec for chain 770101, with the EntryPoint v0.9.0 address as a setting. |
| `config/ostia.env` | Rundler's settings: EntryPoint v0.9 only, one operation per bundle, several senders, reth at `http://127.0.0.1:8545`, `UNSAFE` and `ENABLE_UNSAFE_FALLBACK` unset. No key. |
| `drop/drop-rule.mjs`, `drop/io.mjs` | The drop rule (below), and its two readers: the explorer's `GET /api/tx/:hash` and reth's JSON-RPC. |
| `runner/runner.mjs`, `runner/main.mjs`, `runner/io.mjs`, `runner/signer.mjs`, `runner/userop.mjs`, `runner/relay.mjs` | The runner (below): the drop rule running beside Rundler. `signer.mjs` signs the self-transfer with a sender key (`@noble/curves` 1.9.7 and `@noble/hashes` 1.8.0, exact, in `runner/package-lock.json` with the registry's hashes). |
| `test/run.sh`, `test/tracer.test.mjs`, `test/drop-rule.test.mjs`, `runner/test/*.test.mjs` | The tests. |

## Tests

```
bundler/test/run.sh
```

It needs git, docker and network. It checks the settings, builds Rundler's tracer from its own `yarn.lock` twice (with the patch and without it, as the control) in the pinned Node image, type-checks both, and runs `tracer.test.mjs` against both:

- the patched tracer lets a validation call to 0x12 and 0x13 pass, by `STATICCALL` and by `CALL`;
- it still refuses 0x00, 0x14, 0x15, 0x20, 0xff, 0x101, 0x1000 and 0xffff as forbidden precompiles (the rule Rundler applies to what the tracer records: an address under 0x10000 with no code);
- its allowed set is exactly 0x01 to 0x13 and 0x100;
- the control, without the patch, refuses 0x12 and 0x13, and the two differ only by 0x0a to 0x13.

`drop-rule.test.mjs` runs the drop rule against stand-ins for the explorer, reth and the pool (below). `runner/test/runner.test.mjs`, `runner/test/signer.test.mjs` and `runner/test/relay.test.mjs` run the runner (below); `run.sh` installs the runner's two libraries with `npm ci` and runs them in the same Node image.

The tracer is run against a stand-in for the node's tracer interface, not on reth. That the whole tracer runs on reth's JS tracer inside Rundler's 10 s limit is checked on the local network, once the EntryPoint is deployed.

## Run

```
bundler/build.sh                       # image ostia-rundler:v0.11.0-ostia
docker run --rm --network host --env-file bundler/config/ostia.env \
  -e SIGNER_PRIVATE_KEYS=<keys from the secret store> \
  -v "$PWD/bundler/config:/etc/rundler:ro" ostia-rundler:v0.11.0-ostia node
# beside it, the runner: the one address wallets call (port 3000)
cd bundler/runner && npm ci --ignore-scripts
EXPLORER_URL=<the explorer> SIGNER_PRIVATE_KEYS=<the same keys> \
  RELAYER_PRIVATE_KEY=<the relayer's own key> PQ_ACCOUNT_FACTORY=<the account factory> ENTRY_POINT=<the EntryPoint> node main.mjs
```

- **Senders.** Each builder is one sender. `NUM_BUILDERS_V0_9` builders need that many keys in `SIGNER_PRIVATE_KEYS`; the keys are EOAs that hold gas only. (Rundler `v0.11.0` has no `--num_signers` flag; one builder is one sender.) The runner takes the same keys, to sign the self-transfer that frees a sender's nonce.
- **EntryPoint.** `entry_point_address_v0_9` in `config/ostia-chain.toml` is the address Rundler expects, `0x433709009B8330FDa32311DF1C2AFA402eD8D009`. After the deploy, check the code hash at it; if the EntryPoint is elsewhere, change that one line (and `ENTRY_POINT` of the runner).
- **reth.** Rundler traces with `debug_traceCall` and a JS tracer on `http://127.0.0.1:8545`. reth serves `debug` there only once the node's local HTTP set includes it.
- **Ports.** Rundler's RPC is on `127.0.0.1:3001` and serves `eth`, `rundler` and `debug`. `debug` is how the runner clears the pool, so that port must never be public. The runner is on port 3000: it passes `eth_`, `rundler_`, `web3_` and `net_` calls to Rundler and refuses `debug_` and `admin_`.

## The runner

`runner/runner.mjs` runs the rule next to Rundler. Its settings are the environment variables listed at the top of `runner/main.mjs`; nothing in it holds a key or the address of a service.

- **The front door.** It refuses `eth_sendUserOperation` from an account in its cool-down (`isCoolingDown` of the rule) with error `-32504` ("held back"), and passes everything else to Rundler. It notes each operation it passed on (hash, sender) in a ledger file, so a restart loses none.
- **The loop.** Each second, for every operation in the ledger it asks Rundler for its status (`rundler_getUserOperationStatus`). An operation in a pending bundle has the bundle's transaction hash and the builder's address; the runner asks the explorer about that transaction. A transaction that is still waiting, with the reason the block builder left it out (`lifecycle.leftOutReason`), goes to the rule. A mined operation, or one whose transaction is in a block or was replaced by someone else, is dropped from the ledger. A call to the rule that failed is repeated on the next pass, whatever the explorer says by then, because its first step may have replaced the transaction already.
- **The pool.** Rundler `v0.11.0` has no call that drops one operation by hash (`rundler_dropLocalUserOperation` needs the account's own signature). `pool.drop` therefore reads the status of every operation in the ledger, clears the pool with `debug_bundler_clearMempool` (reputations are untouched), and puts back with `eth_sendUserOperation` the operations that were waiting in it. Nothing else enters the pool while it does that. An operation Rundler refuses when it is put back is tried again on the next passes (five in all). Two limits, both chosen: an operation already in a pending bundle is **not** put back (it has a transaction, and a second one would bundle it twice; the runner goes on watching it from the bundle it saw, so it is still handled if that transaction is left out too), and if the transaction of such an operation is later lost, the operation is gone from Rundler and the user's page sends it by the way out after its set time.

`runner/test/runner.test.mjs` runs the front door on a loopback port in front of a stand-in Rundler (pool, status, `debug_bundler_clearMempool`), a stand-in reth whose pool takes a replacement only at a fee at least 10% higher, a stand-in block builder that leaves a transaction out, and a stand-in explorer. It shows: debug and admin calls are refused and never reach Rundler; a left-out operation is dropped from the pool, the others waiting are put back and a mined one is left alone; the builder's waiting transaction is replaced by a self-transfer at a higher fee with the same nonce, and the next block takes it, so the nonce is free; the account gets the cool-down (600 s, then refused with `-32504`, then accepted again after it) and no other account and no sender does; nothing is touched for a transaction in a block, one with no reason, or one the explorer does not know; a failure before the pool changed charges nobody and is repeated without a second replacement; an operation Rundler refuses on the way back is tried again; and a restart keeps the ledger. `runner/test/signer.test.mjs` shows the signer makes the same signed transactions as foundry's `cast mktx`.

**What these tests are not:** a run against the real Rundler and reth. The stand-ins follow Rundler's source at the pinned commit (the status call and its `pendingBundle`, `debug_bundler_clearMempool`, the `-32504` error code of ERC-4337). The real run (a left-out operation is dropped and its nonce freed, on the local network) cannot run yet: see "Not here yet".

### The v0.6 shape and the first-use relay

Two more things the front door does, for wallets that hand over the EntryPoint v0.6 operation shape (MetaMask does) and for the first operation of an account.

**1. The v0.6 shape in.** `eth_sendUserOperation` and `eth_estimateUserOperationGas` take an operation with `initCode` and/or `paymasterAndData` (and none of the v0.7+ fields) and pass it to Rundler as `factory` and `factoryData` (the first 20 bytes of `initCode`, and the rest) and `paymaster`, `paymasterVerificationGasLimit`, `paymasterPostOpGasLimit` and `paymasterData` (a non-empty `paymasterAndData` is split as the packed v0.9 field it is: 20-byte paymaster, 16-byte verification limit, 16-byte post-op limit, the rest as data, so the EntryPoint packs back the very bytes the wallet signed and its userOpHash matches; one shorter than 52 bytes is refused with `-32602`). An empty `initCode` or `paymasterAndData` just goes away. Everything else in the operation is unchanged. A mixed shape (`initCode` with `factory` or `factoryData`, `paymasterAndData` with any paymaster field) or a malformed one (not hex, shorter than an address) is refused with `-32602` and never reaches Rundler. An operation without those two fields (v0.7 and later) goes as before, byte for byte, and so do `eth_getUserOperationReceipt`, `eth_getUserOperationByHash`, `eth_supportedEntryPoints` and every other call. Estimating the gas of a first-use operation still goes to Rundler, and Rundler's simulation refuses it for the reason below; a wallet sends the gas fields itself.

**2. The first-use relay.** An operation with init code (a `factory`) for an account that has no code on chain cannot pass Rundler's ERC-7562 simulation: the deploy through the EntryPoint's sender creator touches storage the rules do not allow (STO-022), and the `CREATE` in the account's `onInstall` is charged to the account (OP-032); no allowlist or stake changes that. So the front door does not send such an operation to Rundler. `runner/relay.mjs` sends it directly:

1. The factory must be the configured `PQ_ACCOUNT_FACTORY` and the entry point the configured `ENTRY_POINT`, or the operation is refused (`-32500`, `-32602`).
2. It runs `eth_call` of `EntryPoint.handleOps([op], relayer)` from the relayer's address. A revert is refused with `-32500` and the revert data (`error.data`).
3. It sends that exact call as a transaction from the relayer's key, with the gas of `eth_estimateGas` for the same call times 1.2, at the node's gas price (the fee cap is twice that).
4. It answers with `EntryPoint.getUserOpHash`, the hash Rundler would give. The account address is the same, and the user signs no transaction. The EntryPoint pays the relayer (the beneficiary) from the account's prefund.

`eth_getUserOperationReceipt` and `eth_getUserOperationByHash` for that hash are answered by Rundler as for any operation: it looks the hash up in the EntryPoint's `UserOperationEvent` logs and does not need to have seen the operation (`crates/rpc/src/eth/events/common.rs`, `get_event_by_hash` at the pinned commit), so the runner keeps no ledger of relayed operations.

The relayer's spend is bounded: one relayed operation per account per 10 minutes, at most 30 an hour (both in memory; a restart clears them), no relay below the balance floor or when the balance does not cover the call, no relay of an operation that needs more than `RELAY_MAX_GAS`, and none whose `maxFeePerGas` is under the current gas price. A refused operation counts against no cap.

**One transaction at a time, and a left-out one is replaced.** The relayer is one sender with one nonce sequence, and its transactions go straight to reth, so the public RPC's leg check never sees them. If the block builder leaves out a relayed `handleOps` (its leg has no Canton side, for example paused legs), it leaves out that sender's later transactions too, and the left-out one would wait in reth's pool for ever. So no new first-use operation is relayed while the relayer has a transaction not yet in a block (`-32504`, nothing sent): the front door compares the relayer's pending count with its finalized count (what Canton has taken), and the relay keeps its last transaction (in `RELAY_STATE`). The runner's loop watches that transaction like a bundle: when the explorer reports it waiting with the block builder's reason for leaving it out, it goes to the drop rule, which replaces it with the relayer's self-transfer at the same nonce and fees 25% higher (step 2) and gives the account that sent the operation the cool-down. The relayer is held until that self-transfer is final. A transaction in a block of reth's head that Canton has not taken is still watched (the block builder may move that block back and put the transaction into the pool again, and then it is replaced at its nonce); a result of the rule with no replacement does not end the watch while the finalized count is at or below the nonce, and the rule replaces the transaction in a later pass once reth holds it again. A transaction that is neither in the pool nor in a block for three passes in a row frees the relayer too. A second operation of an account, which already has code, goes to Rundler as any other.

Settings (the environment of `runner/main.mjs`):

| Variable | |
|---|---|
| `RELAYER_PRIVATE_KEY` | The relayer's key. Needed, never printed, from the secret store. A key of its own: it must not be one of `SIGNER_PRIVATE_KEYS` (the runner refuses to start if it is), because Rundler manages the nonces of those. It holds gas only. |
| `PQ_ACCOUNT_FACTORY` | The one account factory the relay serves. Needed. |
| `RELAY_MIN_BALANCE` | The balance floor, in the chain's smallest unit (default 50000000000000000). |
| `RELAY_MAX_PER_HOUR`, `RELAY_SENDER_WINDOW_MS`, `RELAY_MAX_GAS` | The caps (defaults 30, 600000, 6000000). |
| `RELAY_STATE` | A file that keeps the relayer's last transaction while it is not in a block, so a restart still watches it (default `./relay-state.json`). |

**What stays ECDSA:** the relayer's transaction and the bundler senders' own transactions (Rundler's bundles and the drop rule's self-transfer) are ordinary secp256k1 transactions, signed by the relayer's key and the sender keys. What the user signs is the operation, with the account's own validator; the relay adds no user ECDSA signature.

`runner/test/relay.test.mjs` runs the front door in front of a stand-in Rundler and a stand-in node: the translation both ways and its refusals; a no-code sender is checked with `eth_call` and then sent from the relayer (the calldata equals what foundry's `cast calldata` makes), a revert is refused with its data, a wrong factory or entry point is refused, an existing account goes to Rundler, the per-account window, the hourly cap and the balance floor hold; no operation is relayed while the relayer's last transaction is not in a block; a relayed transaction the builder left out is replaced by a self-transfer, its account is held back, its nonce is freed and the next first-use operation is relayed; a paymaster's packed bytes come back unchanged; and a v0.7 operation and every other method behave as before.

## The drop rule

Rundler has no setting for what to do with an operation the builder left out of its bundle, so this is our own code (`drop/drop-rule.mjs`, no dependencies). For an operation the builder left out, given the operation, the builder's address and the builder's transaction whose bundle did not hold it:

1. It reads that transaction from the explorer (`GET /api/tx/:hash`): its `state` and the reason the block builder gave for leaving the operation out (`lifecycle.leftOutReason`; the top-level `reason` only when that is missing, since the explorer's tracker does not follow transactions sent straight to reth), which it hands back. If the explorer does not know the transaction, nothing is done. If the transaction is from another sender than the builder, nothing is done.
2. If the transaction is still waiting (`pending`) and reth still holds it, it is replaced by a transaction from the builder to itself, value 0, 21000 gas, the same nonce, both fees raised by `feeBumpPercent` (default 25; reth needs 10), so the nonce is free. A transaction in any other state is not replaced.
3. The operation is dropped from the bundler's pool.
4. The account that sent the operation gets a cool-down: `cooldownBaseMs` (default 600 s, the block builder's hold) the first time, doubled each time after, up to `cooldownMaxMs` (default a day). Nothing is taken from the bundler's senders, and nobody else is held back. The same operation left out of the same transaction is charged once; sent again and left out of a new transaction, it is handled again.

A failure in step 2 or 3 throws before the builder is charged, and the call can be repeated.

The rule holds no key and no address of any service: the explorer, reth, the signer of the builder's key (from the secret store) and the pool are handed in (`makeDropRule({ explorer, node, sign, pool, chainId })`; `drop/io.mjs` has the explorer and reth readers). `isCoolingDown(account)` says whether the bundler takes new operations from that account.

`node --test bundler/test/drop-rule.test.mjs` (run by `test/run.sh`) shows, against stand-ins: a left-out operation is dropped and the builder's waiting transaction becomes a self-transfer at a higher fee that frees its nonce; the account that sent the operation gets the cool-down (600 s, doubling, up to a day) and the bundler's senders get none; a second leave-out is handled again; nothing is replaced when the transaction is not waiting, not the builder's, or unknown; and the readers send `User-Agent: Rome Protocol rome@romeprotocol.com`.

## Not here yet

- **The local-network test** (a left-out operation is dropped and its nonce freed, with the real Rundler and reth, the EntryPoint and an account with our validator deployed). It cannot run yet, and the reason is not the machine size: Rundler simulates every operation with `debug_traceCall` over reth's HTTP, and the local network's HTTP set is `eth,net,web3,trace` (`network/reth/launch.sh` requires exactly that and refuses a start with anything else; `debug` is on the WebSocket set only), so Rundler cannot simulate and takes no operation. The set gains `debug` with phase 2's restart of the node (the restart that brings the precompiles at `0x12` and `0x13`). Until then the runner and the drop rule are shown against stand-ins only. This stays open, tied to phase 2: after that restart, build the image (`build.sh`, a full Rust build), start the local network with the EntryPoint and an account deployed, have the block builder leave out one operation, and check that the operation is gone from the pool, the builder's waiting transaction is replaced and its nonce is free, and the account is cooling down.
- The v0.6 tracer is not patched; only EntryPoint v0.9 is served.

## Licence

Rundler's library crates are LGPL-3.0 and its binary GPL-3.0 (`COPYING`, `COPYING.lesser` in its repository). The patch changes a file of the LGPL crate and is under that licence. This repository holds no Rundler source and no binary: only the patch and the recipe that fetches and builds the pinned release. See `NOTICE`.
