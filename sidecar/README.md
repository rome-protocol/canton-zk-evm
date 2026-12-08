# sidecar

Canton calls this Rust service through its external-call extension. One instance runs beside each confirming participant. Its functions are `verify`, `verify2`, `verify3`, `verifyFold` and `legs`. `verify`, `verify2`, `verifyFold` and `legs` depend only on their input; none uses state, the network or a clock. `verify3` is the one exception: it reads the proof it checks from a proof source by the proof's SHA-256 (see `verify3` and "The proof store"). The hash fixes the bytes, so every honest confirmer that has the proof returns the same bytes, and a confirmer that cannot get it answers `no the proof is not available` (a delay, never a wrong answer).

The request and response formats are defined in [daml/README.md](../daml/README.md) (`verify2`, `verify3` and `verifyFold`: see below). This page describes the implementation and tests.

## Running it

Use `programVK` and `rootC` from the successful guest build recorded in `state/net/guest.txt`. The options accept those values with or without `0x`. From the repository root:

```sh
cd sidecar
cargo run --release -- --program-vk <programVK> --root-c <rootC> --zisk-release 1.4.0
```

Replace the placeholders with the two recorded values. The default listen address is `127.0.0.1:8085`; use `--listen <address:port>` to change it.

`--program-vk` and `--root-c` are the pins: the key of the program whose proofs are accepted, and the root of the ZisK release's final circuit. A proof made by anything else is refused.

