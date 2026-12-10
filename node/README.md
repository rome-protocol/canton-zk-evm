# The Ostia node

reth v2.11.0 (commit `b9abbcc1`) with one change: from block times that the genesis names, the EVM serves the ML-DSA precompiles, ML-DSA-44 at `0x12` and
ML-DSA-65 at `0x13` from `ostiaMlDsa.time`, and ML-DSA-87 at `0x14` from `ostiaMlDsa.time87` ([EIP-8355](https://eips.ethereum.org/EIPS/eip-8355) layout). Everything else is stock reth: the command line, the RPC, the Engine API. The
image replaces reth's own: the binary is at the same path and takes the same arguments, so `network/reth/launch.sh` starts it as it starts reth, with the same
discovery-off flags and the same refusals (`tests/refuses_missing_flag.sh`, `network/reth/check.sh`).

Ostia TestNet runs this node. The precompiles have been live there since 13:42:00 UTC on 7 December 2026; `RETH_IMAGE` in `PINS` is the image by digest. See [docs.rome.builders](https://docs.rome.builders/canton-zk-evm/quantum-safety) for the long explanation.

## What is in it

| File | What |
|---|---|
| `src/main.rs` | reth's own `main` (`bin/reth/src/main.rs`) with the node changed to `OstiaNode`, reth's node builder over the node's own primitives (below). Every command runs on it: `db`, `stage`, `prune`, `re-execute` and `import` read the database with the node's primitives and, where they execute blocks, use the node's EVM and consensus (`node::cli_components`); a genesis field the node refuses stops them too. It leaves out reth's launcher with debug capabilities and snap backfill (the debug flags, `--dev`, backfill), which this chain does not use. |
| `src/evm.rs` | `OstiaEvmFactory`: wraps `RethEvmFactory` and, in `configure_evm`, swaps the precompile provider when the core crate's `serves` says the block has at least one of the three addresses (its time against `ostiaMlDsa.time` and `time87`). It is the stock-types reference of the differential test; the node itself runs `FrameEvmFactory`, which does the same swap on the node's own type family. |
| `src/node/` | The node assembled on `OstiaPrimitives` (`mod.rs`: `OstiaNode`, its components and add-ons), with its engine types and validator (`engine.rs`), its pooled transaction and pool (`pool.rs`), the pool's validator (`validator.rs`) and its rules for a type `0x06` transaction (`frame_pool.rs`), its payload builder (`payload.rs`) and its RPC types (`rpc.rs`). |
| `src/frame_tx.rs`, `src/primitives.rs`, `src/receipt.rs` | The node's own primitives for EIP-8141 frame transactions (type `0x06`): the transaction (the EIP-2718 bytes as received, with the sender from its field, the two hashes), the envelope (types 0 to 4 and `0x06`), and the receipt enum with the EIP's receipt as a variant of its own. Their database format (`Compact`) is reth's own, byte for byte, for types 0 to 4. |
| `src/exec/` | The node's evm2 type family (`exec/mod.rs`), the six opcodes (`ops.rs`), the frame loop that is the handler of type `0x06` (`frames.rs`) and the pure context of a contract verifier (`pure.rs`). |
| `src/config.rs`, `src/frame_factory.rs` | `OstiaEvmConfig`, reth's `ConfigureEvm` for those primitives, and `FrameEvmFactory`, the EVM factory on that type family. |
| `../guest/frames/` | The frame transaction rules (`ostia-frames`): every decision of the frame handler comes from it; the node takes the operands, calls it and does the EVM's moves. |
| `../guest/mldsa/` | The ML-DSA core crate (the EIP-8355 input, the gas, the check and the activation rule), a path dependency; the node, the guest and the vectors file are all this one crate. |
| `Dockerfile` | Builds the image from `Cargo.lock` on the two base images that `PINS` pins (`NODE_BUILD_IMAGE`, `NODE_RUNTIME_IMAGE`), from the repository root (`docker build -f node/Dockerfile .`: the crate is outside `node/`). It sets `LIBCRUX_DISABLE_SIMD128=1` and `LIBCRUX_DISABLE_SIMD256=1`, so that libcrux runs its portable code, as in the guest; the `features` stage fails if a build script turned SIMD code on. |
| `tests/chain.sh` | The image on a local chain (see below). `tests/probe.py` is the probe contract it calls; `tests/frame-send.json` is the ML-DSA-65 send of its frame step (written by `tests/chain_fixture.rs`). |
| `tests/commands.rs`, `tests/offline.sh` | The binary's other commands: `commands.rs` runs `stage unwind` and `re-execute` and checks that an invalid `ostiaFrames` stops them, naming the field; `offline.sh` runs one of them on a stopped node's data in a container with no network. |
| `../.github/workflows/node.yml` | The image is built and tested in CI only. |

## How the switch reaches the EVM

evm2 chooses a precompile set from the specification alone, before the block is in hand (`EvmFactory::precompiles(spec)`), so the factory leaves that set stock.
`EvmFactory::configure_evm` runs once the EVM holds its block: for each of `0x12`, `0x13` and `0x14` it asks the core crate's `serves` (`0x12` and `0x13` from
`block.timestamp >= ostiaMlDsa.time`, `0x14` from `block.timestamp >= ostiaMlDsa.time87`, and never when the settings have no `time87`). If any is served it replaces
the provider with one that holds the stock set (behind the same kind of result cache reth uses) and serves those addresses itself, calling the core crate's `run` and
nothing else. They are in the warm set from that block on. An address that is not served is an ordinary, cold account, and when none is served the EVM is the stock
one. Nothing in reth is patched.

The settings are values of the genesis: `config.ostiaMlDsa = {"time": T, "base44": 39168, "base65": 65720, "perWord": 42}`, and for `0x14` also `"time87"` and
`"base87"`, together or neither. The four keys or none: a partial object, a `time87` without `base87` or the reverse, a `time87` below `time`, an unknown key or a
value that is not an unsigned 64-bit number stops the node at its start. With no `time87` and `base87`, `0x14` is never served and a node on this image replays a
chain that has none exactly as before. Adding the field to a genesis does not change the
genesis hash, so a node restarts with it on old data and keeps its head (`tests/chain.sh`, step 2).

**Prices by block time.** `ostiaMlDsa` may also carry a list `prices` of later entries, each `{"time", "base44", "base65", "base87", "perWord"}` (`guest/mldsa/README.md`,
"Gas by block time"). The node reads it with the `ostia-frames` crate (`MlDsaSchedule`), which also takes the first entry from the keys above, and `configure_evm`
passes `ostia_mldsa::run` the settings of the block's own timestamp: the entry with the greatest `time` not above it. Which addresses exist and when does not change
with the prices (`time`, `time87`). A genesis with no list is the single entry it always was, and every block replays exactly as before. A list that is not valid, or
that does not start at the first `ostiaFrames` rule set's time (with `time87`), stops the node at its start. `OstiaEvmFactory::from_schedule` and
`FrameEvmFactory::from_schedule` take the schedule; `new` takes one entry. A precompile address that cannot happen (the provider is asked for an address it did not
serve) is answered with the EVM's fatal error, as the guest's adapter does, not a panic. `tests/mldsa_evm.rs` runs 0x12, 0x13 and 0x14 as contract code reaches them
(CALL, STATICCALL, DELEGATECALL, CALLCODE, a value, a transaction sent to them, initcode, the exact gas and one less, cold before the activation and warm after it) at
the old and the new prices, on both families of the node.

Two limits, both reth's: the swap is made when the EVM is built, so a merged "big block" that crosses T inside one EVM keeps the set it started with (the Ostia
node builds none); and the evm2 JIT is refused at start (`--jit`), because jitted bytecode has no place in a consensus node.

## The chain test

`tests/chain.sh` needs Docker, curl, jq and Python with `demo/requirements.txt`. `OSTIA_NODE_IMAGE=<image> node/tests/chain.sh`:

1. a chain with no `ostiaMlDsa`: `0x12`, `0x13` and `0x14` are plain accounts (a call succeeds, returns nothing, costs what a call to `0x15` costs); the pool takes a type 2 transaction (`eth_sendRawTransaction`);
2. the field is added and the node restarts on the old data through `launch.sh` (`CZE_PERSIST=1 CZE_RESUME=1`): the head and the genesis hash are the same;
3. a block at T-1: still stock, in a call and in a transaction;
4. a block at T: every vector of `0x12` and `0x13` in the core crate's file gives its word, the call costs exactly the vector's gas plus the warm access, the least
   gas that passes is the vector's gas (one less fails), `0x14` is not served, and a transaction in that block gets the same answer;
5. `time87` and `base87` are added (`time87` above `time`) and the node restarts on the old data: the head and the genesis hash are the same, and `0x14` is still a
   plain account at the head and in a block at `time87` minus one;
6. a block at `time87`: every vector of the three addresses gives its word and its gas, a transaction in that block gets the answer of a valid ML-DSA-87 signature,
   and the same holds after a restart;
6b. `ostiaFrames` is added (its time above `time87`) and the node restarts on the old data (the head and the genesis hash are the same); a block before its time that is offered the ML-DSA-65 send of `tests/frame-send.json` holds no transaction; the block at its time holds the send, and the RPC's transaction, receipt and block, the sender's nonce and the app's storage are as the fixture says (the gas is this crate's own executor's), the same after a restart, from the database, and the block's receipts, raw bytes, execution witness and traces are served;
6b2. the pool refuses a type `0x06` send before the rule set's time; from it the pool takes one through `eth_sendRawTransaction` (a copy with a broken signature, and one at the next nonce, are refused), the node's payload builder (`engine_forkchoiceUpdatedV3` with attributes, `engine_getPayloadV5`) builds a block that holds it, the block is imported and made the head, and the RPC's transaction, receipt and block are as expected, the same after a restart;
6c. `eth_config` (EIP-7910) answers;
6d. with the node stopped, `re-execute` (through `tests/offline.sh`: a container with no network and no port) runs every stored block, the frame block included, on the node's primitives and EVM;
7. a partial `ostiaMlDsa`, a `time87` without `base87`, a `base87` without `time87`, a `time87` below `time` and an `ostiaFrames` rule set that lacks a key each stop the node, and its log names the field.

Every start in the test goes through `launch.sh` and `network/reth/check.sh`, which fails unless the node runs with peer discovery off and no peers.

CI runs the same test on reth's own image first and requires it to fail.


## Frame transactions (type `0x06`)

`FrameEvmFactory` runs EIP-8141 frame transactions on evm2 from the first rule set of the genesis' `ostiaFrames` (`[{"rev": 1, "time": T, "mldsa65Gas": 66200, "mldsa87Gas": 112600}]` on the first prices; 37,700 and 57,300 on the prices of the release, which a price list in `ostiaMlDsa` starts at the same `T`). Before `T` the registry refuses the type and a
block runs as it always did. There is no fork of evm2: the node owns an evm2 type family whose registry carries the frame handler.

- **One transaction, one journal.** The frames of a transaction run in one evm2 transaction, with a checkpoint for each frame and one for each atomic batch, so that `SSTORE`'s original value, the set of accounts created, the refund counter and
  the deletions are the transaction's. The handler charges each frame's access to its resolved target from the frame's own gas, then the value's balance check and the new-account charge, then a delegation's access, and then dispatches: a protocol
  verifier (a proof frame evaluates it natively; any other frame halts), an active precompile, the default code of an account with no code, or the code. Transient storage is discarded between frames.
- **The approval context is journaled.** `sender_approved` and `payer` live in transient storage of the entry point's address, which no contract can reach as itself, so a revert of any enclosing call or frame discards an `APPROVE` as the EIP says.
- **The claim-only verifier addresses** `0x7713` and `0x7714` are in the precompile provider from `T`, where any call to them halts and they are not warm. `0x14` is served from `time87` as before.
- **The pure context** of a contract verifier is an EVM of its own over no state, whose table halts every instruction the EIP forbids; a `STATICCALL` to an account that is not an active precompile is recorded and fails the verifier.
- **Receipts.** The type `0x06` receipt is its own variant (`[cumulative_gas_used, payer, [[status, [execution, state], logs], ...]]`); the executor's result carries the payer and the frames' own results to the receipt builder.

The activation is read from the genesis, beside `ostiaMlDsa`: `chain_spec_settings` (`src/activation.rs`) reads both, `FrameEvmFactory::from_chain_spec` builds the factory from them, and the node's
executor builder calls the same reader, so a genesis whose `ostiaFrames` is not valid (every `ConfigError` of the core crate) stops the node at its start with a message that names the field.

Two costs are bounded as the EIP's gas needs. A frame transaction is decoded once, when it starts, and the opcodes that read it slice its own bytes (no copy, no second decode), so `TXPARAM`,
`FRAMEPARAM`, `FRAMEDATALOAD` and `FRAMEDATACOPY` cost the same whatever the transaction's size. Transient storage is discarded between frames from a set of the slots `TSTORE` wrote while a
frame transaction ran (nothing is recorded for any other transaction), one journaled write each.

Tests (`cargo test`, in `tests/` and `src/exec/vector_tests.rs`): `primitives.rs` (the database format against reth's stock bytes, the EIP's hash vectors), `frames_exec.rs` (the handler, the opcodes and the verifiers with real ML-DSA-65
and ML-DSA-87 signatures, and where the node's order had differed from the EIP's), `block.rs` (a block through reth's executor over the node's primitives), `differential.rs` (types 0 to 4 on the stock type family and on
the node's, before and after the first rule set, with the six opcodes undefined outside a frame transaction), `cost.rs` (the work of an opcode against its charge), `activation.rs` (the genesis' `ostiaFrames`, each refusal),
`vectors.rs` (the core crate's vector files through the node: the hashes, the receipts, the claims, the decode rows through the envelope and the database row, the static and fee rows through the handler with the rule's name,
the activation rows through the registry and the precompile provider) and `src/exec/vector_tests.rs` (the six instructions over the file's rows, `APPROVE`'s 1,920 included).

## The node on its own primitives

`OstiaNode` is reth's `EthereumNode` with the primitives replaced (`OstiaPrimitives`: the five Ethereum transaction types and type `0x06`, the receipt enum, reth's header and block). It is what `src/main.rs` launches, through
reth's own command line, so `network/reth/launch.sh` starts it with discovery off and no peers, as it started reth, and `network/reth/check.sh` checks it.

