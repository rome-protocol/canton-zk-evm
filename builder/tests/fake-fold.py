#!/usr/bin/env python3
"""Stands in for the fold command (prover/fold-one.sh): <out> <a> <b>. Writes `FOLD <a> <b>` to <out> and prints its SHA-256. Like the real one it takes the flock on
$CZE_PROVER_LOCK for the fold and holds it for $FAKE_FOLD_HOLD seconds. Logs "<a> <b>" to $FAKE_FOLD_LOG. $FAKE_FOLD_MISSING: exits 4 and names that operand."""
import fcntl, hashlib, os, sys, time

out, a, b = sys.argv[1:4]
if os.environ.get("FAKE_FOLD_MISSING") in (a, b):
    print("missing " + os.environ["FAKE_FOLD_MISSING"])
    sys.exit(4)
lock = None
if os.environ.get("CZE_PROVER_LOCK"):
    lock = open(os.environ["CZE_PROVER_LOCK"], "a+")
    fcntl.flock(lock, fcntl.LOCK_EX)
with open(os.environ["FAKE_FOLD_LOG"], "a") as log:
    log.write(f"{a} {b} {time.time()}\n")
time.sleep(float(os.environ.get("FAKE_FOLD_HOLD", "0")))
data = f"FOLD {a} {b}".encode()
open(out, "wb").write(data)
print(hashlib.sha256(data).hexdigest())
