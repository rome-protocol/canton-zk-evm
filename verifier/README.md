# zk-verifier

This crate checks the wrapped PLONK proof, the proof of a block before the chain moved to the STARK proof (block 138,534 on Ostia TestNet). A STARK proof is checked by the sidecar with ZisK's own verifier (`sidecar/README.md`, "Kinds of key").

Checks the wrapped ZisK proof, a PLONK proof over BN254, in plain Rust. It takes the 1,344-byte form (proof 768 bytes, programVK 32, rootC 32, publicValues 512) and answers yes or no:

```rust
use zk_verifier::{verify, vk};

let accepted: Result<bool, zk_verifier::Error> = verify(&vk::ZISK_1_3_1, &input);
```

`Ok(true)` accepts, `Ok(false)` rejects a well-formed proof that does not check out, and an error means the input is not a proof (wrong length, a number out of range, a point off the curve).

## The verifying key

ZisK 1.2.0 has its own key, so a 1.2.0 proof is refused under the 1.3 key. ZisK 1.3.1 and ZisK 1.3.2 have one key between them: the wrapping circuit did not change, and the sixteen numbers read from the PLONK setup that ZisK 1.3.2 installs are the ones read from 1.3.1's `PlonkVerifier.sol` (upstream's `zisk-contracts/PlonkVerifier.sol` is byte for byte the same at both tags). The crate names the key once for each release, so a caller picks the key by release and does not have to know that two releases share one. What tells a 1.3.1 proof from a 1.3.2 proof is the program key and the root of the final circuit, which the caller pins (the sidecar and the explorer do). The crate exposes:

| Key | Where it comes from |
|---|---|
| `vk::ZISK_1_3_1` | `zisk-contracts/PlonkVerifier.sol` at tag `v1.3.1-alpha` of github.com/0xPolygonHermez/zisk (commit `306a9c934ba4947b1d586d69b67120f8b4c41466`) |
| `vk::ZISK_1_3_2` | the same key, found again in the `PlonkVerifier.sol` that the SNARK setup of ZisK 1.3.2-alpha (commit `1e22630bb7e143c30705a1603ed87cfd3da8c6ec`) installs. The tests check that it is equal to `ZISK_1_3_1` |
| `vk::ZISK_1_4_0` | our own PLONK key for ZisK 1.4.0-alpha (commit `64a1f1664184e76053686745d50c6b9aaa51b034`), read from the `PlonkVerifier.sol` that `prover/build-plonk-key.sh` generates (see below) |

**ZisK 1.4.0 and its PLONK key.** ZisK 1.4.0 publishes no PLONK key: its default final proof is pilfflonk (a 6,752-byte proof with no Rust verifier here), and its setup bundle installs that. We keep the PLONK wrap and its 1,344-byte proof, so the key is built by us: `prover/build-plonk-key.sh` runs ZisK's own `proofman-setup setup-snark --final-snark plonk` on ZisK's published Poseidon1 proving key and the Hermez powers-of-tau file (`ZISK_PTAU_*` in `PINS`), with the Node packages from a lock file and the layout file `state-machines/publics.json` of the ZisK commit. The setup is deterministic: it was run twice on two machines and the five files that matter (`final.zkey`, `final.verkey.json`, `PlonkVerifier.sol`, `vadcop_final.verkey.json`, `recursivef.verkey.json`) are byte for byte the same; their SHA-256 are pinned in `PINS`, and `install.sh` and `prove-one.sh` check them. `vk::ZISK_1_4_0` holds the sixteen numbers of the eight commitments (`Qm`, `Ql`, `Qr`, `Qo`, `Qc`, `S1`, `S2`, `S3`) read from that `PlonkVerifier.sol` (SHA-256 `12a7aef8...9bb1`). Everything else the check uses (the domain 2^24 and its generator, the coset shifts, the G2 points and the field constants) is the same as in the 1.3.x file, and so is `hashPublicValues` (`sha256(programVK || publicValues || rootC) mod r`), so the check is unchanged and only the key differs. `fixtures/zisk-1.4.0/final.verkey.json` is that setup's `final.verkey.json` (a few numbers, public data; its SHA-256 is `ZISK_PLONK_FINAL_VK_SHA256` in `PINS`), and `tests/verkey.rs` checks in every CI run, with no extra file, that the file is the pinned one and that its eight commitments, its domain and generator, its coset shifts and its G2 point are the ones in `vk`. `tests/solidity.rs` compares the key and those constants with the generated Solidity file: `ZK_PLONK_VERIFIER_SOL=<path to PlonkVerifier.sol> cargo test --locked --test solidity -- --ignored` (the file is a generated GPL-3.0 file and is not kept here, so these three tests are ignored unless it is given). A 1.4.0 proof is refused under the 1.3.x key and a 1.3.x proof under the 1.4.0 key.

The root of the final circuit that each release pins (`rootC`) is the `vadcop_final` root in ZisK's own published `zisk-verifykey-<release>.tar.gz` (`vadcop_final.verkey.bin`, four little-endian 64-bit words), for 1.3.1-alpha and for 1.3.2-alpha, so the pins have a second source besides the installed setup.

ZisK 1.3.1 has a soundness advisory that 1.3.2 fixes (see [SECURITY.md](../SECURITY.md)). The 1.3.1 key stays for the blocks that chains proved under 1.3.1, and the 1.3.2 key for those proved under 1.3.2; new proofs are 1.4.0's.

The ZisK 1.2.0 key is in the source too, but only for the tests: it sits behind the `zisk-1-2-0-test-key` feature, which the crate's own dev-dependency switches on. It lets the tests check that a 1.2.0 proof is refused under the 1.3 key and the other way round. A crate that depends on `zk-verifier` does not get it unless it turns the feature on by name.

The curve constants, the domain and the G2 points are the same in all the releases' files.

## Test data

`fixtures/zisk-1.4.0/block1.json` is a real ZisK 1.4.0 proof of the one-transfer block of `prover/fixtures` (block 1 of a throwaway copy of the chain), made on one GPU with our PLONK key; the tests accept it under `ZISK_1_4_0`, refuse it under every earlier key, refuse the 1.2.0, 1.3.1 and 1.3.2 proofs under `ZISK_1_4_0`, and refuse it with any public value, the program key or the root changed.

`fixtures/` also holds proofs of three test blocks (14, 166 and 169) made with ZisK 1.2.0, with ZisK 1.3.1 and with ZisK 1.3.2 (`fixtures/zisk-1.2.0`, `zisk-1.3.1`, `zisk-1.3.2`; the 1.3.2 proofs are of the same blocks, from the same unmodified zisk-eth-client guest at v0.13.1, built against 1.3.2). They are public data: a proof, its program key, the root of the final circuit and its public values. Each proof is accepted under its own release's key and refused under the other's. For 1.3.1 and 1.3.2, which share a key, the tests check that the pins tell them apart: a proof with the other release's program key or root is refused, and so is a proof that is altered. The tests also change proofs in many ways (every single bit of one proof, a negated or missing commitment, another block's data) and check the exact answer for each. `fixtures/SHA256SUMS` lists the checksum of each fixture file; check it with `cd fixtures && sha256sum -c SHA256SUMS`.

```sh
cd verifier             # from the repository root
cargo test
```

Copyright 2026 Rome Protocol. Licensed under the Apache License 2.0.
