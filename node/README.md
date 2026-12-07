# The Ostia node

reth v2.11.0 (commit `b9abbcc1`) with one change: from a block time that the genesis names, the EVM serves the ML-DSA precompiles, ML-DSA-44 at `0x12` and
ML-DSA-65 at `0x13` ([EIP-8355](https://eips.ethereum.org/EIPS/eip-8355) layout). Everything else is stock reth: the command line, the RPC, the Engine API. The
image replaces reth's own: the binary is at the same path and takes the same arguments, so `network/reth/launch.sh` starts it as it starts reth, with the same
discovery-off flags and the same refusals (`tests/refuses_missing_flag.sh`, `network/reth/check.sh`).

Ostia TestNet runs this node. The precompiles have been live there since 13:42:00 UTC on 7 December 2026; `RETH_IMAGE` in `PINS` is the image by digest. See [docs.rome.builders](https://docs.rome.builders/canton-zk-evm/quantum-safety) for the long explanation.

## What is in it

| File | What |
|---|---|
| `src/main.rs` | reth's own `main` (`bin/reth/src/main.rs`), with the node's executor replaced by `OstiaExecutorBuilder`. |
| `src/evm.rs` | `OstiaEvmFactory`: wraps `RethEvmFactory` and, in `configure_evm`, swaps the precompile provider when the block's time is at least the genesis' `ostiaMlDsa.time`. `OstiaExecutorBuilder` reads that setting. |
| `../guest/mldsa/` | The ML-DSA core crate (the EIP-8355 input, the gas, the check and the activation rule), a path dependency; the node, the guest and the vectors file are all this one crate. |
| `Dockerfile` | Builds the image from `Cargo.lock` on the two base images that `PINS` pins (`NODE_BUILD_IMAGE`, `NODE_RUNTIME_IMAGE`), from the repository root (`docker build -f node/Dockerfile .`: the crate is outside `node/`). It sets `LIBCRUX_DISABLE_SIMD128=1` and `LIBCRUX_DISABLE_SIMD256=1`, so that libcrux runs its portable code, as in the guest; the `features` stage fails if a build script turned SIMD code on. |
| `tests/chain.sh` | The image on a local chain (see below). `tests/probe.py` is the probe contract it calls. |
| `../.github/workflows/node.yml` | The image is built and tested in CI only. |

## How the switch reaches the EVM

evm2 chooses a precompile set from the specification alone, before the block is in hand (`EvmFactory::precompiles(spec)`), so the factory leaves that set stock.
`EvmFactory::configure_evm` runs once the EVM holds its block: when `block.timestamp >= ostiaMlDsa.time` it replaces the provider with one that holds the stock set
(behind the same kind of result cache reth uses) and serves `0x12` and `0x13` itself, calling the core crate's `run` and nothing else. The two addresses are in
the warm set from that block on. Before it the EVM is the stock one: the two addresses are plain, cold accounts. Nothing in reth is patched.

The settings are values of the genesis: `config.ostiaMlDsa = {"time": T, "base44": 39168, "base65": 65720, "perWord": 42}`. All four keys or none: a partial
object, an unknown key or a value that is not an unsigned 64-bit number stops the node at its start. Adding the field to a genesis does not change the
genesis hash, so a node restarts with it on old data and keeps its head (`tests/chain.sh`, step 2).

Two limits, both reth's: the swap is made when the EVM is built, so a merged "big block" that crosses T inside one EVM keeps the set it started with (the Ostia
node builds none); and the evm2 JIT is refused at start (`--jit`), because jitted bytecode has no place in a consensus node.

## The chain test

`tests/chain.sh` needs Docker, curl, jq and Python with `demo/requirements.txt`. `OSTIA_NODE_IMAGE=<image> node/tests/chain.sh`:

1. a chain with no `ostiaMlDsa`: `0x12`, `0x13` and `0x14` are plain accounts (a call succeeds, returns nothing, costs what a call to `0x15` costs);
2. the field is added and the node restarts on the old data through `launch.sh` (`CZE_PERSIST=1 CZE_RESUME=1`): the head and the genesis hash are the same;
3. a block at T-1: still stock, in a call and in a transaction;
4. a block at T: every vector of the core crate's file gives its word, the call costs exactly the vector's gas plus the warm access, the least gas that passes is the
   vector's gas (one less fails), `0x14` is not served, and a transaction in that block gets the same answer;
5. a partial `ostiaMlDsa` stops the node and its log names the field.

CI runs the same test on reth's own image first and requires it to fail.
