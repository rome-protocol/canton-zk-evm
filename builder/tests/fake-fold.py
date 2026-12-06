#!/usr/bin/env python3
"""Stands in for the fold command (prover/fold-one.sh): --free-a <w,x,y,z> --free-b <w,x,y,z> <out> <a> <b>. Like the real one it refuses a call without the four free
inputs of each side (exit 1). Writes `FOLD <a> <b>` to <out> and prints its SHA-256. It takes the flock on $CZE_PROVER_LOCK for the fold and holds it for
$FAKE_FOLD_HOLD seconds. Logs "<a> <b> <time> <free a> <free b>" to $FAKE_FOLD_LOG. $FAKE_FOLD_MISSING: exits 4 and names that operand."""
import fcntl, hashlib, os, re, sys, time

args, free = sys.argv[1:], {}
while args and args[0] in ("--free-a", "--free-b"):
    free[args[0]], args = args[1], args[2:]
FOUR = re.compile(r"^[0-9]+(,[0-9]+){3}$")
if len(args) != 3 or not all(FOUR.match(free.get(k, "")) for k in ("--free-a", "--free-b")):
    print("FAIL: --free-a is four decimal u64 values, comma-separated", file=sys.stderr)
    sys.exit(1)
out, a, b = args
if os.environ.get("FAKE_FOLD_MISSING") in (a, b):
    print("missing " + os.environ["FAKE_FOLD_MISSING"])
    sys.exit(4)
lock = None
if os.environ.get("CZE_PROVER_LOCK"):
    lock = open(os.environ["CZE_PROVER_LOCK"], "a+")
    fcntl.flock(lock, fcntl.LOCK_EX)
with open(os.environ["FAKE_FOLD_LOG"], "a") as log:
    log.write(f"{a} {b} {time.time()} {free['--free-a']} {free['--free-b']}\n")
time.sleep(float(os.environ.get("FAKE_FOLD_HOLD", "0")))
data = f"FOLD {a} {b}".encode()
open(out, "wb").write(data)
print(hashlib.sha256(data).hexdigest())
