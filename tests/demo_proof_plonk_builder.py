#!/usr/bin/env python3
"""Part of tests/demo_proof_switch.sh. The builder (builder/builder.py, same arguments) as an old or misconfigured one that sends a block after the switch
with a PLONK proof and no proof hash: the Advance argument has `proofSha256` taken out and a stand-in 1,344-byte proof in `proofHex`. Daml refuses it
before any external call."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "builder"))
import builder

advance = builder.Ledger.advance


def as_plonk(self, chain, argument, command_id=None, *more):
    changed = {k: v for k, v in argument.items() if k != "proofSha256"}
    changed["proofHex"] = "ab" * 1344
    return advance(self, chain, changed, command_id, *more)


builder.Ledger.advance = as_plonk
sys.exit(builder.main())
