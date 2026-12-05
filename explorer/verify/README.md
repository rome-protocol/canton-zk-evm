# explorer/verify

The check a confirmer's sidecar runs on a block, built for WebAssembly, for the explorer's Verify button to run in the visitor's browser.

`zk_sidecar::verify` is that check. It runs the PLONK check from the `verifier` crate, reads the block hash the proof commits to, and checks the header and the transactions against it. It uses no network and no clock. This crate builds it unchanged and adds a plain C interface to it, so the build needs only Rust's `wasm32-unknown-unknown` target, with no wasm-bindgen and no other tool. It depends on the sidecar crate by path and does not turn on the sidecar's test feature, so nothing here can replace the proof check.

## Build

From the repository root:

```sh
cd explorer/verify
rustup target add wasm32-unknown-unknown
cargo build --locked --release --target wasm32-unknown-unknown
```

The file is `target/wasm32-unknown-unknown/release/zk_explorer_verify.wasm`. `build.sh` (or `npm run build:verify` in `explorer/`) does the same build and copies the file to `explorer/public/verify/`, where the explorer's build takes it from to serve it as `/verify/zk_explorer_verify.wasm`. As built by CI at the commit that added the STARK check to the module it is 5,438,369 bytes (5.4 MB): the STARK check brings ZisK's verifier with its verifying keys compiled in. The module was about 170 KB when it held the PLONK check alone. The exact size depends on the build folder because panic messages include source paths. How much of it a visitor downloads depends on the compression of the server in front of the explorer, which this repository does not set and has not measured.

In Node's WebAssembly (V8) on GitHub's CI runners, one check took 8 to 32 ms. The timed check verifies the recorded proof, then refuses a header that does not match it. A successful full-block check has not been benchmarked. No test here runs the module in a browser yet, so this README does not say how long it takes in one. The Verify panel measures that on each visitor's machine, with the browser's own clock, and shows it after each run. It says the file's size before the first press.

## The interface

The module imports nothing. It exports its `memory` and six functions:

