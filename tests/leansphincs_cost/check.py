#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
"""What one 0x81a3 claim check costs in ZisK's emulator, and whether the routed program answers right (tests/leansphincs_cost/measure.sh runs the emulator on the build machine and writes data/runs.csv).

  check.py                  check data/runs.csv
  check.py --self-test      check that this check refuses changed copies of the file
  check.py vectors OUT      write the emulator's inputs of every vector into OUT (the vector files of guest/leansphincs/tests/data): NAME.n0.in and NAME.n1.in, and vectors.tsv (name, verdict)

The vectors are the 59 of guest/leansphincs's tests (the known answer, its 21 rejects, the 37 reference cases: 11 valid). Every one runs at n = 0 and n = 1. The rows are `vector,expect,n,got,units,keccakf`
(the verdict the vector must get, the checks the program counted as accepted, ZisK's cost units of the run, the Keccak-f calls of the accelerator). The check:
  1. every row's answer is right: at n = 0 no check ran (0 accepted), at n = 1 the verdict of the vector;
  2. for each valid vector, the cost of one check (units at n = 1 minus units at n = 0) is in BAND and the Keccak-f calls it adds are exactly PERMUTATIONS (the scheme's 920).
The band: the throwaway measurement of this check at the earlier rev (its program parsed the input once, outside the loop) gave 57,532,860 to 57,551,438 units for the 11 valid vectors; this program
parses it inside the loop (`verify_claim` takes the claim whole), which adds about 0.46 M, and gives 57,996,368 to 58,014,946 with the pinned rev. BAND is [57.5 M, 58.6 M]: the top is 1.0% over the highest
measured, the bottom 0.86% under the lowest. Outside it are the unrouted check (420.1 M), the 144-bit set (51.1 M) and a price of 23,500 gas at 2,669.6 units a gas (62.7 M). The band holds under the
cost model of the emulator pinned in PINS (measure.sh refuses another), and a new pin of leanVM needs a new measurement.
"""
import csv
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
DATA = os.path.join(ROOT, "guest", "leansphincs", "tests", "data")
BAND = (57_500_000, 58_600_000)
PERMUTATIONS = 920
COLUMNS = "vector,expect,n,got,units,keccakf"


def unhex_lines(name):
    with open(os.path.join(DATA, name)) as f:
        return [l.split(" ") for l in f.read().splitlines() if not l.startswith("#")]


def vectors():
    """(name, expected verdict, claim) of the 59 vectors, from the vector files."""
    kat = unhex_lines("known_answer.hex")
    message = bytes((7 * i + 3) % 256 for i in range(40))
    out = [("kat", 1, bytes([40, 40]) + bytes.fromhex(kat[0][0]) + message + bytes.fromhex(kat[1][0]))]
    for name, key, msg, sig in unhex_lines("known_answer_rejects.hex"):
        out.append(("reject_" + name, 0, bytes([40, 40]) + bytes.fromhex(key + msg + sig)))
    for name, verdict, key, msg, sig in unhex_lines("reference.hex"):
        out.append(("ref_" + name, int(verdict == "accept"), bytes([40, 40]) + bytes.fromhex(key + msg + sig)))
    assert len(out) == 59 and sum(v[1] for v in out) == 11 and all(len(v[2]) == 6854 for v in out) and len({v[0] for v in out}) == 59
    return out


def check(path):
    errors = []
    with open(path) as f:
        text = f.read()
    rows = list(csv.DictReader(text.splitlines()))
    if text.splitlines()[0] != COLUMNS:
        errors.append("the header is not " + COLUMNS)
    seen = {}
    for r in rows:
        key = (r["vector"], r["n"])
        if key in seen:
            errors.append("%s n=%s is there twice" % key)
        seen[key] = r
    for name, expect, _ in vectors():
        pair = []
        for n in (0, 1):
            r = seen.pop((name, str(n)), None)
            if r is None:
                errors.append("%s n=%d has no row" % (name, n))
                continue
            pair.append(r)
            if int(r["expect"]) != expect:
                errors.append("%s: the row expects %s, the vector %d" % (name, r["expect"], expect))
            if int(r["got"]) != expect * n:
                errors.append("%s n=%d: %s accepted, expected %d" % (name, n, r["got"], expect * n))
        if expect and len(pair) == 2:
            units, permutations = int(pair[1]["units"]) - int(pair[0]["units"]), int(pair[1]["keccakf"]) - int(pair[0]["keccakf"])
            if not BAND[0] <= units <= BAND[1]:
                errors.append("%s: one check costs %d units, outside %d to %d" % (name, units, *BAND))
            if permutations != PERMUTATIONS:
                errors.append("%s: one check adds %d Keccak-f calls, not %d" % (name, permutations, PERMUTATIONS))
    for key in seen:
        errors.append("%s n=%s is not a vector of the files" % key)
    return errors


def write_vectors(out):
    from keccak_route_input import zisk_input
    os.makedirs(out, exist_ok=True)
    with open(os.path.join(out, "vectors.tsv"), "w") as tsv:
        for name, expect, claim in vectors():
            for n in (0, 1):
                with open(os.path.join(out, "%s.n%d.in" % (name, n)), "wb") as f:
                    f.write(zisk_input(bytes([n]) + claim))
            tsv.write("%s\t%d\n" % (name, expect))
    print("%d vectors in %s" % (len(vectors()), out))


def self_test(path):
    with open(path) as f:
        lines = f.read().splitlines()
    assert check(path) == [], "the file itself fails"
    valid_n1 = next(i for i, l in enumerate(lines) if l.startswith("kat,1,1,"))
    cols = lines[valid_n1].split(",")

    def changed(name, mutate):
        copy = list(lines)
        mutate(copy)
        tmp = os.path.join(os.environ.get("TMPDIR", "/tmp"), "leansphincs_cost_selftest.csv")
        with open(tmp, "w") as f:
            f.write("\n".join(copy) + "\n")
        found = check(tmp)
        os.remove(tmp)
        if not found:
            sys.exit("SELF-TEST FAIL: the check accepted: " + name)
        print("refused: " + name)

    def edit(col, value):
        def go(c):
            r = cols[:]
            r[col] = value
            c[valid_n1] = ",".join(r)
        return go

    changed("a valid vector rejected in the program", edit(3, "0"))
    base = int(lines[valid_n1 - 1].split(",")[4])  # the n = 0 row of the same vector
    changed("a cost one unit over the band", edit(4, str(base + BAND[1] + 1)))
    changed("a cost one unit under the band", edit(4, str(base + BAND[0] - 1)))
    changed("919 Keccak-f calls", edit(5, str(int(cols[5]) - 1)))
    changed("a missing row", lambda c: c.pop(valid_n1))
    changed("a row twice", lambda c: c.append(c[valid_n1]))
    changed("a row of a vector that is not in the files", lambda c: c.append("nothing,1,1,1,57500000,920"))
    print("check.py self-test: ok")


if __name__ == "__main__":
    a = sys.argv[1:]
    sys.path.insert(0, os.path.join(ROOT, "tests"))
    csv_path = os.path.join(HERE, "data", "runs.csv")
    if not a:
        errs = check(csv_path)
        for e in errs:
            print("FAIL:", e, file=sys.stderr)
        if errs:
            sys.exit(1)
        print("data/runs.csv: 118 rows, every verdict right, 11 valid vectors in the band at 920 Keccak-f")
    elif a == ["--self-test"]:
        self_test(csv_path)
    elif len(a) == 2 and a[0] == "vectors":
        write_vectors(a[1])
    else:
        sys.exit(__doc__)
