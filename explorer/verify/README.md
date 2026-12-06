# explorer/verify

The check a confirmer's sidecar runs on a block, built for WebAssembly, for the explorer's Verify button to run in the visitor's browser. It is built in two files from one source: the **PLONK module** (`zk_explorer_verify.wasm`), which is the PLONK check alone and what a block that is not in a STARK range downloads, and the **STARK module** (`zk_explorer_verify_stark.wasm`, the `stark` feature), which also holds the STARK check and is loaded only for a block of a STARK range.

`zk_sidecar::verify` is that check. It runs the PLONK check from the `verifier` crate, reads the block hash the proof commits to, and checks the header and the transactions against it. It uses no network and no clock. This crate builds it unchanged and adds a plain C interface to it, so the build needs only Rust's `wasm32-unknown-unknown` target, with no wasm-bindgen and no other tool. It depends on the sidecar crate by path and does not turn on the sidecar's test feature, so nothing here can replace the proof check.

## Build

From the repository root:

```sh
cd explorer/verify
rustup target add wasm32-unknown-unknown
cargo build --locked --release --target wasm32-unknown-unknown
```

The file is `target/wasm32-unknown-unknown/release/zk_explorer_verify.wasm`: the PLONK module (the default build). `cargo build --locked --release --target wasm32-unknown-unknown --features stark` builds the STARK module, to the same file name, so build one and copy it before the other. `build.sh` (or `npm run build:verify` in `explorer/`) does both and copies the files to `explorer/public/verify/` under their two names, where the explorer's build takes them from to serve them as `/verify/zk_explorer_verify.wasm` and `/verify/zk_explorer_verify_stark.wasm`.

The STARK check brings ZisK's verifier with its verifying keys compiled in, which is most of the STARK module's size, so it is a file of its own: the PLONK module is about what the module was before the STARK check existed (174,137 bytes then), and a PLONK block's Verify downloads no more than it did. Sizes as built (raw, gzip level 9, brotli; the exact size depends on the build folder because panic messages include source paths): the PLONK module 174,422 bytes, 61,987 gzipped, 50,987 with brotli (it was 174,137, 61,902 and 50,981 before the STARK check existed); the STARK module 5,442,321 bytes, 768,874 gzipped, 443,608 with brotli. The one module that held both, as it was before the split, was 5,443,011 bytes, 769,099 gzipped, 443,334 with brotli, and every Verify press downloaded it. The `stark` feature is the whole difference between the two builds: without it `verify_block` answers release byte 3 with `no the STARK check is not in this module`, and `verify_keys` and `verify_fold` are not exported; the compiler leaves the STARK verifier out because nothing reaches it. `src/verify/module-size.test.ts` bounds the real built sizes in CI and checks that the PLONK module exports exactly `memory`, `alloc`, `dealloc`, `verify_block` and `answer_ptr`. How much of a file a visitor downloads depends on the compression of the server in front of the explorer, which this repository does not set; the compressed sizes above are what such a server would send.

In Node's WebAssembly (V8) on GitHub's CI runners, one check took 8 to 32 ms. The timed check verifies the recorded proof, then refuses a header that does not match it. A STARK block's check (a 412,800-byte Blake3 STARK of this chain's program, the module already loaded) took 126 ms for the first of three blocks and 28 and 33 ms for the other two in the same place. No test here runs the module in a browser yet, so this README does not say how long it takes in one. The Verify panel measures that on each visitor's machine, with the browser's own clock, and shows it after each run. It says the file's size before the first press.

## The interface

The modules import nothing. Both export `memory`, `alloc`, `dealloc`, `verify_block` and `answer_ptr`; the STARK module also exports `verify_fold` and `verify_keys` (marked below):

