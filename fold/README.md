# The fold client

Checkpoints, the folded proofs this folder builds, are coming and are not live on Ostia TestNet yet.

`prover/fold-one.sh` folds two proofs on the prover and gives the result to the builder. It is the command side of the builder's `--fold-cmd`
contract: the caller runs `<cmd> --free-a <w,x,y,z> --free-b <w,x,y,z> <out> <a> <b>`, each operand is `leaf:<sha256>` or `fold:<sha256>` (the left operand of a left chain is the
accumulator, a `fold:`), and `<out>` is a path on the builder's machine. The command exits 0 only after `<out>` holds the fold proof, and prints
that file's SHA-256 as its one line on stdout. Everything else it says goes to stderr.

There is no fold service. The operands go by hash, and the script runs `cargo-zisk remote aggregate`, a client of the coordinator's aggregate job:
the fold runs in the worker that stays loaded, about 50 ms of GPU and under 0.1 s as the client sees it. The one-process form
(`cargo-zisk aggregate`) cannot start beside the leaf worker, which holds nearly all of the card's memory, so it is not used.

```
prover/fold-one.sh --prover-lock <file> --free-a <w,x,y,z> --free-b <w,x,y,z> <out> leaf:<sha256> fold:<sha256>
```

## The free inputs

The fold circuit takes four free inputs from each side (`free-inputs = 4` in `ostia_fold.toml`), and ZisK refuses a side that does not bring exactly
four. Two hashes do not give them, so the caller, which knows the window, passes them: `--free-a` and `--free-b`, each four decimal u64 values,
comma-separated, as `cargo-zisk` takes them. Per `SPEC.md` section 10 they are `acc_(i-1)` for `leaf:i` and `0,0,0,0` for a fold; `zk-fold
free-inputs chain` computes them from the window's block hashes. The script checks the form and passes them through; a missing or malformed value
is refused before anything runs.

## Where an operand comes from

