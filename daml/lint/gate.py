#!/usr/bin/env python3
"""The gate over daml-lint's findings.

FINDINGS.json is daml-lint's own JSON output. SUPPRESSIONS.json is a list of reviewed entries
{"rule", "file", "message_contains", "reason", "count"}: an entry covers the findings of that rule in that file whose message contains the text.
The message names the template, choice or function and the parameter, divisor or field, so an entry does not move with the line numbers, and a
new finding of the same rule in the same place has another message and is not covered. "count" (default 1) is how many findings the entry was
reviewed for: a finding with the same message as a reviewed one is a new one, so the entry must then cover exactly that many.

Exit 1 when a finding of high or critical severity is not covered, when a file could not be parsed, when an entry has no reason or a bad count, when an
entry covers a different number of findings than its count (none: a stale entry is removed, so the file only ever holds what is still true).
Findings of lower severity never fail on their own, but an entry for one holds to the same count.
With --sarif-in and --sarif-out the SARIF file is written again without the covered results: what goes to code scanning is what no one has reviewed yet
(GitHub does not close an alert for a SARIF `suppressions` entry on a pull request, so a reviewed finding is left out instead of shown as open).
"""
import argparse
import json
import sys

FAILING = {"CRITICAL", "HIGH"}


def covers(entry, rule, file, message):
    return entry["rule"] == rule and entry["file"] == file and entry["message_contains"] in message


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("findings")
    ap.add_argument("suppressions")
    ap.add_argument("--sarif-in")
    ap.add_argument("--sarif-out")
    a = ap.parse_args(argv[1:])
    if (a.sarif_in is None) != (a.sarif_out is None):
        ap.error("--sarif-in and --sarif-out go together")
    sarif_in, sarif_out = a.sarif_in, a.sarif_out
    args = [a.findings, a.suppressions]
    report = json.load(open(args[0], encoding="utf-8"))
    entries = json.load(open(args[1], encoding="utf-8"))
    bad = 0

    for i, e in enumerate(entries):
        if not all(isinstance(e.get(k), str) and e[k].strip() for k in ("rule", "file", "message_contains", "reason")):
            print(f"FAIL: suppression entry {i} needs a rule, file, message_contains and a reason: {e}")
            bad += 1
        n = e.get("count", 1)
        if not (isinstance(n, int) and not isinstance(n, bool) and n >= 1):
            print(f"FAIL: suppression entry {i} has a count that is not a positive whole number: {e}")
            bad += 1
    if bad:
        return 1

    for p in report.get("parseErrors") or []:
        print(f"FAIL: could not be parsed: {p}")
        bad += 1

    used = [0] * len(entries)
    open_high = []
    for f in report["findings"]:
        hit = [i for i, e in enumerate(entries) if covers(e, f["detector"], f["file"], f["message"])]
        for i in hit:
            used[i] += 1
        if f["severity"] in FAILING and not hit:
            open_high.append(f)
    for f in open_high:
        print(f"FAIL: {f['file']}:{f['line']} {f['detector']} ({f['severity']}): {f['message']}")
    for i, e in enumerate(entries):
        if not used[i]:
            print(f"FAIL: suppression for {e['rule']} in {e['file']} ({e['message_contains']!r}) matches no finding: remove it")
            bad += 1
        elif used[i] != e.get("count", 1):
            print(f"FAIL: suppression for {e['rule']} in {e['file']} ({e['message_contains']!r}) covers {used[i]} findings and was reviewed for {e.get('count', 1)}: review the new one")
            bad += 1
    bad += len(open_high)

    if sarif_in:
        sarif = json.load(open(sarif_in, encoding="utf-8"))
        for run in sarif["runs"]:
            run["results"] = [r for r in run["results"] if not any(
                covers(e, r["ruleId"], r["locations"][0]["physicalLocation"]["artifactLocation"]["uri"], r["message"]["text"]) for e in entries)]
        json.dump(sarif, open(sarif_out, "w", encoding="utf-8"), indent=1)

    total = len(report["findings"])
    print(f"daml-lint: {total} finding(s), {sum(1 for n in used if n)} suppression(s) in use, {len(open_high)} high or critical not suppressed")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