| Export | What it does |
|---|---|
| `alloc(len)` | Returns the address of `len` bytes of room for the caller's input |
| `dealloc(ptr, len)` | Gives that room back |
| `verify_block(pins, line, line_len, proof, proof_len)` | `pins` is 65 bytes: the program key, then the ZisK release root, then the release byte: 0 is ZisK 1.3.1 PLONK, 1 is 1.3.2 PLONK, 2 is 1.4.0 PLONK, **3 is the plain STARK on 1.4.0**; any other byte is answered with `no unknown ZisK release`. The release picks the key the proof is checked under. For a PLONK release, `line` is `proofHex,headerHex,txsHex` as text and `proof_len` is 0 (a proof passed apart for a PLONK release is `no malformed input`). For release byte 3 the proof (the bytes of the block's STARK, at most 1 MiB) is **passed apart from the line**, at `proof` for `proof_len` bytes, and `line` is `headerHex,txsHex`; the answer is the sidecar's `verify3` for one STARK key valid for every block (the sidecar's list of one kind with no range), and with no proof it is `no the proof is not available`. Returns the length of the answer. A caller that passes only the first three arguments (`proof_len` 0) is a PLONK caller as before |
| `verify_fold(pins, fold_root, proof, proof_len, line, line_len)` | A fold of a window of blocks, **through its own export, with the leaf pins and the fold root apart**: `pins` is the 65 bytes of `verify_block` with release byte 3 (the program key and root of the STARK range the window lies in; any other release byte is refused), `fold_root` is the 32 bytes of the fold circuit's verifying key. The two keys are held to the sidecar's list rules (a fold range lies inside one STARK range with the same keys). **The fold check is not in this module yet** (the sidecar's `verifyFold` is the checkpoint slice's and is not in this tree), so the answer is `no the fold check is not in this module` and never `ok`; the checkpoint slice supplies the check behind this signature |
| `verify_keys(keys, keys_len, proof, proof_len, line, line_len)` | The check by key ranges, for a block proven with the plain STARK and for the sidecar's refusals by kind. `keys` is a list of 81-byte keys: the program key (32), the ZisK release root (32), a kind byte (0 is PLONK on ZisK 1.3.1, 1 PLONK on 1.3.2, 2 PLONK on 1.4.0, 3 the plain STARK on 1.4.0; any other byte is answered with `no unknown ZisK release`), the first block of the key's range and the block it ends before, 8 bytes little-endian each (an end of 2^64-1 is no end). The list is held to the sidecar's own rules (`Config::with_keys`: no overlapping leaf ranges, a list of more than one kind gives every key a range, and so on), and a list it refuses is answered with its reason. With `proof_len` 0, `line` is `proofHex,headerHex,txsHex` and the answer is `verify`'s, so a PLONK proof for a block in a STARK range is `no a PLONK proof is not accepted for a block in a STARK range`. With a proof (a block's STARK, at most 1 MiB), `line` is `headerHex,txsHex` and the answer is the sidecar's `verify3` for a source that holds that proof under its own SHA-256: the STARK is checked by ZisK's own verifier in the Blake3 family, under the root the key names, and a STARK of a block before the range is `no a plain proof is not accepted for a block in a PLONK range`. `verify_block` takes one STARK key valid for every block (release byte 3); this export takes the ranges |
| `answer_ptr()` | The address of the answer's bytes. It stays until the next call |

The answer is the sidecar's own: `ok` and ten facts, or `no` and the reason. The reasons are listed in [sidecar/README.md](../../sidecar/README.md). Bytes that are not text get `no malformed input`.

The loader that calls these is `explorer/src/verify/verifier.ts`. The panel that shows the result is `explorer/src/verify/VerifyPanel.tsx`.

## Keeping the lockfiles together

The module is built with this crate's `Cargo.lock`, and the confirmers' sidecar with `sidecar/Cargo.lock`. `check-lock-versions.sh` fails when a crate that is in both is locked at different versions, so the check in the browser is built from the same crate versions as the one the sidecars run. CI runs it in the `verify-wasm` job. To fix a difference, move one lockfile to the other's version with `cargo update --precise`.

## Tests

From the repository root:

```sh
cd explorer/verify
cargo test --locked
```

They check that the export answers exactly as the sidecar's `verify` does, on the recorded session proof (`prover/fixtures/wrapped-proof.hex`) and on a real block that is not its own:

- with the proof and a header that is not its block's, the proof half passes and the answer is `no the header does not hash to the proven block hash`;
- with one proof byte flipped, `no the proof does not verify`;
- with other pins, `no the proof was made by another program or ZisK release`;
- with a proof of the wrong length, and with lines that are not well formed, the sidecar's own answers;
- through the exported functions, the same answers as the plain call.

The key list is tested on the same proof with the same program key and root on both sides of a switch: a real PLONK proof of block 1 passes in a PLONK range and is refused in a STARK range, with the sidecar's own words, and the module answers the sidecar's `verify` exactly for the same list (the same for `verify3` is in the pending tests below). The wrapped proof (raw and as hex text), bytes that are not a STARK and a proof longer than a proof may be are refused where a STARK is wanted. The tests with a real Blake3 STARK of the chain's program (a STARK passes in its range, a STARK of a block before the range is refused, a changed proof, another block's header, other pins and a STARK of the other hash family are refused) are written and pending: they need the fixtures of the measurement step, which do not exist yet, so they are ignored (`cargo test --test verify -- --ignored`, with `SIDECAR_STARK_FIXTURES` naming the folder the sidecar's real-proof tests read). Nothing in this module has been run against a real STARK.

The full pass is tested on the real ZisK 1.4.0 proof of block 1 with that block's own header and transactions (`prover/fixtures/block1.json`): the answer is `ok` and the block's ten facts, from the plain call, from the exported functions and from the sidecar's `verify`. CI also builds the module and asks the built file the same questions through the loader (`explorer/src/verify/verifier.test.ts`), and loads it through the panel's own download in a jsdom page (`explorer/src/verify/VerifyPanel.test.tsx`). Both run in Node's WebAssembly, not in a browser.
