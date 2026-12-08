#!/usr/bin/env python3
"""Prints, as Markdown, what the Certora daml-analyzer found in each DAR: the cross-package interactions, by type and by target package.

usage: summary.py ANALYZER_OUT_DIR   (the folder the analyzer wrote its <dar>.json files to)
Informational: it exits 0 whatever the report holds, and 1 only when it finds no report to read.
"""
import glob
import json
import os
import sys


def main(argv):
    if len(argv) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    files = sorted(glob.glob(os.path.join(argv[1], "*.json")))
    if not files:
        print("no analyzer report in " + argv[1])
        return 1
    print("| package | version | cross-package interactions | by type | by target package |")
    print("|---|---|---|---|---|")
    for f in files:
        d = json.load(open(f, encoding="utf-8"))
        p, s = d["analyzedPackage"], d["summary"]
        types = ", ".join(f"{k} {v}" for k, v in sorted(s["byType"].items())) or "none"
        targets = ", ".join(f"{k} {v}" for k, v in sorted(s["byTargetPackage"].items())) or "none"
        print(f"| {p['name']} | {p['version']} | {s['totalInteractions']} | {types} | {targets} |")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