`--zisk-release` is the ZisK release the chain's proofs are made with, `1.3.1`, `1.3.2` or `1.4.0` (ZisK's own `-alpha` tag suffix is allowed), and it picks the verifying key the proof is checked under. **It is required: there is no default release.** A sidecar started without it stops before it listens (it used to check as ZisK 1.3.1, which is not a release a new deployment may run). A new chain is set up on 1.4.0 (`network/up.sh` and `network/external/sidecar.sh` pass it; the second reads it from `zisk=` in the record it is given: CZE_SESSION_FILE, else the recorded session in prover/fixtures/session.txt). Any other value stops the sidecar before it listens. Releases 1.3.1 and 1.3.2 share one PLONK key, so for those two the pins are what tell their proofs apart; ZisK 1.4.0 has its own key (our own PLONK setup on ZisK's Poseidon1 key, `prover/build-plonk-key.sh`), so a 1.4.0 proof is refused under the 1.3.x key and a 1.3.x proof under the 1.4.0 key. See [SECURITY.md](../SECURITY.md) for why 1.3.1 is for existing chains only.

### Kinds of key: PLONK, STARK and fold

The release of a `--key` also says what its proofs are:

| Release text | Kind | Checked by |
|---|---|---|
| `1.4.0` (or `1.3.1`, `1.3.2`; a trailing `-alpha` is allowed) | PLONK: the wrapped 1,344-byte proof | `verify`, `verify2` |
| `1.4.0-stark` (`1.4.0-alpha-stark`) | STARK: the unwrapped proof of one block | `verify3` |
| `1.4.0-fold+<foldRoot>` (64 hex digits; `1.4.0-alpha-fold+...`) | fold: a folded STARK of a window of blocks | `verifyFold` |

Only ZisK 1.4.0 has a STARK or a fold kind. **The STARK kind is the Blake3 family, and the family is a constant of `src/stark.rs`, not a build feature and not a setting of the key line.** `zisk-verifier` carries all of its families' verifiers whatever the build, so a feature would only choose which one the check calls, and a setting on the key line would let one configuration accept a family with other parameters under the same `1.4.0-stark` name. With the constant, `1.4.0-stark` means one family; a proof of another family is answered `no`; and the key line's root, `rootC` in `prover/fixtures/blake3-key.txt`, is one that no other family's proof carries. Were another family ever wanted, it is a change of the constant and of the pins, made as a new key range. **The check refuses any wrap**: a SNARK-wrapped proof is not a block's STARK in any form (see "`verify3`" below), so BN254 cannot come back by a setting. The rules for a list, all refused before the sidecar listens:

1. An entry is unique by its program key, its kind and, for a fold, its fold root. The same program key may be listed once as a PLONK key, once as a STARK key and once per fold root as a fold key. The same program key twice in one kind (for a fold, with the same fold root) is refused.
2. The leaf kinds (PLONK and STARK) may not overlap each other, whatever the program key, and fold ranges may not overlap each other. A key without a range counts as every block.
3. A fold key has a range, and it lies inside one STARK range with the same program key and root, so a fold's window never crosses a key switch.
4. A list of one leaf kind in which no key has a range stays valid, with today's rule (every key valid for every block). A list that mixes kinds gives every key a range. A range `@0..` is not a range (it is every block, as it always was), so the first STARK range of a chain that mixes kinds must start above block 0.

The switch to STARK proofs at block N is configured as `--key <pvk>:<rootC>:1.4.0@..N --key <pvk>:<rootC>:1.4.0-stark@N..`: a PLONK range and a STARK range. The STARK range is the Blake3 family, so its program key and root are the Blake3 pair (for `network/genesis.json`, `GUEST_PROGRAM_VK_BLAKE3` and `BLAKE3_ROOT_C` of `PINS`, the `programVK` and `rootC` of `prover/fixtures/blake3-key.txt`), not the pair of the PLONK range before N (its own program key and root, as its record holds them; for a chain built from `network/genesis.json` they are `GUEST_PROGRAM_VK` and `GUEST_ROOT_C` of `PINS`, which do not change). A program key depends on the genesis file the guest was built from, so `GUEST_PROGRAM_VK_BLAKE3` is the Blake3 key of that genesis only, and the Blake3 program key of another chain is that chain's own guest under the Blake3 key (`prover/build-guest.sh <its genesis file>`); the roots, `GUEST_ROOT_C` and `BLAKE3_ROOT_C`, are the same for every guest. The two ranges do not share a program key or a root. The rules below hold for either case (the same pair in both ranges, as the tests use, or two pairs).

**Answers by kind.** `verify`, `verify2` and `verify3` look only at the keys of their own kind. A PLONK proof of a block in a STARK range is answered `no a PLONK proof is not accepted for a block in a STARK range` (`verify` and `verify2`), and a STARK proof of a block in a PLONK range `no a plain proof is not accepted for a block in a PLONK range` (`verify3`), so no PLONK verb is left open from block N and no STARK is taken before it. A block in no range is refused as before. The block's number is the header's, which the proof's block hash fixes.

### A short list of keys

Instead of the three single-key options, the sidecar can be started with up to eight keys, each given as `--key <programVK>:<rootC>:<release>[@<from>..<until>]` (64 lowercase hex digits each, an optional `0x` in front of them, and a release as for `--zisk-release`, which is required here too):

```sh
cargo run --release -- \
  --key <old programVK>:<old rootC>:1.3.2@..<switch block> \
  --key <new programVK>:<new rootC>:1.4.0@<switch block>..
```

A proof is accepted when it verifies under the PLONK key of an entry's release and carries that entry's own `programVK` and `rootC`. The pins are never matched across entries: a proof with one entry's program key and another entry's root is refused. The `ok` answer carries the program key and root of the entry the proof was accepted under, so the caller sees which one verified. The sidecar stops before it listens when more than eight keys are given, when two entries have the same `programVK`, when a key is not in that form, has no release or its release is not one this sidecar knows, when a block range is not `<from>..<until>` (either side may be empty, `from` must be below `until`), and when `--key` is mixed with `--program-vk`, `--root-c` or `--zisk-release`. A sidecar started with the single-key options behaves exactly as before (with the release named).

**Block ranges.** A key without a range is valid for every block. A key with `@<from>..<until>` is valid for the blocks from `from` up to, but not including, `until`; either side may be empty (`@..N` is the blocks before N, `@N..` is block N and after). A program switch at block N is configured as the old key `@..N` and the new key `@N..`: a block with number N-1 is accepted under the old key and refused under the new one, and a block with number N is accepted under the new key and refused under the old one (`no the proof's key is not valid for this block number`). The number is the one in the block's header, which the proof's block hash fixes, so it cannot be chosen by the prover. The explorer's Verify check picks its key by block number the same way (`pinsAt`, from the key ranges in its pins file).

When any key has a range, no two keys' ranges may overlap, and a key without a range counts as every block: the sidecar stops before it listens on `--key B:...:1.3.2@..N --key C:...:1.4.0` (the `@N..` forgotten), so that C is never accepted for the blocks before N. Only a list in which no key has a range leaves every key valid for every block.

Listing a key does not make the chain take it. The chain contract (Daml's `Advance`) holds one program key and refuses a block under any other, whatever the sidecars accept, so a sidecar that lists the old and the new key during a program switch is safe: a block under the key the chain does not hold is refused at the commit. This lets the sidecars be restarted before a switch and not at a moment inside it (see "Switching a running chain" in [`network/README.md`](../network/README.md)).

On DevNet, from the switch on 2026-10-27 (12:02Z, first block under key B: 15573) the sidecars of both participants ran the `8a4e8cd` build with two `--key` entries, key A (programVK `0xdb79251d...`, ZisK 1.3.1, blocks 0 to 15572) and key B (programVK `0x424aeb2b...bd69`, ZisK 1.3.2-alpha, from 15573). On 2026-10-28 between 12:04Z and 12:06Z they were restarted on key B only, as the runbook of the switch records; the explorer keeps both keys for the old blocks. On 2026-11-16 the first block under key C was 71864 (13:31Z), and since 13:35Z both sidecars run the `734b316` build with one entry, key C (programVK `0x36e33545...393f`, rootC `0xe9414e13...6e66`, release 1.4.0); the explorer keeps keys A and B for the old blocks and key C from 71864. Only the sidecar on the first participant confirms blocks today: the second participant, whose sidecar is up, hosts no party.

## The proof store

`verify3` finds the proof by its SHA-256: first in the sidecar's own store, then at each source of the settings in order. The store, the route the builder pushes to, the read route and the fetch are all optional. **With none of the proof flags the program runs exactly as before** (no store, no second listener, no network client in use, and `verify3` answers `no the proof is not available`).

| Flag | |
|---|---|
| `--proof-store <dir>` and `--proof-store-cap <bytes>` | The folder of the store and its size cap (at least 1,048,576). Both are needed whenever any proof flag is given; there is no default cap, because the operator sizes the disk. |
| `--proof-put-listen <ip:port>` and `--proof-put-token-file <path>` | The put listener, and the file that holds the bearer token (at least 16 bytes, one line, mode 0600). The address must be a **private** one and **not `--listen`**. |
| `--serve-proofs` | The read route, on the put listener. Off unless given. |
| `--proof-put-rate-per-minute <n>` | At most `n` puts a minute (default 60). |
| `--proof-source <url template>` | A source, `https://` only, with `{sha}` (the 64 hex digits) and optionally `{sha2}` (the first two) in the path or query, such as `https://<base>/leaf/{sha2}/{sha}`. Repeated: the sources are tried in the order given. |
| `--proof-fetch-budget-ms <ms>` | The budget of one whole fetch, over all the sources (default 3000). |
| `--proof-retention-after-checkpoint <time>` | How long a covered proof is kept (default `24h`; `90m`, `3600s`, `2d`). |

The sidecar stops before it listens when the flags do not fit together (a store without a cap, a put address without a token file, a token file or `--serve-proofs` without a put address, a source that is not `https://` or has no `{sha}`, a store with neither a put address nor a source, and a setting for a part that is not running: `--proof-fetch-budget-ms` without a source, `--proof-put-rate-per-minute` without a put address, or any proof flag without the store).

### The put listener

A listener of its own, apart from the extension endpoint (`--listen`, which Canton calls). It answers only `/api/v1/proof/<sha256>`: it has no `verify`, `verify2`, `verify3` or `legs`, and the extension endpoint has no proof route. **There is no put listener unless `--proof-put-listen` is given**, and its address must be loopback, in 10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16, 100.64.0.0/10, link-local, or IPv6 unique-local or link-local. `0.0.0.0` and `::` (every interface) and any public address stop the sidecar before it listens, and so does the extension endpoint's own address and port. Put a firewall rule in front of it as well: the check is on what the flag says, not on the network.

`PUT /api/v1/proof/<sha256>` with `Authorization: Bearer <token>` and the raw proof as the body. The checks, in this order, and the answers:

| Answer | When |
|---|---|
| 404, 405 | another path; a method other than `PUT` (and `GET` with `--serve-proofs`) |
| 401 | no token, or another one (compared over the SHA-256 of both, so the time does not depend on the token) |
| 429 | more than the rate in the last minute. The rate is counted per valid token, so a request with a wrong token does not use it up |
| 413 | a body over 1 MiB (checked on the declared length before the body is read, and on the body read to the cap and a byte) |
| 400 | the path's hash is not 64 lowercase hex digits; an empty body; a body whose SHA-256 is not the path's (nothing is stored) |
| 507 | the store is full of uncovered proofs (see below) |
| 200 | the proof was already held |
| 201 | the proof is stored now |

`GET /api/v1/proof/<sha256>` with `--serve-proofs`: the stored bytes, read-only, no token, `404` when not held. It is on the put listener, so an outside confirmer that offers its store to the others puts a proxy in front that forwards `GET` only and keeps the put route unreachable. The sidecar does not open the read route on the extension endpoint.

### The store

One file per proof, `<dir>/<sha256>.proof`, written whole and renamed into place (a reader sees all of a proof or none of it; a put that was cut off leaves a `.tmp` file that the next start removes), and a small `<sha256>.meta` that keeps the block the proof was checked for and when a checkpoint covered it, so both survive a restart. Every read checks the file against its name; a file that does not match is dropped. The cap, retention and the index:

- **The block index.** When `verify3` answers `ok` for a held proof, the store records the block hash from the answer against the proof's hash (`ProofSource::verified`, called from `src/http.rs`). A `no` answer records nothing. The call `verifyFold` makes uses it to mark the leaves of a window covered: `Store::mark_covered(&[block hashes])`. Marking never changes an answer.
- **An uncovered proof is never evicted.** Only covered proofs are removed: those past the retention margin by `Store::sweep` (the program runs it once a minute), and, when a put needs the room, the oldest covered first and no more than the put needs (even inside the margin). A put that cannot fit even then removes nothing.
- **At the cap with only uncovered proofs** the store stores nothing new: a put answers 507, and a proof refused for that reason, or found at a source for `verify3`, is **not stored but still checked from memory**: the bytes of the last 16 refused puts are held in memory (under 16 MiB), and `verify3` reads them after the store and before any source, so a block is never refused for disk, with or without a `--proof-source`. Each time it happens the store raises the alarm: a line `ALARM proof store: ...` on stderr, at most one a minute. The alarm also covers a proof file that no longer matches its name and a write the disk refused. (A restart finds the same store: uncovered proofs stay uncovered.)

### The fetch

`src/fetch.rs`. For a proof the store does not hold, the sources are tried in order and the whole fetch has the one budget: a source that does not answer costs the call what is left of the budget and no more, and the answer is then `no the proof is not available`. An answer is accepted only if it is a `200` of at most 1 MiB whose SHA-256 is the hash asked for (a source needs no trust: a wrong or too long answer is a miss and the next source is tried); a redirect is not followed; a proof that is found is kept in the store if there is room. The client is `ureq` 3 (blocking, one thread per request as the rest of the program) over `rustls` with the `ring` provider and the Mozilla root list (`webpki-roots`), with no content decoding, no proxy taken from the environment and `https://` only. It is behind the `fetch` Cargo feature, which is on by default and which does not exist for `wasm32`: the dependency is declared for non-wasm targets, so the explorer's browser module, which takes this crate's default features, links no network code (`tests/no-network-in-wasm.sh`, run by CI, reads its dependency tree). A build with `--no-default-features` has no client and refuses `--proof-source`.

### The TLS stack of the fetch

The fetch uses `ureq` 3.5.2 with `rustls` 0.23.46, its `ring` 0.17.14 provider, `rustls-webpki` 0.103.17 and the Mozilla root list from `webpki-roots` 1.0.12 (the versions in `Cargo.lock`). It was chosen because it is blocking (no async runtime comes into the program), written in Rust, and has no system TLS library to depend on. Nothing but the sources of `--proof-source` is fetched, and what comes back is checked against the hash asked for, so a source needs no trust and TLS only keeps a passive observer from reading what a confirmer fetches.

The dependencies in `Cargo.lock` are scanned in CI (the `audit` job of `.github/workflows/sidecar.yml`) with `cargo-audit` 0.23.0, whose release file is checked against its SHA-256 before it runs. The scan reads the RustSec advisory database fresh on every run, and warnings are denied: an unmaintained, unsound or yanked crate fails the job like a vulnerability does. One advisory is ignored, by name, in `sidecar/.cargo/audit.toml`: RUSTSEC-2024-0436, `paste` 1.0.15, marked unmaintained. It has no vulnerability and no fixed upgrade, it comes in through `ark-ff` and the pinned, unmodified ZisK verifier crates, and it is not in the fetch's TLS tree. The ignore is removed when `ark-ff` or the ZisK crates drop `paste`. Any new advisory fails the job.

What the projects themselves publish about audits, read when this was written:

| Crate | Audit status | Source |
|---|---|---|
| `rustls` | **Verified, for an old version:** Cure53, May and June 2020, for the Linux Foundation (CNCF), on rustls 0.16.0 and newer as they were then. Four minor findings, none a vulnerability. No later audit is published in the project's repository. 0.23.46 came after the audited code, so it is **Unverified** as a version. | `audit/TLS-01-report.pdf` in the rustls repository (https://github.com/rustls/rustls/blob/main/audit/TLS-01-report.pdf) |
| `ring` | **Verified, for an old version:** the same report puts ring in scope (work package 2) and found no issue in its cryptographic engineering. The ring project publishes no audit of its own and says of itself that it is an experiment (its `README.md`), so 0.17.14 is **Unverified**. | the same report; https://github.com/briansmith/ring/blob/main/README.md |
| `rustls-webpki`, `webpki-roots` | **Unverified.** The 2020 report names `webpki`, not `rustls-webpki`, and says nothing of the root list. | the same report |

## What Canton calls

| Request | Answer |
|---|---|
| `GET /api/v1/version` | 200 and a small JSON object |
| `POST /api/v1/external-call` with header `X-Daml-External-Function-Id: verify` or `legs` | 200 and the hex of the answer line. The body is the hex of the input line. |
| `POST /api/v1/external-call` with header `X-Daml-External-Function-Id: verify2`, `verify3` or `verifyFold` | 200 and the hex of the answer line. The body is the input line itself (it is already hex text), not the hex of it. |

A function id that is not `verify`, `verify2`, `verify3`, `verifyFold` or `legs`, a missing id, for `verify` and `legs` a body that is not lowercase hex of text, or for `verify2`, `verify3` and `verifyFold` a body that is not UTF-8 text, gets 400. An input line that is not in the right shape is not an error of the call: it gets the answer `no malformed input`.

## `verify`

It checks, in this order:

1. the proof is 1,344 bytes and verifies under the key of the chain's ZisK release (the `verifier/` crate); with a key list, under one entry's release;
2. its program key and root are the pinned ones; with a key list, that same entry's program key and root (see A short list of keys);
3. its public values have the one valid layout: 64 slots of 8 bytes, each holding a 4-byte word and four zero bytes. Put together, the words are `0x20`, the 32-byte block hash, and zeros;
4. the header's Keccak-256 is that block hash, and the header is written in canonical RLP;
5. the header has no ommers, and no withdrawals if it has a withdrawals root;
6. the transaction list is written in canonical RLP, and its root is the header's transactions root.
7. the key the proof was accepted under is valid for the block's number (the header's; a key with no block range is valid for every block, see "A short list of keys").

The header is the block header's RLP. `txsHex` is the block's transaction list as it sits in the block's own RLP: a list in which a typed transaction is a byte string and an old-style one is a list. It is empty for a block with no transactions (not `c0`). The transactions root is worked out here in `src/trie.rs`.

The reasons after `no` are: `malformed input`, `the proof is not 1,344 bytes`, `the proof does not verify`, `the proof was made by another program or ZisK release`, `the proof does not commit to one block hash`, `the header does not hash to the proven block hash`, `the proof's key is not valid for this block number`, `the header is malformed`, `the block has ommers`, `the block has withdrawals`, `the transactions do not match the header's transactions root`.

## `verify2`

The same checks as `verify` on a line that carries the block once as hex text instead of twice, and says where each field ends. `verify` stays as it is, so a caller that uses it keeps working.

The line is `H` followed by `B`:

- `B` is `lp(proofHex)`, `lp(headerHex)`, `txsHex`, joined with nothing between them, where `lp(f)` is the length of `f` in characters written as 10 decimal digits, then `f`. `txsHex` is the rest of the line, and is empty for a block with no transactions.
- `H` is the SHA-256 of `B` (its characters, as received), written as 64 lowercase hex digits.

The line is refused, with the answer `no malformed input`, if it is shorter than 64 characters, if `H` is not the SHA-256 of what follows it, if a length is not 10 decimal digits or reaches past the end of the line, or if a field is not lowercase hex of whole bytes. Otherwise the proof, the header and the transactions go through the checks of `verify` above, and the answer is `verify`'s.

The hash is there because the caller's runtime lowercases the text it sends. A capital letter that the caller keeps in its own copy of a field then reaches the sidecar as a small letter, and the field would pass; the hash of the text as the caller holds it no longer matches the lowercased text, so the line is refused, as it is under `verify`.

## `verify3`

The checks of `verify2` for a block whose proof is a STARK. The proof is not in the line (it is about 370 KB): the line carries its SHA-256, and the sidecar finds the bytes by that hash.

The line is `H` followed by `B`:

- `B` is `<proofSha256>`, `lp(headerHex)`, `txsHex`, joined with nothing between them: the SHA-256 of the proof file as 64 lowercase hex digits, then the header and the transactions as in `verify2`.
- `H` is the SHA-256 of `B` as 64 lowercase hex digits. The body of the HTTP call is the line itself, as for `verify2`.

It does this, in this order:

1. The line is read as `verify2`'s is, and `no malformed input` for anything that is not in the shape.
2. The proof is fetched by its hash from the proof source (`ProofSource`, `src/source.rs`): `no the proof is not available` when the source does not hold it. The program runs with the proof store and the fetch described in "The proof store" below when it is started with the proof flags, and with a source that holds nothing when it is not: then every `verify3` call answers `no the proof is not available`.
3. The object is at most 1 MiB and its SHA-256 is the hash in the line: `no the proof does not match its hash`. A source needs no trust.
4. The STARK is checked with ZisK's own verifier (`zisk-verifier`, unmodified, pinned by commit in `Cargo.toml`), under the key of the release that is compiled into it, never one the proof carries. The proof must be a Blake3 `vadcop_final` proof of a leaf (`zisk-verifier`'s `blake3` module, under `VADCOP_FINAL_VK_BLAKE3`, whose value is `rootC` of `prover/fixtures/blake3-key.txt`). A wrapped proof (a SNARK saved with ZisK's `ZISKPLNK` magic, or the 1,344-byte PLONK input, raw or as hex text) is refused first, with `a wrapped proof is not accepted as a block's STARK`; a folded proof is refused with `a folded proof is not accepted as a block proof`; anything else that does not verify, a compressed proof and a proof of another hash family included, with `the proof does not verify`.
5. The program key and the root the proof states must be a STARK key's: `the proof was made by another program or ZisK release`. The program key is four 64-bit words written as 32 bytes, each big-endian, and so is the root, as ZisK writes them into the PLONK input (as ZisK's own calldata export writes them; the root is checked against `PINS`).
6. The proof's public values have the layout of the PLONK proof's (64 slots of 8 little-endian bytes; the words together are `0x20`, the 32-byte hash and zeros), and the hash is the block hash: `the proof does not commit to one block hash`. That a STARK of this chain's guest has that layout is expected (the guest is unchanged) and is checked by `tests/stark_real.rs` on the real proofs (`prover/fixtures/stark-blake3/`; see Tests).
7. The header, the transactions and the key's range are checked as in `verify`. The answer is `verify`'s: `ok <programVK> <rootC> <blockHash> <parent> <number> <stateRoot> <timestamp> <gasLimit> <gasUsed> <txCount>`.

`zk-sidecar proof-facts <file> --key <programVK>:<rootC>:<release>[@<from>..<until>] [--key ...]` runs the same check on a file and prints `ok <programVK> <rootC> <blockHash>` or `no <reason>` (exit 0 for `ok`, 1 for `no`, 2 for a wrong command line). A file that is the 1,344-byte PLONK input (raw, or as hex text) is checked as a PLONK proof, anything else as a STARK. The block's number is not known, so no key's range is looked at. The builder's check that a proof is of the block it asked for uses it, so there is one parser.

## `verifyFold`

`verifyFold` checks the folded proof of a window of blocks (a checkpoint, `fold/SPEC.md` section 9). The line is `H` + `B`:

- `B` is the chain id (20 digits), the window's first block number and its block count (10 digits each, zero-padded, no length prefix), the program key, the final-circuit root and the fold root (64 lowercase hex digits each), `lp(proofHex)` (the proof behind its length: 10 digits, then the proof as hex), then the window's `count` block hashes, 64 hex digits each, in order.
- `H` is the SHA-256 of `B` as 64 lowercase hex digits. The body of the HTTP call is the line itself, as for `verify2`. The proof is in the line (a fold is about 370 KB), at most 1 MiB, unlike `verify3`'s, which is found by its hash.

It does this, in this order:

1. The line is read: `no malformed input` for anything that is not in the shape (a digit field that is not digits, a hex field that is not lowercase hex, a chain id over 64 bits, a hash that is not `B`'s, a proof over 1 MiB, and a tail that is not exactly `count` hashes). The chain id is read and not used: the sidecar serves one chain, and the window's hashes are what the fold binds.
2. `count` is at least 2: `a window holds at least two blocks`.
3. A fold range of the list with this program key, final-circuit root and fold root must cover the window's first block: `no fold key covers the window`; and its last block: `the window crosses a key switch` (a fold range lies inside one STARK range, so a window never spans two program keys).
4. The proof is checked with ZisK's own verifier, under the **fold root** of that range as the key and never one the proof carries: it must be a Blake3 `vadcop_final` proof that verifies as a fold (`is_aggregate`, and its program key is the fold root). A block's proof is refused with `a block proof is not accepted as a folded proof` (and a fold is refused by `verify3` with `a folded proof is not accepted as a block proof`); a wrapped proof, a compressed one, another family's, bytes that are not a proof and a proof for another fold root are `the proof does not verify`.
5. Its 64 outputs pass `zk-fold`'s `check_window` for the window's hashes under the range's program key and root, in the order of `fold/SPEC.md` section 9: the values after its layout are zero (`the folded proof has a value outside its layout`), the program key and root are the window's (`the folded proof was made for another program key or root`), the count is the number of hashes (`the folded proof's count is not the number of blocks`), it starts at the first accumulator (`the folded proof does not start at the first accumulator`), and its accumulator is the one of the hashes (`the folded proof is not the fold of these block hashes`). One changed hash, in the middle too, fails the last.

The answer is `ok <programVK> <rootC> <foldRoot> <first> <count>` or `no <reason>`. After an `ok` the route tells the proof source which blocks the window covers (`ProofSource::covered`, the store's `Store::mark_covered`): their held proofs start to age. A `no` marks nothing, and marking never changes an answer.

## `legs`

`legs` checks that the Canton legs attached to a block are exactly the ones the block recorded in the gateway contract. The contract keeps, for each block, one running hash of the legs its transactions asked for (see [gateway/README.md](../gateway/README.md)). The block's proof fixes the chain's state, so it fixes that hash. This function hashes the attached legs the same way and compares the two.

The input is one line, `stateRoot,number,gateway,accountNodes,storageNodes,legs`:

- `stateRoot` is the proven block's state root and `number` its number in decimal. `gateway` is the gateway contract's address. Each is lowercase hex or digits, with no prefix.
- `accountNodes` and `storageNodes` are the gateway's account proof and the storage proof of its entry for `number`, as `eth_getProof` gives them: each node non-empty lowercase hex of whole bytes, joined by `;`. An empty field is no nodes, and the storage list may be empty. The sidecar reads the joined text, so a single empty node is the same as no nodes and a `;` inside a node splits it. An odd-length, prefixed or non-lowercase-hex node is malformed input, and so is an empty node next to another.
- `legs` is empty, or the attached legs in order, joined by `|`. Each leg is six fields joined by `/`: `kind/id/token/account/amount/party`.

It does this, in this order:

1. It reads the line. A leg has a `kind` of `deposit`, `withdrawal` or `payment`, an `id` of 64 hex digits, and a `token` and an `account` of 40. The `amount` of a payment is the ERC-20 amount as 64 hex digits. The `amount` of a deposit or a withdrawal is a Canton amount as Daml writes a `Decimal`: digits, a point and one to ten digits, such as `10.0` or `0.0000000001`. It is turned into base units by multiplying it by 10^10, so nothing is rounded; a number that does not fit in 128 bits, which no Daml amount does, is refused. The `party` of a withdrawal is the hex of the receiver's party id, and a deposit or a payment has none.
2. It checks the account proof of the gateway under `stateRoot`. Then it checks the storage proof under that account's storage root, at the key where Solidity keeps entry `number` of a mapping at slot 0: `keccak256(number . 0)`, both as 32 bytes. An entry that was never written counts as zero, and so does an account with nothing stored, which needs no storage nodes. A block in which the gateway recorded no leg has no entry, so "this block needs no legs" is proven in the same way as "this block needs these three".
3. It hashes the legs, starting from 32 zero bytes. Each step is the Keccak-256 of seven 32-byte words: the previous value, the kind (1, 2 or 3), the id, the token, the account, the amount in base units, and the Keccak-256 of the party's bytes. That is the rule in the contract, written again here.
4. It compares the result with the value the proof gave. No legs against no entry is equal, because both are 32 zero bytes.

The answer is `ok stateRoot number gateway count`, where `count` is how many legs were attached, or `no` and one of: `malformed input`, `the account proof does not verify`, `the storage proof does not verify`, `the legs are not the ones the block recorded`. A line that is not in the right shape is refused before its proofs are looked at, and a bad account proof before the storage proof. Like `verify`, it is a pure function of its input line, so both confirmers' sidecars answer with the same bytes.

A missing leg, an extra one, two in another order, or one with any field changed gives another hash and is refused. Beyond what the proof already rests on, this rests on Keccak-256 having no known collisions.

## Tests

From the repository root:

```sh
cd sidecar
cargo test
```

Most tests use real data. Four kinds of test data are built by hand, as listed below. `tests/select_vectors.rs` replays `vectors/select.json`, which `formal/OstiaSelect/Vectors.lean` writes from the Lean spec of `src/select.rs` (the file that holds the choice of a key: which key lists are accepted, which listed key a proof's program key and root take, whether that key belongs to the block, what a proof's first public value says it is); `tests/select_equiv.rs` checks that the choice is what it was before it moved into that file. `tests/keys.rs` covers the key list: a proof is accepted under each listed entry in either order, crossed pins (one entry's program key with another's root) and an unlisted key are refused, the entry's own release chooses the PLONK key, and `tests/cli.rs` covers the list's start refusals.

The proof store (`tests/store.rs`, `tests/put.rs`, `tests/fetch.rs`, `tests/proof_flags.rs`, with helpers in `tests/proofs_common/`): the store on a scratch folder with a clock and an alarm the test sets (the cap; an uncovered proof never evicted, and the oldest covered first; the block index; retention at the minute either side of the margin; a restart; a file that no longer matches its name; a put and a read racing on 1 MiB), the put route (every answer, the order of the checks, the rate and its window, a stranger not using the rate up, the 1 MiB cap with and without a declared length), the listener over a socket (it does not speak the extension protocol and the extension endpoint has no proof route), the addresses it accepts and refuses, the flags against each other, and the program started with the flags (a public address, the extension address, a non-HTTPS source, a short token file; no put listener unless one is asked for). The fetch is tested with a scripted transport (order, hash check, size cap, one budget for all the sources) and with the real client against servers on this machine (hit, miss, a redirect not followed, the cap, a slow source cut at the budget, `verify3` answering `no the proof is not available` at the budget, a miss and then a hit). The tests fetch over plain HTTP from this machine through a constructor that exists only under the `test-proof-check` feature; the program's client takes `https://` only. **Not tested: the TLS handshake against a real server and its certificate check** (the tests have no TLS server); that rests on `rustls` and `webpki-roots`.

`verifyFold`: `tests/fold.rs` tests the line, the fold range, the window check and the covered marking with a **fold stand-in**: "proof" bytes that are the fold root and the 64 outputs a real fold of the window would state, read back by a check that replaces the STARK check (`Config::with_fold_check`, the `test-proof-check` feature, as the STARK stand-in below). The check of the outputs against the window is the real one (`zk-fold`'s `check_window`). It covers a window with one hash changed (first, middle, last, two swapped), a count that does not match the hashes or the proof, a window of 0 and of 1 blocks, a window across a fold-range switch (refused under either range's keys), a window with no covering range, other keys or another fold root, each output of the proof held to the window, every malformed line, a chain id of 64 bits, an `ok` that marks the window's blocks covered (on a recording source and on the real store) and a `no` that marks nothing. The real check is tested on what needs no real fold: a block proof (ZisK's own, from `prover/fixtures/stark-blake3/`) is refused as a fold, and so are the other families, bytes that are not a proof and every wrapped form. **`tests/fold_real.rs` runs on a real fold of 8 live blocks** (`fold/tests/fixtures/real`, or the folder `ZK_FOLD_REAL` names, of the shape `fold/tests/real_fold.rs` describes; `first=` in its keys.txt is the window's first block): every real fold is `ok` for its window, one changed hash or another count is `no`, a proof under another fold root does not verify, and a leaf and a fold are not taken for each other.

STARK proofs (`verify3`): `tests/kinds.rs` has the key rules, each both ways, and the lists the switch uses (the same program key as a PLONK and a STARK range, a fold range inside the STARK range, a later fold key, a replacement fold key, eight keys loading and nine refused). `tests/stark.rs` tests `verify3` and the answers by kind on the real block with a **STARK stand-in**: `stand_in_proof` in `tests/common/mod.rs` makes "proof" bytes that are the program key, the root and the block hash one after the other, with no STARK in them, and a check that replaces the STARK check reads them back (the `test-proof-check` feature, as for PLONK). They test everything around the STARK (the hash, the pins, the ranges, the block, the answer's form, the source), and never the STARK check itself. The PLONK side of the downgrade tests is real: the recorded proof of block 1, with its real block, is accepted under a PLONK range and refused by `verify` and `verify2` once the same program key and root are a STARK range from that block. `tests/stark_check.rs` runs the real check on inputs that need no proof of our program (a wrapped proof in each form it comes in, a folded proof, the other families, a compressed proof, bytes that are not a proof), and a real Blake3 STARK of ZisK's test program from ZisK's own published test proofs (`verifier/tests/fixtures` of the pinned commit, found in the Cargo checkout, or in the folder `ZISK_VERIFIER_FIXTURES` names): it verifies, is reported with the program key and with the Blake3 root (`rootC` of `prover/fixtures/blake3-key.txt`, which the test compares) in the PLONK input's form, and is refused when a byte changes; the same folder's real Poseidon1 and Poseidon2 proofs, which verify under their own keys, are answered `no`. `tests/stark.rs` also checks that `verify3` and `proof-facts` refuse a wrapped proof by name whatever STARK check is installed. **`tests/stark_real.rs` runs on real proofs:** the Blake3 STARKs of three consecutive blocks of a throwaway chain, with this chain's guest, in `prover/fixtures/stark-blake3/` (its README says how they were made). Each STARK verifies under the Blake3 pair (`GUEST_PROGRAM_VK_BLAKE3` and `BLAKE3_ROOT_C` of `PINS`, the `programVK` and `rootC` of `prover/fixtures/blake3-key.txt`) and commits to its block's hash in the layout of the PLONK proof's public values; a changed byte of the proof itself (its publics or its STARK), another block's proof, the Poseidon1 STARK of a block (`poseidon1-block1.stark`) and the wrapped proof in each form (1,344 bytes raw, as hex text, a saved SNARK) are refused; and the downgrade is tested on real proofs: a real STARK of a block before N is refused under a PLONK range, and a real STARK from N is accepted under the STARK range. The last 80 bytes of each `.stark` file are a trailer, and 16 of them are checked. It holds the `vadcop_final` key the producer claims (bytes -80 to -49 from the end; the sidecar never reads it, as it verifies under its own compiled key), a hash tag (-48 to -41), the proving job's seed (-40 to -9; stripped before the check) and the `ZISKSEED` tag (-8 to -1). Measured by changing one byte at a time: a changed byte of the claimed key or of the seed gives the same answer, so `stark_real.rs` does not refuse it; a changed byte of the hash tag or of the `ZISKSEED` tag is refused (`no the proof does not verify`) and makes `stark_real.rs` fail. `SHA256SUMS` pins the whole file, trailer included, and `tests/fixtures.sh` checks it. `SIDECAR_STARK_FIXTURES` names another folder of the same shape.

Real data:

- the proof of block 1, recorded in `prover/fixtures/`, and the verifier crate's nine proofs (three blocks, ZisK 1.2.0, 1.3.1 and 1.3.2). For every block, the 1.3.1 proof must commit to the same block hash as the 1.2.0 proof, and each release's proofs are accepted under that release and refused under the pins of the other. The release option, in the library and on the command line (an unknown release stops the program before it listens; no option means 1.3.1), is tested too;
- a block with one transfer (`block.json`), and the gateway's proofs for four blocks (`legs.json`), taken from this project's own reth by `tests/capture_fixtures.sh`. That reth has the gateway in its genesis, as every run of the chain does, and is started only through `network/reth/launch.sh`, with peer discovery off. The four blocks are block 1, in which the gateway has nothing stored; a block that registers a wrapped token and records no leg, so the gateway has storage but no entry for the block; a block with one deposit; and a block with a deposit, a withdrawal and a payment. Each proof was taken while its block was the newest one, and the legs of each block are read from the gateway's own events and written in the form `legs` takes. A key is made for each capture, kept in a throwaway folder with mode 0600 and deleted. The stored data is in `tests/fixtures/`. CI takes a fresh copy on every run and runs every test against that as well (`SIDECAR_FIXTURES=<folder>`);
- the mpt crate's proofs, for the refusals;

Built by hand:

- **The gateway states written out by hand.** `hand_built` in `tests/common/mod.rs` makes a one-account state: the gateway's account and, in its storage, the entry for one block with a chosen value, or nothing stored at all (a single leaf, written with the crate's own RLP writer). The test chooses the legs and works out their hash itself, with its own copy of the contract's rule (`leg_hash`, in the same file), so that the amounts can be chosen at will: one base unit, a quarter, the largest amount Daml has, a payment of the largest 256-bit number, four legs of every kind in a row. That copy is checked against the real blocks: worked out from the legs reth's events gave, it is the value in reth's storage proof.
- **The stand-in proof.** `abi_for` in `tests/common/mod.rs` makes a 1,344-byte input that has no real proof in it: 768 bytes of zeros where the proof would be, two made-up pins, and public values in the right layout around the hash of the real reth block. It is used only together with a proof check that accepts anything, to test the rest of `verify` (the header, the transaction list, the answer's form) on a real block. The tests of the proof check itself never use it, apart from one that checks the layout of the public values, which has nothing to do with the proof.
- **The transactions-root comparison.** The `triehash` crate is real code, an independent implementation of the transactions root, but the values it is given are generated by the tests. One set is runs of bytes in many counts and sizes, chosen on either side of the places where the keys change shape. The other is a list of a real typed transaction and a made-up old-style one, and a list of the made-up old-style one alone.
- **Made-up transactions and edited headers.** The tests of the canonical encoding use made-up transactions, which were never sent. The old-style transaction has the right nine fields and a fake signature. The typed "transaction" (`02 01 02 03`) and the single byte (`05`) are stand-in byte strings, not real transactions: only the way they are written is under test. Each test then uses the real header with its transactions root changed to match the list. The ommers and withdrawals tests use the real header with one field changed.

A real proof is accepted, and these are refused: a flipped proof byte, a flipped byte in the public values, another program key, another root, another release's proof (a 1.3.1 proof under 1.3.2's pins and the other way round), a 1.3.2 proof that is altered, public values in another layout, a header that does not hash to the committed value, a transaction list that does not match its root, a header with ommers or withdrawals, a proof under another state root, for another gateway address or for another block's entry, a storage proof from another state, a flipped byte in either proof, a missing proof, and legs that are not the ones recorded. For `verify`, a capital letter in any one of the three fields (proof, header, transactions) is refused. For `verify2`, the same block gets the same answer as `verify`, and these are refused: a hash that differs, a line shorter than the hash, a length that is not digits or reaches past the end, a field that is not whole lowercase hex bytes, and a capital letter in any one field as the caller's runtime would lowercase it.

Legs: for each real block, the legs it recorded are accepted. A leg left out (each in turn), added, repeated, two swapped, the legs of another block, any one of the id, token, account, amount, kind or party changed, are all refused with `the legs are not the ones the block recorded`. A line that is not well formed is refused with `malformed input`: a wrong number of fields, capital letters, a wrong length, an unknown kind, a Canton amount with no point or more than ten digits after it, a payment amount that is not 64 hex digits, a party on a deposit or a payment, empty legs between separators, and an empty node next to another, or an odd-length, prefixed or non-lowercase-hex node, in either proof.

Canonical encoding: `verify` reads the header and the transaction list, writes them again in the one canonical way and refuses them if the result is not the same bytes. That refuses a length written in the long form when the short one fits, a length with a leading zero, a single byte below 0x80 written as a string, an old-style transaction written as a byte string, and `c0` for a block with no transactions (the input is empty then). Each is tested with a header whose transactions root matches the list, so the refusal can only come from the way the list is written. The reasons are the ones above: `the header is malformed` for the header, and `the transactions do not match the header's transactions root` for the list.

The header and transactions of block 1, which the recorded proof covers, were not saved. The proof and block checks in `verify` are therefore tested separately: real proofs for the proof check, and a real block from this project's reth for the block check. A combined test uses the stand-in proof above with a proof check that accepts anything. This replacement requires the `test-proof-check` cargo feature, enabled by the crate's own dev-dependency. The program is built without that feature. It always checks proofs with ZisK 1.3.1, and that check cannot be replaced.

Copyright 2026 Rome Protocol. Licensed under the Apache License 2.0.