| Part | In the node |
|---|---|
| Types | `NodeTypes`: `OstiaPrimitives`, reth's `ChainSpec`, `EthStorage<OstiaTx>`, `OstiaEngineTypes`. The database rows are `Compact` through `Compress` and `Decompress` (the macro reth uses for its own transaction and receipt). |
| EVM | `OstiaFrameExecutorBuilder` builds `OstiaEvmConfig` on `FrameEvmFactory::from_chain_spec`, which reads the genesis' `ostiaMlDsa` and `ostiaFrames` (an invalid field stops the node). `ConfigureEngineEvm<ExecutionData>` reads a payload's block environment, its context and its transactions (a type `0x06` one by the envelope's decoder, its sender from its field). |
| Engine API | `OstiaEngineTypes` (the built payload, the envelopes V1 to V6, the payload to a block and back) and `OstiaEngineValidator` (reth's Ethereum rules, the node's block as the result). The block hash and the transactions' bytes are unchanged by the round trip. |
| Consensus, network | reth's own (`EthBeaconConsensus`, `EthereumNetworkBuilder`) over the node's primitives. |
| RPC | reth's `eth_`, `debug_`, `trace_` and `testing_` over `OstiaNetwork`: a type `0x06` transaction is shown by its fields (`from`, `nonce`, `gas`, the fees, `frames`, `input` with the EIP-2718 bytes; no `v`, `r`, `s`) and its receipt by `payer` and `frameReceipts`, with a `status` of `1` when no frame failed. Types 0 to 4 are shown as reth shows them. |
| Pool | `OstiaPooledTransaction` (reth's `EthPooledTransaction` implements `PoolTransaction` only for its stock transaction) in reth's own pool, with its ordering, blob store and maintenance task. Its pooled form is `OstiaPooledVariant`: reth's own for the stock types (blob transactions with their sidecars), and a frame transaction as it is (its bytes, with its sender from the field). `OstiaValidator` hands the stock types to reth's own validator, which refuses any sender that has code, and a type `0x06` transaction to the rules of `frame_pool.rs`. A frame transaction is never announced to a peer (the node has none). |
| Payload builder | `OstiaPayloadBuilder`: reth's Ethereum payload builder copied over the node's primitives, with the node's built payload (blob sidecars included), under reth's own payload job generator. A frame transaction's reservation (`Anchors::execution_reservation`) counts against the block's gas limit; one that fails to run is left out, and dropped from the pool after three such builds. |

### The pool's rules for a type `0x06` transaction

`frame_pool::admit` applies, in the order of the EIP's acceptance algorithm: the size limit; the activation (before the first rule set's time, or with no `ostiaFrames`, the type is refused as not active) and the chain id; the core crate's static rules; the validation prefix (the proof frames, at most one expiry frame, at most one deploy frame, then `VERIFY(sender, scope 3)`, or `VERIFY(sender, scope 2)` and `VERIFY(payer, scope 1)`, with no atomic flag in it and no `VERIFY` frame after it) and its declared gas (at most `MAX_VERIFY_GAS`, 300,000, the proof frames counted); then the checks that read no state and cost the same for every transaction, before any verifier runs: the block (the reservation against the gas limit, the expiry deadline, `max_fee` against the base fee), the node's own settings (`--txpool.max-tx-gas-limit` on the reservation, `--txpool.minimum-priority-fee` on `max_priority_fee_per_gas`, and `--rpc.txfeecap` on `max_fee` for a transaction sent to this node, which reth enforces for types 0 to 4 only) and a replacement's price; then the proof frames' claims, which read no state, so they come before any state is read, in order, stopping at the first that fails (a proof frame to a verifier that is not a protocol verifier is refused: the pool takes only what it can check in full); the state (the sender's next nonce, the sender has code unless the transaction deploys it, and does not have it when it does, a sponsor has code, the payer's balance covers `max_fee` and the frames' value when it is the sender, the sender's balance covers the value when it is not); the simulation of the validation prefix; and the payers' exposure. The head block's time and base fee are the pool's view of the next block. A claim is verified once for a transaction and a rule set: the simulation, and each later check of the transaction, take it as holding.

- **The simulation** (`exec/validate.rs`) runs the prefix through the node's own frame loop, on the state of one head read only (the sealed header is read first, then the state at that header's hash, and the head's number is kept with the admission), with an inspector that enforces the EIP's trace rules: a frame of the prefix that fails (the deploy frame too), a frame that exits without its `APPROVE`, work above the declared gas, a banned opcode (`GASPRICE`, `BLOCKHASH`, `COINBASE`, `TIMESTAMP` except in the expiry frame, `NUMBER`, `PREVRANDAO`, `GASLIMIT`, `BASEFEE`, `BLOBBASEFEE`, `SLOTNUM`, `GAS` unless a call follows it, `CREATE`, `CREATE2` and `SETDELEGATE` outside the deploy frame, `INVALID`, `SELFDESTRUCT`, `BALANCE`, `SELFBALANCE`, `SSTORE`), a state write except `CREATE` at the sender and `SSTORE` to the sender's storage in the deploy frame, a storage read outside the sender, a call or code read of an address that is neither an existing contract nor a precompile or that delegates (the sender excepted), and a deploy frame that installs no code at the sender. The first rule that is broken ends the run: that frame halts with its gas spent, and every call and create after it fails the same way, so a transaction that breaks a rule costs no more than the work up to it. A failure to read the state is an error of the node, not a refusal of the transaction, and it outranks a rule that was recorded. The loop ends after the last frame of the recognized prefix, which must have succeeded and set the payer with the sender approved (a payer set before that frame, or a last frame that does not set it, refuses the transaction), so no frame after the prefix runs and the work is bounded by the prefix's declared gas; nothing the simulation does is kept. The proof frames' claims of a protocol verifier were checked natively before it (above): the simulation charges a proof frame its limit and does not run the verifier again. A transaction with a deploy frame whose sender already has code is refused before the simulation. It reports the slots of the sender's storage that the prefix read.
- **The payers' exposure** counts the frame transactions the pool holds (read from the pool itself) with the ones the validator has just admitted and the pool does not hold yet, under one lock: a payer with code that is not the sender (a paymaster) is used by one pending transaction at a time, and the pending transactions of an account (the `max_fee` of those it pays for, the value of those it sends) may not ask more than its balance (the transaction that is being replaced is not counted).
- **Replacement** is by `(sender, nonce)`: both `max_fee` and `max_priority_fee_per_gas`, as totals, at least 10 percent higher (the pool's price bump). reth's own comparison is of `max_fee_per_gas`, which for a frame transaction is `max_fee` over its reservation, so `OstiaPooledTransaction` overrides `is_replacement_underpriced` to compare the totals the EIP names; a replacement may name another payer.
- **Revalidation**: the pool keeps, for each frame transaction it admitted, what the admission read (the sender's nonce, code and balance, the payer's balance and code, the slots of the sender's storage that the prefix read, each with its value), the rule set it was checked under and the number of the last head at which it was checked. At each new head (the oldest transaction first) a transaction past its expiry deadline goes without any state read, from an index of the deadlines; one whose reservation no longer fits the block gas limit goes; one that the head did not touch (what it read has the value it had, its rule set is the one in force, and the last sweep saw it) stays with no simulation; any other is admitted again against the head's state and the transactions kept before it (an included transaction, a payer whose balance or code changed, a payer that can no longer cover all that it pays for: the later ones go), without verifying its claims again under the rule set they were verified under. Every transaction is checked again when the head is not the child of the last head seen (a reorganization or a gap) and when the rule set in force changed; one admitted against an older head than the last sweep's, which entered the pool after that sweep ran, is checked again at the next. A check that could not run (the state or the simulation failed) never removes a transaction. A rise of the base fee removes none: the fee budget is a condition of the block that includes the transaction, and reth keeps such a transaction in its base-fee subpool.
- **Pending**: the validator counts a transaction it admitted as pending until the pool holds it (the pool's own view then counts it) or it leaves: the pool's events (taken in, included, replaced, dropped) and each new block release it at once, and an admission that the pool refuses at insert, which reth reports to no listener, is forgotten after a short time. Two sponsored sends in a row for one paymaster are therefore both taken once the first is in a block.
- **Failed builds**: a frame transaction that cannot run when a block is built is left out, counts as a failed build, and is dropped from the pool after 3 of them, both on the payload builder's path and on the `testing_buildBlockV1` path that the builder uses (`OstiaTestingApi`, reth's `TestingApi` copied with that one change). The counts of transactions the pool still holds are never reset: when the table is full, only the counts of transactions the pool no longer holds are forgotten.

What the pool does not do yet: it does not evict by the EIP's order when its limits are reached (reth's own eviction by priority fee applies); the order by nearest expiry waits.

`tests/node_types.rs` tests the assembly (the engine payload with a frame transaction to the block and back, the engine EVM's transactions, the database rows, the pooled transaction, the RPC's shapes), `tests/frame_pool.rs` the pool's rules (the payers' exposure, the replacement's price, the fee settings, revalidation), `tests/prefix_sim.rs` the simulation and its trace rules, `tests/pool_replacement.rs` the replacement through reth's pool, `tests/failed_builds.rs` the count of failed builds, and step 6b of `tests/chain.sh` runs the image on a chain: from the rule set's time
a block holds the ML-DSA-65 send of `tests/frame-send.json`, and the RPC's transaction, receipt and block, the sender's nonce and the app's storage are checked against what this crate's own executor gives, before and after a restart on the same data.