| Export | What it does |
|---|---|
| `alloc(len)` | Returns the address of `len` bytes of room for the caller's input |
| `dealloc(ptr, len)` | Gives that room back |
| `verify_block(pins, line, line_len, proof, proof_len)` | `pins` is 65 bytes: the program key, then the ZisK release root, then the release byte: 0 is ZisK 1.3.1 PLONK, 1 is 1.3.2 PLONK, 2 is 1.4.0 PLONK, **3 is the plain STARK on 1.4.0**; any other byte is answered with `no unknown ZisK release`. The release picks the key the proof is checked under. For a PLONK release, `line` is `proofHex,headerHex,txsHex` as text and `proof_len` is 0 (a proof passed apart for a PLONK release is `no malformed input`). For release byte 3 the proof (the bytes of the block's STARK, at most 1 MiB) is **passed apart from the line**, at `proof` for `proof_len` bytes, and `line` is `headerHex,txsHex`; the answer is the sidecar's `verify3` for one STARK key valid for every block (the sidecar's list of one kind with no range), and with no proof it is `no the proof is not available`. Returns the length of the answer. A caller that passes only the first three arguments (`proof_len` 0) is a PLONK caller as before. In the PLONK module release byte 3 is answered with `no the STARK check is not in this module` |
| `verify_fold(pins, fold_root, proof, proof_len, line, line_len)` (STARK module) | A fold of a window of blocks, **through its own export, with the leaf pins and the fold root apart**: `pins` is the 65 bytes of `verify_block` with release byte 3 (the program key and root of the STARK range the window lies in; any other release byte is refused), `fold_root` is the 32 bytes of the fold circuit's verifying key, `proof` is the folded STARK (at most 1 MiB) and `line` is the window as text, `first,count,hashes`: the window's first block and its block count in decimal, then the `count` block hashes as 64 lowercase hex digits each, in order. The two keys are held to the sidecar's list rules (a fold range lies inside one STARK range with the same keys), both ranges every block, and the answer is the sidecar's `verifyFold` for that list: `ok <programVK> <rootC> <foldRoot> <first> <count>` or `no` and the reason (a block's own proof is `no a block proof is not accepted as a folded proof`, bytes that are not a fold `no the proof does not verify`, a line that is not `first,count,hashes` with `count` hashes `no malformed input`; with no proof, `no the proof is not available`). The chain id of the sidecar's line is not used by the check and is zero here |
| `verify_keys(keys, keys_len, proof, proof_len, line, line_len)` (STARK module) | The check by key ranges, for a block proven with the plain STARK and for the sidecar's refusals by kind. `keys` is a list of 81-byte keys: the program key (32), the ZisK release root (32), a kind byte (0 is PLONK on ZisK 1.3.1, 1 PLONK on 1.3.2, 2 PLONK on 1.4.0, 3 the plain STARK on 1.4.0; any other byte is answered with `no unknown ZisK release`), the first block of the key's range and the block it ends before, 8 bytes little-endian each (an end of 2^64-1 is no end). The list is held to the sidecar's own rules (`Config::with_keys`: no overlapping leaf ranges, a list of more than one kind gives every key a range, and so on), and a list it refuses is answered with its reason. With `proof_len` 0, `line` is `proofHex,headerHex,txsHex` and the answer is `verify`'s, so a PLONK proof for a block in a STARK range is `no a PLONK proof is not accepted for a block in a STARK range`. With a proof (a block's STARK, at most 1 MiB), `line` is `headerHex,txsHex` and the answer is the sidecar's `verify3` for a source that holds that proof under its own SHA-256: the STARK is checked by ZisK's own verifier in the Blake3 family, under the root the key names, and a STARK of a block before the range is `no a plain proof is not accepted for a block in a PLONK range`. `verify_block` takes one STARK key valid for every block (release byte 3); this export takes the ranges |
| `answer_ptr()` | The address of the answer's bytes. It stays until the next call |

The answer is the sidecar's own: `ok` and ten facts, or `no` and the reason. The reasons are listed in [sidecar/README.md](../../sidecar/README.md). Bytes that are not text get `no malformed input`.

The loader that calls these is `explorer/src/verify/verifier.ts`. The panel that shows the result is `explorer/src/verify/VerifyPanel.tsx`.

## Keeping the lockfiles together

The module is built with this crate's `Cargo.lock`, and the confirmers' sidecar with `sidecar/Cargo.lock`. `check-lock-versions.sh` fails when a crate that is in both is locked at different versions, so the check in the browser is built from the same crate versions as the one the sidecars run. CI runs it in the `verify-wasm` job. To fix a difference, move one lockfile to the other's version with `cargo update --precise`.

## Tests

From the repository root:

```sh
cd explorer/verify
cargo test --locked                    # the PLONK module: tests/plonk_module.rs
cargo test --locked --features stark   # the STARK module: tests/verify.rs, and the PLONK cases against the sidecar
```

They check that the export answers exactly as the sidecar's `verify` does, on the recorded session proof (`prover/fixtures/wrapped-proof.hex`) and on a real block that is not its own:

- with the proof and a header that is not its block's, the proof half passes and the answer is `no the header does not hash to the proven block hash`;
- with one proof byte flipped, `no the proof does not verify`;
- with other pins, `no the proof was made by another program or ZisK release`;
- with a proof of the wrong length, and with lines that are not well formed, the sidecar's own answers;
- through the exported functions, the same answers as the plain call.

The key list is tested on the same proof with the same program key and root on both sides of a switch: a real PLONK proof of block 1 passes in a PLONK range and is refused in a STARK range, with the sidecar's own words, and the module answers the sidecar's `verify` exactly for the same list (the same for `verify3`, on real STARKs, is in the tests below). The wrapped proof (raw and as hex text), bytes that are not a STARK and a proof longer than a proof may be are refused where a STARK is wanted. The tests with a real Blake3 STARK of the chain's program run in CI, on the fixtures of `prover/fixtures/stark-blake3/` (three consecutive blocks and a Poseidon1 STARK of block 1; `SIDECAR_STARK_FIXTURES` names another folder of the same shape, as for the sidecar's real-proof tests): a STARK passes in its range with its own block hash and number, and the answer is the sidecar's `verify3` for the same list and proof; the STARK of a block before the range is refused; a changed proof, another block's header and other pins are refused; and the Poseidon1 STARK is refused (`cargo test --features stark --test verify`; the same cases through the built STARK module are in `explorer/src/verify/verifier.test.ts`). A missing fixture folder fails these tests; it is not a skip. ZisK's own test STARKs (the ones `sidecar/tests/stark_check.rs` reads from `zisk-verifier`'s `tests/fixtures`) run through the built STARK module in CI (`explorer/src/verify/verifier.test.ts`, with `ZISK_VERIFIER_FIXTURES` naming the folder): the Blake3 `fib_mod` leaf goes through the whole Blake3 check in WebAssembly and ends in the refusal of its program key, and the Poseidon1 leaf, the other families' and the compressed ones are refused. They are not blocks of this chain; the chain's own STARKs are the tests above.

The fold export is tested against the sidecar's own refusals: bytes that are not a proof, no proof, a window line that is not `first,count,hashes` with `count` hashes, fewer than two blocks, a leaf pin that is not release byte 3, and a real block's STARK from the fixtures above, which the fold check refuses by name as a leaf proof and not a fold. A real fold of live blocks (a Blake3 fold, from the first GPU run of the fold circuit) is not in the tree yet: `a_real_fold_passes_through_the_export_and_a_changed_hash_does_not` reads one from `ZK_FOLD_REAL` (the folder `fold/tests/real_fold.rs` describes) and is ignored until then, as the sidecar's `tests/fold_real.rs` is.

The full pass is tested on the real ZisK 1.4.0 proof of block 1 with that block's own header and transactions (`prover/fixtures/block1.json`): the answer is `ok` and the block's ten facts, from the plain call, from the exported functions and from the sidecar's `verify`. CI also builds the module and asks the built file the same questions through the loader (`explorer/src/verify/verifier.test.ts`), and loads it through the panel's own download in a jsdom page (`explorer/src/verify/VerifyPanel.test.tsx`). Both run in Node's WebAssembly, not in a browser.
