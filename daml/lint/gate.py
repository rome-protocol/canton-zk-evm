#!/usr/bin/env python3
"""The gate over daml-lint's findings.

FINDINGS.json is daml-lint's own JSON output. SUPPRESSIONS.json is a list of reviewed entries
{"rule", "file", "message_contains", "reason"}: an entry covers the findings of that rule in that file whose message contains the text
(the message names the template, choice or function, so an entry does not move with the line numbers).

Exit 1 when a finding of high or critical severity is not covered, when a file could not be parsed, when an entry has no reason, or when an
entry covers no finding (a stale entry is removed, so the file only ever holds what is still true). Findings of lower severity never fail.
With --sarif-in and --sarif-out the covered results of the SARIF file get a SARIF `suppressions` entry with the reason, which GitHub code
scanning shows as a closed alert.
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
    report = json.load(open(args[0]))
    entries = json.load(open(args[1]))
    bad = 0

    for i, e in enumerate(entries):
        if not all(isinstance(e.get(k), str) and e[k].strip() for k in ("rule", "file", "message_contains", "reason")):
            print(f"FAIL: suppression entry {i} needs a rule, file, message_contains and a reason: {e}")
            bad += 1
    if bad:
        return 1

    for p in report.get("parseErrors") or []:
        print(f"FAIL: could not be parsed: {p}")
        bad += 1

    used = [False] * len(entries)
    open_high = []
    for f in report["findings"]:
        hit = [i for i, e in enumerate(entries) if covers(e, f["detector"], f["file"], f["message"])]
        for i in hit:
            used[i] = True
        if f["severity"] in FAILING and not hit:
            open_high.append(f)
    for f in open_high:
        print(f"FAIL: {f['file']}:{f['line']} {f['detector']} ({f['severity']}): {f['message']}")
    for i, e in enumerate(entries):
        if not used[i]:
            print(f"FAIL: suppression for {e['rule']} in {e['file']} ({e['message_contains']!r}) matches no finding: remove it")
            bad += 1
    bad += len(open_high)

    if sarif_in:
        sarif = json.load(open(sarif_in))
        for run in sarif["runs"]:
            for r in run["results"]:
                uri = r["locations"][0]["physicalLocation"]["artifactLocation"]["uri"]
                for e in entries:
                    if covers(e, r["ruleId"], uri, r["message"]["text"]):
                        r["suppressions"] = [{"kind": "external", "status": "accepted", "justification": e["reason"]}]
                        break
        json.dump(sarif, open(sarif_out, "w"), indent=1)

    total = len(report["findings"])
    print(f"daml-lint: {total} finding(s), {sum(used)} suppression(s) in use, {len(open_high)} high or critical not suppressed")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
