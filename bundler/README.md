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
| `test/run.sh`, `test/tracer.test.mjs` | The tests. |

## Tests

```
bundler/test/run.sh
```

It needs git, docker and network. It checks the settings, builds Rundler's tracer from its own `yarn.lock` twice (with the patch and without it, as the control) in the pinned Node image, type-checks both, and runs `tracer.test.mjs` against both:

- the patched tracer lets a validation call to 0x12 and 0x13 pass, by `STATICCALL` and by `CALL`;
- it still refuses 0x00, 0x14, 0x15, 0x20, 0xff, 0x101, 0x1000 and 0xffff as forbidden precompiles (the rule Rundler applies to what the tracer records: an address under 0x10000 with no code);
- its allowed set is exactly 0x01 to 0x13 and 0x100;
- the control, without the patch, refuses 0x12 and 0x13, and the two differ only by 0x0a to 0x13.

The tracer is run against a stand-in for the node's tracer interface, not on reth. That the whole tracer runs on reth's JS tracer inside Rundler's 10 s limit is checked on the local network, once the EntryPoint is deployed.

## Run

```
bundler/build.sh                       # image ostia-rundler:v0.11.0-ostia
docker run --rm --network host --env-file bundler/config/ostia.env \
  -e SIGNER_PRIVATE_KEYS=<keys from the secret store> \
  -v "$PWD/bundler/config:/etc/rundler:ro" ostia-rundler:v0.11.0-ostia node
```

- **Senders.** Each builder is one sender. `NUM_BUILDERS_V0_9` builders need that many keys in `SIGNER_PRIVATE_KEYS`; the keys are EOAs that hold gas only. (Rundler `v0.11.0` has no `--num_signers` flag; one builder is one sender.)
- **EntryPoint.** `entry_point_address_v0_9` in `config/ostia-chain.toml` is the address Rundler expects, `0x433709009B8330FDa32311DF1C2AFA402eD8D009`. After the deploy, check the code hash at it; if the EntryPoint is elsewhere, change that one line.
- **reth.** Rundler traces with `debug_traceCall` and a JS tracer on `http://127.0.0.1:8545`. reth serves `debug` there only once the node's local HTTP set includes it.

## Not here yet

- The rule that drops an operation the builder left out (read its state and reason from the explorer, take nothing from that account for the builder's cool-down, replace the sender's waiting transaction with a self-transfer at a higher fee). Rundler has no setting for it; it is our own code and goes in its own change.
- The v0.6 tracer is not patched; only EntryPoint v0.9 is served.
- A run against a deployed EntryPoint and an account with our validator.

## Licence

Rundler's library crates are LGPL-3.0 and its binary GPL-3.0 (`COPYING`, `COPYING.lesser` in its repository). The patch changes a file of the LGPL crate and is under that licence. This repository holds no Rundler source and no binary: only the patch and the recipe that fetches and builds the pinned release. See `NOTICE`.
