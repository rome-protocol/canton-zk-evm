# The fold client

`prover/fold-one.sh` folds two proofs on the prover and gives the result to the builder. It is the command side of the builder's `--fold-cmd`
contract: the builder calls `<cmd> <out> <a> <b>`, each operand is `leaf:<sha256>` or `fold:<sha256>` (the left operand of a left chain is the
accumulator, a `fold:`), and `<out>` is a path on the builder's machine. The command exits 0 only after `<out>` holds the fold proof, and prints
that file's SHA-256 as its one line on stdout. Everything else it says goes to stderr.

There is no fold service. The operands go by hash, and the script runs `cargo-zisk remote aggregate`, a client of the coordinator's aggregate job:
the fold runs in the worker that stays loaded, about 50 ms of GPU and under 0.1 s as the client sees it. The one-process form
(`cargo-zisk aggregate`) cannot start beside the leaf worker, which holds nearly all of the card's memory, so it is not used.

```
prover/fold-one.sh --prover-lock <file> <out> leaf:<sha256> fold:<sha256>
```

## Where an operand comes from

In this order, and a copy that is not the right bytes (the SHA-256 of the file is not the operand's hash, or the file is over 1 MiB) is skipped,
so no source needs trust:

1. the local archive, `CZE_ARCHIVE_DIR`, laid out as `leaf/<sha[0:2]>/<sha>` and `fold/<sha[0:2]>/<sha>`;
2. the cache, `CZE_FOLD_CACHE` (default `<prover state>/fold-cache`, the same layout). Files older than `CZE_FOLD_CACHE_DAYS` (default 2) are removed
   at each call;
3. the archive's read base, `CZE_ARCHIVE_READ_BASE`, `https://` only, the same layout under it (`<base>/leaf/<sha[0:2]>/<sha>`), at most 1 MiB. A fetched
   operand is put in the cache. The leaves from before the local archive existed are only here.

An operand that no source holds with the right hash is a failure: nothing is aggregated, nothing is printed, no `<out>` is left.

## The prover lock

One GPU serves leaf proofs and folds, and a busy worker answers "insufficient ready capacity", which the builder reads as "no worker". So the fold
runs under the same lock as every leaf job: `flock` on the file named by `--prover-lock <file>` (or `CZE_PROVER_LOCK`), the file the builder's
`--prover-lock` names. The lock is held for the aggregate call only, one fold per hold, and is let go before the hash is printed. A fold waits up to
`CZE_PROVER_LOCK_WAIT` seconds (default 600) and then fails; a leaf waits at most one fold. A call with no lock named is refused;
`--no-prover-lock` runs it anyway, for a prover that is idle.

## Settings

| Setting | Default | |
|---|---|---|
| `CZE_ARCHIVE_DIR` | none | the local archive |
| `CZE_FOLD_CACHE`, `CZE_FOLD_CACHE_DAYS` | `<state>/fold-cache`, 2 | the cache and the age it keeps |
| `CZE_ARCHIVE_READ_BASE` | none | the read base, `https://` |
| `CZE_FOLD_FETCH_TIMEOUT` | 60 | seconds for one fetch |
| `CZE_PROVER_LOCK`, `CZE_PROVER_LOCK_WAIT` | none, 600 | the lock file and the wait |
| `CZE_FOLD_AGG_TOML` | `fold/ostia_fold.toml` | the aggregation file given to `-a` |
| `CZE_FOLD_TIMEOUT` | 60 | seconds for the aggregate call (`--timeout`) |
| `ZISK_COORDINATOR_URL` | `http://127.0.0.1:7000` | as for the other prover scripts |

## Checks

`tests/fold_one_static.sh` (workflow `fold-exec.yml`) runs the script against stand-ins for `cargo-zisk` and `curl` and the real `flock`: the
operands' order, the one line of stdout, the order of the sources, a wrong hash or an oversize copy refused and not cached, an `http://` base
refused, the lock (a fold waits for a holder, a wait that runs out fails, the lock is free afterwards), and every failure leaving no output.

It does not show that a real ZisK accepts the call. Not yet checked on a real prover: that `-a` takes `fold/ostia_fold.toml` as it takes a toml
beside its `circuits/` folder (the setup of `prover/fold-setup.sh` puts the file beside them), and that `cargo-zisk remote aggregate` sends the
proofs from a machine other than the prover's, which is the first live test fold.
