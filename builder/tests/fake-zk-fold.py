#!/usr/bin/env python3
"""Stands in for `zk-fold free-inputs chain`: reads the window's hashes from standard input and prints the rows `<k> <a> <b> <free a> <free b>` that
fold/vectors/acc-v1.json gives for the test leaves (leaf i = SHA-256 of 'ostia-fold-acc-v1 leaf i'). Exits 2 for any other hashes."""
import hashlib, json, sys
from pathlib import Path

vectors = json.loads((Path(__file__).resolve().parents[2] / "fold/vectors/acc-v1.json").read_text())
if sys.argv[1:] != ["free-inputs", "chain"]:
    sys.exit("usage: free-inputs chain")
hashes = [x.strip() for x in sys.stdin if x.strip()]
want = [hashlib.sha256(f"ostia-fold-acc-v1 leaf {i}".encode()).hexdigest() for i in range(1, len(hashes) + 1)]
if hashes != want:
    sys.exit("not the test leaves")
plan = next(p for p in vectors["plans"] if p["shape"] == "chain" and p["count"] == 8)
for k, f in enumerate(plan["folds"][:len(hashes) - 1], 1):
    print(k, f["a"], f["b"], ",".join(f["freeInputsA"]), ",".join(f["freeInputsB"]))
