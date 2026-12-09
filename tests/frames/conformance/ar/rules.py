#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
"""
Turn a fill of the adapter vectors into the fixtures of this folder.

    rules.py OUT [DEST]     DEST defaults to the folder of this file's sibling `..`/ar's fixtures: state_tests/ and blockchain_tests/

Every invalid case gets `expectRule`, the rule of the core crate (or of an engine's adapter) it must be refused for, from RULES.tsv: one
line per vector, `substring of the test id`, a tab, the rule. A case that is invalid and matches no line is an error, so a new
invalid vector cannot be added without its rule. The fixtures are the state tests, and the blockchain tests of the vectors that need
blocks (the files of `test_adapter_transition`).
"""
import json
import shutil
import sys
from pathlib import Path

here = Path(__file__).resolve().parent
out = Path(sys.argv[1])
dest = Path(sys.argv[2]) if len(sys.argv) > 2 else here / "fixtures"
rules = []
for line in (here / "RULES.tsv").read_text().splitlines():
    if line.strip() and not line.startswith("#"):
        key, rule = line.split("\t")
        rules.append((key, rule))


def rule_for(test_id: str) -> str:
    hits = [r for k, r in rules if k in test_id]
    if not hits:
        raise SystemExit(f"no rule in RULES.tsv for the invalid vector {test_id}")
    return hits[0]


if dest.exists():
    shutil.rmtree(dest)
count = 0
for fmt in ("state_tests", "blockchain_tests"):
    for src in sorted((out / fmt).rglob("*.json")):
        # A fill writes .../adapter_transition/<test name>.json: the module is a folder of the path, never in the file's name.
        transition = "adapter_transition" in src.relative_to(out / fmt).parts
        if (fmt == "blockchain_tests") != transition:
            continue
        data = json.loads(src.read_text())
        for test_id, test in data.items():
            # The sender's key is the framework's own test key: the transaction is already signed in `txbytes`, and an engine never reads it.
            if isinstance(test.get("transaction"), dict):
                test["transaction"].pop("secretKey", None)
            if fmt == "state_tests":
                for entries in test["post"].values():
                    for e in entries:
                        if "expectException" in e:
                            e["expectRule"] = rule_for(test_id)
            else:
                for b in test["blocks"]:
                    if "expectException" in b:
                        b["expectRule"] = rule_for(test_id)
            count += 1
        target = dest / fmt / src.relative_to(out / fmt)
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(json.dumps(data, indent=2) + "\n")
# The pin of the folder: the SHA-256 of each file, paths relative to the folder, sorted (`check.sh` checks it).
import hashlib

lines = [f"{hashlib.sha256(f.read_bytes()).hexdigest()}  {f.relative_to(dest).as_posix()}" for f in sorted(dest.rglob("*.json"))]
(here / "MANIFEST.sha256").write_text("\n".join(lines) + "\n")
print(f"{count} tests written to {dest}")