In this order, and a copy that is not the right bytes (the SHA-256 of the file is not the operand's hash, or the file is over 1 MiB) is skipped,
so no source needs trust:

1. the local archive, `CZE_ARCHIVE_DIR`, laid out as `leaf/<sha[0:2]>/<sha>` and `fold/<sha[0:2]>/<sha>`;
2. the cache, `CZE_FOLD_CACHE` (default `<prover state>/fold-cache`, the same layout). Files older than `CZE_FOLD_CACHE_DAYS` (default 2) are removed
   at each call;
3. the archive's read base, `CZE_ARCHIVE_READ_BASE`, `https://` only, the same layout under it (`<base>/leaf/<sha[0:2]>/<sha>`), at most 1 MiB. A fetched
   operand is put in the cache. The leaves from before the local archive existed are only here.

Both operands are looked for before anything runs. An operand that is certainly in no copy is not a plain failure: for each one the script
prints `missing <operand>` on stdout, aggregates nothing, leaves no `<out>`, and exits 4, which is the caller's cue to prove a lost leaf again or
restart a window for a lost fold. "Certainly" means neither local source holds it and the read base answered 404 (or none is set); a copy at the
read base with the wrong hash or over 1 MiB counts as missing. If a fetch timed out, did not connect or answered anything other than 200 or 404
(a 5xx, a 403), the question is open: the script exits 1, names nothing, and the caller retries, even if the other operand is certainly missing.
Every other failure exits 1 as well.

## The prover lock

One GPU serves leaf proofs and folds, and a busy worker answers "insufficient ready capacity", which the builder reads as "no worker". So the fold
runs under the same lock as every leaf job: `flock` on the file named by `--prover-lock <file>` (or `CZE_PROVER_LOCK`), the file the builder's
`--prover-lock` names. The lock is taken around the aggregate call only (the fetch of operands is outside it), one fold per hold, and is let go
before the hash is printed. `CZE_FOLD_TIMEOUT` seconds is given to each step of the call: `--timeout` for the job and `--request-timeout` for the
upload and the submit (plus a 10 s connect), so the call is bounded by a few times the setting, and a stalled coordinator cannot hold the lock
longer than that. A fold waits up to `CZE_PROVER_LOCK_WAIT` seconds (default 600) and
then fails; a leaf waits at most one fold. A call with no lock named is refused; `--no-prover-lock` runs it anyway, for a prover that is idle.

The caller must not hold the lock around this command: the script opens the file again, and would wait on its caller until the wait runs out.
The script does not look at any leaf-priority marker beside the lock file (such as a `<lock>.want`): that gate belongs to the caller, which has
to check it before it starts this command. The fetches run between that check and the `flock`, and when a leaf lets go, a fold already waiting
in `flock` can take the lock before a leaf that polls; that leaf then waits one fold. If this script is killed during the call, `cargo-zisk`
keeps the lock until it ends, as it holds the GPU.

## The aggregation file

`CZE_FOLD_AGG_TOML` is required: the `ostia_fold.toml` of the fold setup's own folder, `<programs>/aggregations/ostia_fold.toml`, which
`prover/fold-setup.sh` leaves at `<out>/run-1/programs/`. The script refuses a path that is not laid out so (`<programs>/Cargo.toml`,
`aggregations/circuits/` and the guest's ELF at `target/elf/riscv64ima-zisk-zkvm-elf/release/zec-reth`). The repository's own copy of the toml is
not used: ZisK resolves the aggregation on the calling machine, taking the toml's grandparent as the guest workspace, and the recurser it makes is
fixed by those templates, the allow-list's program key and the local proving key, so only the setup's own copy is the circuit the prover has.

The calling machine needs, all of it checked or used inside the lock and before the job (so it counts in what a waiting leaf sees):

- `cargo`, for the `cargo metadata` that finds the guest's ELF (the script refuses without it);
- the guest's ELF in that folder, and the guest's ROM setup in ZisK's cache: the CLI does not derive the program key from the ELF, it reads it
  from the cache keyed by the ELF's hash and fails with "ROM merkle setup has not been performed yet" when it is absent. `prover/fold-setup.sh`
  makes it with `cargo-zisk setup -e <ELF>`;
- the local proving key under `ZISK_HOME` (`ZISK_DIR`, as for the other prover scripts) with this circuit's recurser files: `cargo-zisk setup
  --recursive` has to have run on this machine, even with a remote coordinator.

The simplest way to have all of it is to run with `ZISK_DIR=<out>/run-1/home`, the home the setup ran in (`ZISK_CACHE_DIR` defaults to
`$ZISK_HOME/cache`): the key link, the ROM cache and the recurser are all there.

The call runs the way the setup does: from `<programs>`, with absolute paths, and with `CARGO_TARGET_DIR` and `CARGO_BUILD_TARGET_DIR` unset, so
that a caller with either set still finds the guest's ELF where the setup left it.

## Settings

| Setting | Default | |
|---|---|---|
| `CZE_ARCHIVE_DIR` | none | the local archive |
| `CZE_FOLD_CACHE`, `CZE_FOLD_CACHE_DAYS` | `<state>/fold-cache`, 2 | the cache and the age it keeps |
| `CZE_ARCHIVE_READ_BASE` | none | the read base, `https://` |
| `CZE_FOLD_FETCH_TIMEOUT` | 60 | seconds for one fetch |
| `CZE_PROVER_LOCK`, `CZE_PROVER_LOCK_WAIT` | none, 600 | the lock file and the wait |
| `CZE_FOLD_AGG_TOML` | none, required | the setup's `<programs>/aggregations/ostia_fold.toml`, given to `-a` |
| `CZE_FOLD_TIMEOUT` | 60 | seconds for each step of the aggregate call (`--timeout` and `--request-timeout`) |
| `ZISK_COORDINATOR_URL` | `http://127.0.0.1:7000` | as for the other prover scripts |

## Checks

`tests/fold_one_static.sh` (workflow `fold-exec.yml`) runs the script against stand-ins for `cargo-zisk`, `cargo`, `curl` and `sha256sum` and the real
`flock`: the operands' order, the one line of stdout, the free inputs (four per side, per side, bad forms refused; the stand-in refuses a call
without them), the order of the sources, a wrong hash or an oversize copy refused and not cached, an `http://` base refused, the lock (a fold waits
for a holder, a wait that runs out fails, the lock is free afterwards and before the result is hashed, a child left by the call does not keep it),
the aggregation file (unset, or not laid out as the setup leaves it, refused), the call's folder and environment, the cache's age, an operand in
no copy (exit 4 and the `missing` lines for one or both, a wrong or oversize copy at the read base included, and exit 1 with no line when the
read base times out or answers a 5xx or 403), the output written through a temporary file, and every failure leaving no output.

It does not show that a real ZisK accepts the call. Not yet checked on a real prover: that `cargo-zisk remote aggregate` takes the setup's toml and
the free inputs as laid out here, and that it sends the proofs from a machine other than the prover's, which is the first live test fold.
