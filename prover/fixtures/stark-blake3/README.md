# Blake3 STARKs of three consecutive blocks

Three consecutive blocks of a throwaway chain, each with its proof as a plain STARK in the Blake3 family (the family of the STARK range: `zk-sidecar`'s `1.4.0-stark` key kind), for the sidecar's real-proof tests (`sidecar/tests/stark_real.rs`) and the checks of `tests/fixtures.sh`.

| File | What it is |
|---|---|
| `block<N>.json` | the block, in the format of `../block1.json`: its hash, its header and its transaction list in the block's own encoding |
| `input<N>.bin` | the guest's input for the block, the file `prover/prove-one.sh` takes. It holds the block's header |
| `block<N>.stark` | the plain STARK of the block, as `cargo-zisk remote prove -e <guest ELF> -i input<N>.bin` saves it (no `--plonk`, no `--pilfflonk`, no wrap): 412,800 bytes. It verifies with `cargo-zisk verify -p block<N>.stark` and with `zk-sidecar proof-facts` under the Blake3 pair below. Its last 80 bytes are a trailer, 16 of which the sidecar does not check (see the note on the trailer below) |
| `poseidon1-block1.stark` | **not a Blake3 proof**: the Poseidon1 STARK of block 1, a negative case. It is `prover/fixtures/stark/block1.stark` of pull request #318 at its head `ed1a18e01665e7a3351081a6f48eb2231cbc4804`, byte for byte. The sidecar's STARK check refuses it (`the proof does not verify`) |
| `manifest.json` | the list `sidecar/tests/stark_real.rs` reads: `family`, `zisk`, `programVK` and `rootC` (the Blake3 pair, 64 hex each, as in `../blake3-key.txt`), `guestElfSha256` (`tests/fixtures.sh` compares it with `elf_sha256` of `../blake3-key.txt`, and `tests/prover_static.sh` checks that value against `GUEST_ELF_SHA256` of `PINS`), `otherFamily` (the Poseidon1 negative case), `cases` (one per block with `name`, `proof`, `number`, `blockHash`, `header` and `txs`, hex, copied from `block<N>.json`) and `pinsRecord` |
| `SHA256SUMS` | the SHA-256 of each file |

## Facts

| | |
|---|---|
| ZisK | 1.4.0-alpha at `ZISK_COMMIT` of `PINS` (64a1f166), GPU build, the Blake3 proving key (`ZISK_KEY_FAMILY=blake3`, `prover/install.sh`: the archive checked against `ZISK_BLAKE3_SETUP_SHA256` and all 1,012 files against `prover/zisk-1.4.0-alpha-keys-blake3.sha256`) |
| Guest | the ELF `prover/build-guest.sh` builds, SHA-256 `GUEST_ELF_SHA256` of `PINS` (`2473f2be...3f59`), as built for these proofs |
| `programVK` | `programVK` of `../blake3-key.txt`: `0x05258ce2...1529`, in all three proofs |
| `rootC` | `rootC` of `../blake3-key.txt`: `0xedf3a1f8...cb2d`, the Blake3 `vadcop_final` key |
| Public values | in each proof the block hash is committed in the layout the sidecar accepts (`committed_hash` in `sidecar/src/lib.rs`); `zk-sidecar proof-facts` states for each proof the hash of its block |

| Block | Hash | Transactions | Gas used | Prove time | Proof size | Native verify |
|---|---|---|---|---|---|---|
| 1 | `0xf935ccc6...3c40` | 1 (a plain transfer) | 21,000 | 4.10 s | 412,800 bytes | `cargo-zisk verify`: 2 ms; `zk-sidecar proof-facts`: 3.7 to 4.1 ms |
| 2 | `0xa59f7a8f...0fe5` | 1 (a token transfer) | 91,089 | 4.12 s | 412,800 bytes | `cargo-zisk verify`: 2 ms; `zk-sidecar proof-facts`: 3.7 to 4.0 ms |
| 3 | `0x3c542043...88cd` | 3 (a swap and two plain transfers) | 139,849 | 4.14 s | 412,800 bytes | `cargo-zisk verify`: 2 ms; `zk-sidecar proof-facts`: 3.8 to 4.1 ms |

The full hashes are in the `.json` files. Prove time is the wall time `prover/prove-one.sh` prints for the call to `cargo-zisk remote prove` (one coordinator and one GPU worker, three blocks one after the other, the first of them on a worker that had just started). The `proof-facts` time is the whole process (five runs of each proof on the same machine, 48 vCPU), start-up included.

For comparison, the Poseidon1 STARK of block 1 (`poseidon1-block1.stark`) is 369,776 bytes; each Blake3 STARK is 43,024 bytes larger.

## How they were made

1. The three blocks are those of pull request #318 (`prover/fixtures/stark/block<N>.json`, head `ed1a18e01665e7a3351081a6f48eb2231cbc4804`): the blocks of a throwaway chain (chain id 770101, the guest's own settings, funded throwaway accounts and a test contract; its keys were not kept). The `block<N>.json` here are those files byte for byte. #318 has the block files, not the inputs: the `input<N>.bin` here are the guest's input for those same blocks, each holding the header of its block.
2. On a GPU machine, `ZISK_KEY_FAMILY=blake3 prover/install.sh` installed the release and the Blake3 key, `prover/build-guest.sh` built the guest (its ELF equals `GUEST_ELF_SHA256`, and its program key under the Blake3 key equals `programVK` of `../blake3-key.txt`), and `prover/start.sh` started the coordinator and the worker (`CZE_PROVER_SNARK=0`).
3. For each block in order: `CZE_PROOF_KIND=stark prover/prove-one.sh input<N>.bin out<N>` (no wrap; the script refuses a wrapped proof, and verifies the STARK with `cargo-zisk verify`).
4. `zk-sidecar proof-facts block<N>.stark --key <programVK>:<rootC>:1.4.0-stark` (built from `sidecar/` at the same commit) states the program key, the root and the block hash of each proof.

## Notes

- **A STARK is not a function of the block.** Each proving job draws its own random seed, so another proof of the same block is a different valid proof; these files are one proof each, and `SHA256SUMS` has the hashes of these bytes.
- **The last 80 bytes of each `.stark` file are a trailer, and 16 of them are checked.** The file is ZisK's flat layout: the publics, the proof, then a trailer of the `vadcop_final` key the producer claims (4 words, here `rootC`; bytes -80 to -49 from the end), a hash tag (-48 to -41), the proving job's seed (4 words; -40 to -9) and the `ZISKSEED` tag (-8 to -1). Measured by changing one byte at a time: a changed byte of the claimed key or of the seed gives the same `zk-sidecar proof-facts` answer (program key, root and block hash), so `sidecar/tests/stark_real.rs` does not refuse it, because the sidecar never reads the claimed key (it verifies under its own compiled key) and strips the seed before the check; a changed byte of the hash tag or of the `ZISKSEED` tag is refused (`no the proof does not verify`), and `stark_real.rs` fails on it. A changed byte of the proof itself, its publics or its STARK, is refused. `SHA256SUMS` pins the whole file, trailer included, and `tests/fixtures.sh` checks it.
- The three blocks are consecutive, so a test can place a switch between two of them and use one block's proof for another block.
- These proofs belong to this chain only: its block hashes are not any other chain's.
