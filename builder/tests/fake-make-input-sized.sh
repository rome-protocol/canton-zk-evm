#!/usr/bin/env bash
# Like fake-make-input.sh, and it also says how the stand-in emulator treats this block: FAKE_STEPS_DIR/<block hash> gets the line the
# emulator reads, built from FAKE_TX_PLAN (a JSON file: transaction hash -> {"steps": n, "abort": "heap"|"fail", "sleep": seconds, "cost": units}; a transaction
# not in it takes 100 steps and 3 cost units a step): the steps and the costs are summed over the block's transactions, and the first abort or sleep of any of them applies.
set -euo pipefail
"$(dirname "$0")/fake-make-input.sh" "$@"
python3 - "$1" "$4" "$(dirname "$0")" <<'PY'
import json, os, sys
sys.path.insert(0, sys.argv[3])
import fake_block
_, hashes, _ = fake_block.read(sys.argv[1])   # the transaction hashes of the raw block
plan = json.load(open(os.environ["FAKE_TX_PLAN"])) if os.environ.get("FAKE_TX_PLAN") else {}
words, steps, cost = [], 0, 0
for h in hashes:
    p = plan.get(h, {})
    steps += p.get("steps", 100)
    cost += p.get("cost", 3 * p.get("steps", 100))
    for k in ("abort", "sleep"):
        if k in p and not any(w.startswith(k + "=") for w in words):
            words.append(f"{k}={p[k]}")
open(os.path.join(os.environ["FAKE_STEPS_DIR"], open(sys.argv[2]).read().strip()), "w").write(f"steps={steps} cost={cost} " + " ".join(words) + "\n")
PY
