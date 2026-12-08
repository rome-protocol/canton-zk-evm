# guest

The EVM program that gets proven: a stateless reth block validator for the ZisK zkVM.

## Where it comes from

This is a copy of part of [zisk-eth-client](https://github.com/0xPolygonHermez/zisk-eth-client), tag `v0.14.0` (commit `dfa27ff2e3544fb3c7467499415830d20de2218d`, the one in `PINS`). The guest is built against ZisK 1.4.0-alpha: `ziskos` and `zisk-zkvm-interface` in `Cargo.toml` and `bin/guests/stateless-validator-reth/Cargo.toml` are at that release, and the lock file is rebuilt for it. Going from v0.13.1 to v0.14.0 changed nothing in the three folders copied here (`crates/clients/reth/guest`, `crates/common/guest-common`, `bin/guests/stateless-validator-reth/src`): only the ZisK crate versions, the workspace version (0.10.0 to 0.14.0) and the lock differ, and the two marked changes below apply as they were, so the rules hash is unchanged (it is the hash of the chain config, which this change does not touch; `guest/fixtures/rules-hash.txt` still holds it and `prover/build-guest.sh` prints it). This copy follows the release in `PINS`. Changing the release changes the guest's ELF and so its program key: a block proven by this guest under 1.3.1 and one under 1.3.2 have different program keys. Upstream's code here is licensed under Apache-2.0 or MIT, at your option; the two licence files, `LICENSE-APACHE` and `LICENSE-MIT`, are upstream's and stay with the code. `rules/`, `fixtures/`, this README, `crates/clients/reth/guest/src/mldsa.rs`, the trimmed `Cargo.toml`, the three changes marked `canton-zk-evm change` and the added lockfile entries are Rome Protocol's, under the repository's [LICENSE](../LICENSE); see [NOTICE](../NOTICE).

Only what is needed to build the reth guest is here:

| Path here | Same path upstream |
|---|---|
| `bin/guests/stateless-validator-reth/` (without its ELF and test inputs) | the same |
| `crates/clients/reth/guest/` | the same |
| `crates/common/guest-common/` | the same |
| `Cargo.toml` | the workspace `Cargo.toml`, cut down to those crates and the dependencies they use |

## What was changed

The guest has three marked changes, each labelled `canton-zk-evm change` in the code:

- `crates/clients/reth/guest/src/run.rs` calls `cze_rules::check` right after it reads the chain config from the input, and the guest stops with an error if the config is not this chain's.
- `crates/clients/reth/guest/Cargo.toml` adds the `cze-rules` dependency, and the `ostia-mldsa` and `alloy-evm` dependencies of the third change.
- `crates/clients/reth/guest/src/validation.rs` builds the EVM config with `EthEvmConfig::new_with_evm_factory(chain_spec, OstiaGuestFactory::new(settings))` in place of `EthEvmConfig::new(chain_spec)`. The factory, in the new file `src/mldsa.rs`, wraps the stock Ethereum factory and adds the ML-DSA precompiles 0x12 (ML-DSA-44), 0x13 (ML-DSA-65) and 0x14 (ML-DSA-87) that the crate's `serves` says the block has: 0x12 and 0x13 when the block's time (`block_env.timestamp`, not its number) is at or after the chain config's `ostiaMlDsa.time`, 0x14 when it is at or after `ostiaMlDsa.time87`. With no `ostiaMlDsa` in the config, or before its time, the EVM is the stock one: an address that is not served is a plain cold account. The check, the gas and the output are the `ostia-mldsa` crate's, which the node uses too; the guest holds none of them. `alloy-evm` is the crates.io package `reth-evm-ethereum` builds its EVM with (not the ZisK-patched copy the guest's own `Cargo.toml` lists).

`ostia-mldsa` is the crate in `mldsa/` (`../mldsa` of this folder, tag `ostia-mldsa-v0.1.0`; its README says what it does), used by path from the reth guest and from `rules/` (which reads `ostiaMlDsa` with the crate's own parser, feature `config`). The node uses the same folder. Its libcrux-ml-dsa 0.0.12 is built on the portable path only. The RISC-V guest has no SIMD code to turn on, but libcrux's `build.rs` turns it on for x86_64 and aarch64 (a compiler cfg, which `cargo tree` does not show) unless `LIBCRUX_DISABLE_SIMD128=1` and `LIBCRUX_DISABLE_SIMD256=1` are set, so the native tests and the node's image set them, and a CI step reads the build scripts' output (`prover/check-libcrux-portable.sh`) and fails if any of them turned SIMD code on. A second step lists the features of `libcrux-ml-dsa`, `libcrux-sha3` and `libcrux-intrinsics` in this guest's dependency tree and fails if `simd128` or `simd256` is on (Cargo unifies features across the tree, so any one dependency could turn them on). `prover/check-mldsa-lock.sh` (run by `prover/build-guest.sh` and CI) refuses a lock that holds a stand-in `ostia-mldsa 0.0.0`, and any `libcrux-*` package whose version or checksum differs from the crate's own lock or the node's. The adapter's tests replay the crate's `vectors/mldsa.json` (its SHA-256 is `MLDSA_VECTORS_SHA256` in `PINS`) through the call the precompile makes.

The lockfile `bin/guests/stateless-validator-reth/Cargo.lock` is changed too. It is upstream's v0.14.0 lock with additions that upstream's does not have, the `cze-rules` and `ostia-mldsa` packages, the packages of the `ostia-mldsa` crate's own dependencies (libcrux-ml-dsa and the `libcrux-*`, `hax-lib*` and other crates it pulls in), the `cze-rules`, `alloy-evm`, `ostia-mldsa`, `serde_json` and `sha2` lines in the reth guest's dependencies, serde_json 1.0.150 to 1.0.154 (the crate pins it), and with five security updates that `cargo update -p crossbeam-epoch` and `cargo update -p zstd` made to it (`cargo audit` on the upstream lock reported seven vulnerabilities): crossbeam-epoch 0.9.18 to 0.9.21 (RUSTSEC-2026-0204), zstd 0.13.3 to 0.13.5 (RUSTSEC-2026-0391), zstd-safe 7.2.4 to 7.4.1 (RUSTSEC-2026-0398 and RUSTSEC-2026-0403) and zstd-sys 2.0.16 to 2.1.3 (RUSTSEC-2026-0410). Two remain because no release of the same major version fixes them: crypto-bigint 0.5.5 (RUSTSEC-2026-0387, timing, through `elliptic-curve` 0.13 of `k256`) and tracing-subscriber 0.2.25 (RUSTSEC-2025-0055, through `ark-relations`). Both would need a new major version of a crate the upstream guest depends on, so they stay until upstream moves. The updates are in the same build as the ZisK 1.4.0 move so that the programVK changes once. The file carries no marking of its own; this README and [NOTICE](../NOTICE) record the changes.

Upstream's guest accepts the chain config supplied in the input. This guest accepts only the chain id of the genesis file it was built from, with every fork from genesis up to Osaka, the `config` of that file (default `network/genesis.json`, chain id 770101, DevNet's; `network/genesis-770102.json` is TestNet's, the same settings under chain id 770102, so `prover/build-guest.sh network/genesis-770102.json` builds TestNet's guest, with its own programVK and rulesHash). The chain id constant is read from that file when the guest is compiled, so a DevNet build is the same program as before. The check is part of the program, so the programVK identifies a program that rejects blocks under any other rules.

The copy leaves out upstream's `.cargo/config.toml`, and with it the `rustflags` that file sets. So the ELF is built with only the flags `cargo-zisk build` adds itself, plus the path mappings described under "Building". Building it with upstream's flags would give a different ELF and a different programVK.

## The rules

`rules/` is the small crate that holds the chain config and the check. It builds and tests on its own (`cd rules && cargo test`), with none of the guest's dependencies.

Any edit to `network/genesis.json` changes the programVK. The genesis starts Osaka at time 0 (`osakaTime`, with an `osaka` entry in `blobSchedule` that has Prague's values), so a new chain runs Osaka from its first block; Osaka adds no field to the genesis header, so the genesis block hash is the one the Prague-only file gave.

A chain that starts Osaka at a later time T builds its own guest: `prover/build-guest.sh path/to/genesis.json` copies that file in place of `network/genesis.json`, builds from it and prints that guest's programVK and rulesHash. With no argument it uses `network/genesis.json`. Once a programVK is published, treat that file as fixed.

**`ostiaMlDsa`** is an optional object in the genesis `config`: `{"time": <block time>, "base44": <gas>, "base65": <gas>, "perWord": <gas>}`, all four whole numbers or none, and `"time87"` and `"base87"` for ML-DSA-87, together or neither, with `time87` not below `time` (anything else, and any other key, stops the guest build and the guest). It sets when the ML-DSA precompiles start and what they cost. It is a setting of the chain config like the fork times, so it is part of the canonical encoding and the rulesHash and, through the compiled-in genesis, of the ELF. `network/genesis.json` and `network/genesis-770102.json` have none, so their rulesHash and the guest's behaviour on them are unchanged; a chain that wants the precompiles builds its guest from its genesis with the field (`prover/build-guest.sh path/to/genesis.json`).

**rulesHash** is the SHA-256 of the canonical encoding of the chain config: the config as JSON written by `alloy-genesis`, with the keys of every object in byte order and no spaces. `guest/fixtures/rules-hash.txt` records it. `prover/build-guest.sh` prints it next to the ELF's SHA-256, programVK and rootC.

## Building

`prover/build-guest.sh` builds the guest ELF with the ZisK toolchain. The supplied installer, `prover/install.sh`, targets Linux x86-64 with `apt`, `sudo`, an installed NVIDIA driver and about 100 GB of free disk. It installs system packages and changes memory-lock limits. See [docs/METRICS.md](../docs/METRICS.md#the-machine) for the tested hardware and memory measurements. Minimum GPU memory for the whole prover is not established here.

### The build runs in one fixed folder

The programVK identifies the ELF. Reproducing the key requires an identical ELF. In a plain build, rustc embeds the paths it sees in the ELF. Cargo also hashes each path dependency's absolute path into the crate's metadata; `--remap-path-prefix` does not change that hash. Building the same sources in different folders can therefore produce different ELFs and programVKs.

`prover/build-guest.sh` builds in a fixed folder with these steps:

- empties `/tmp/cze-guest-build` and copies `guest/` (without any `target` folder) and the genesis file into it, keeping their layout, because the rules crate includes the genesis file by a relative path (as `network/genesis.json`; the file is the repository's, or the one named on the command line, see below);
- builds there, with `CARGO_HOME` and `CARGO_TARGET_DIR` set to folders inside it;
- drops the compiler settings of the caller (`RUSTFLAGS`, `CARGO_ENCODED_RUSTFLAGS`, `CARGO_BUILD_RUSTFLAGS`, `CARGO_TARGET_*_RUSTFLAGS`, `CARGO_PROFILE_*`, `CARGO_TARGET_DIR`), which would change the ELF;
- passes `--remap-path-prefix` for the build folders, `RUSTUP_HOME`, the ZisK folder and the home folder, so rustc writes fixed names (`/build/src`, `/build/cargo` and so on) in their place;
- stops, without printing a programVK, if the build changed `Cargo.lock`, or if the finished ELF still mentions one of those folders or the source folder.

The check on the ELF is there because a remapping covers the paths rustc writes itself, not every way a crate can embed a path (`env!("CARGO_MANIFEST_DIR")`, for one). It only finds a build path that is written into the ELF; a difference that leaves no path in it passes the check. Run one build at a time, because they share the folder.

**Confirmed on real ZisK.** On 2026-10-04 two fresh checkouts of the same commit at different source paths were built sequentially under one user on one GPU machine, each with its own prover state folder, for the guest that stopped at Prague. Both produced the same programVK and a byte-identical ELF; rootC and the rules hash matched, and the builds took 133 s and 126 s. On 2026-10-26 the guest with Osaka from genesis was built the same way on a fresh machine from a fresh clone, and gave programVK `0xdbe132ed93824452dc2466618977d8825653b829576a384f1b6e4367bca00688`, the one recorded for it earlier, with a byte-identical ELF (SHA-256 `bf067676867a5b6b6d26ee11087c256dcab3b8bb968333393c235a1b7f626011`) and rootC `0xc3f12b9f8707c6a1e96df2bf6702c2ebdfbafedabeac654644a380befe091ac4`. On real ZisK, `cargo-zisk build` writes the ELF under the package's own `target` folder, outside `CARGO_TARGET_DIR`; the script finds it there. Reproducibility for another user or machine requires reproducing the recorded programVK there.

**The record in `prover/fixtures/session.txt` is from the build before the ML-DSA change (the guest's third marked change), so its programVK, ELF hash and rules hash are not those of the guest built from this source; record them again after the final build.** It contains the programVK, the ELF's SHA-256, rootC, the rules hash and a one-transfer block's proof and details, recorded on 2026-10-26. The block was made on a local chain that runs Osaka from genesis, and its proof was checked with `cargo-zisk`. A second block on such a chain, holding a P256VERIFY call (`0x100`), the CLZ opcode and modexp calls on both sides of the 1,024-byte limit, was also proved and checked. The guest refuses an input whose chain config is another chain id, or the same chain without `osakaTime`.

**ELF hashes of the guest with the core crate** (2026-12-06, the source of the change that put `guest/mldsa` in the guest; ZisK 1.4.0-alpha, the toolchain in `PINS`; each from two builds in separate folders on the build machine through `prover/build-guest.sh`'s steps, with equal results and no build path in the ELF; the lock did not change):

| Genesis | elf_sha256 | rulesHash |
|---|---|---|
| `network/genesis.json` (no `ostiaMlDsa`) | `45d25aafa62fb6989140dc2d19143090dd781bf5442a29b04050fbf871bd3658` | `4f695c4d6399408ba9966b86bf0bafdb0b3251c0df10aa432eb7dfd32a126211` (`fixtures/rules-hash.txt`, unchanged) |
| the same with `"ostiaMlDsa": {"time": 4102444800, "base44": 39168, "base65": 65720, "perWord": 42}` | `288981cdecb2f0378c28b1db3df3a5694749f31b1566c5444fc57d6fa3d9a5ee` | `2c557632fcdc8a8931efda98ebe6943af7b86759812d4034fedcdb54b6a5f5e3` |

The program keys come from the ROM setup (`build-guest.sh`'s last step), which these builds did not run; and `GUEST_ELF_SHA256` and the program keys in `PINS`, with the records that carry them, stay those of the guest from before the ML-DSA change (a note in `PINS` says so). A chain that activates the precompiles builds its own guest from its own genesis and records its own keys. Ostia TestNet is such a chain: it runs a guest built that way, and its precompiles are live since 13:42:00 UTC on 7 December 2026.

`tests/guest-repro.sh` runs the real script against stand-ins for the ZisK tools. It shows that the script builds in the fixed folder on a fresh copy of the sources, with fixed `CARGO_HOME` and `CARGO_TARGET_DIR`, and that with those stand-ins three different source folders give the same ELF. It cannot show that a real ZisK build does the same.
