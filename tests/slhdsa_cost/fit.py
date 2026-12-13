#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
"""The fit of the SLH-DSA cost measurement (tests/slhdsa_cost): data/runs.csv in, data/fit.json and RESULTS.md out. Every sum is exact (fractions), so the same runs.csv
gives the same bytes anywhere. It exits non-zero when a rule fails. --self-test runs the worked example (C5, C6a to C6c); --check makes fit.json again in a temporary
folder and fails on any difference from the committed one (tests/static.sh)."""
import csv
import json
import os
import sys
import tempfile
from fractions import Fraction as F
from math import ceil

HERE = os.path.dirname(os.path.abspath(__file__))
UPG = F(26696, 10)  # cost units per gas (guest/mldsa/README.md, "Method")
SETS = ("128s", "192s", "256s")
CRATES = {"0": "fips205", "1": "slh-dsa"}
# the most SHA-256 compressions of one check at the empty message, from FIPS 205 Table 2 (fips205 hashes the seed block in every call, slh-dsa once)
MAX = {"fips205": {"128s": 7715, "192s": 10534, "256s": 15884}, "slh-dsa": {"128s": 3893, "192s": 5268, "256s": 7943}}

def fail(msg):
    sys.exit("FAIL: " + msg)

def msg_blocks(s, length):  # C5: compressions of the message hash
    return ceil(F(length + 59, 64)) if s == "128s" else 0

def base(a, b, mx):  # C6a
    return ceil((a + b * mx) / UPG)

def per_word(units):  # C6b
    return max(6, ceil(F(units) / UPG))

def gas_floor(base128, pw):  # C6c: P3 V6 for 0x7715 (key 32 bytes, signature 7,856, message word 32)
    return base128 + pw * 1 + 30 + 6 * 1

def gas_g(base128, pw):  # C6c: the floor up to a multiple of 100
    return ceil(F(gas_floor(base128, pw), 100)) * 100

def self_test():
    assert [msg_blocks("128s", n) for n in (5, 6, 69, 70)] == [1, 2, 2, 3], "C5: M(L)"
    assert msg_blocks("192s", 70) == 0 and msg_blocks("256s", 70) == 0
    b, pw = base(F(10_000_000), F(10_000), 7715), per_word(13_688)
    assert (b, pw, gas_floor(b, pw), gas_g(b, pw)) == (32_646, 6, 32_688, 32_700), "C6a to C6c"
    print("fit.py self-test: ok")

def load(path):
    runs, mlen, dup = {}, {}, 0
    for r in csv.DictReader(open(path)):
        k = (r["set"], r["mode"], r["n"], r["input"])
        v = (int(r["units"]), int(r["sha256f"]))
        if k in runs:
            if runs[k] != v:
                fail("C1: the run %s gave %s and then %s" % (k, runs[k], v))
            dup += 1
        runs[k] = v
        mlen[(r["set"], r["input"])] = int(r["msg_len"])
    if not dup:
        fail("C1: no input was run twice")
    return runs, mlen

def checks(runs, mlen, s, mode):  # C1, C2: {input: (units, compressions, msg_len)} of one check
    out = {}
    for (st, md, n, inp), (u1, f1) in runs.items():
        if (st, md, n) == (s, mode, "1"):
            u0, f0 = runs[(s, mode, "0", inp)]
            if f1 <= f0:
                fail("C2: %s %s: the sha256f count with n = 1 (%d) is not above n = 0's (%d)" % (s, inp, f1, f0))
            out[inp] = (u1 - u0, f1 - f0, mlen[(s, inp)])
    return out

def least_squares(pts):  # C3
    n, sx, sy = len(pts), sum(x for x, _ in pts), sum(y for _, y in pts)
    sxy, sxx = sum(x * y for x, y in pts), sum(x * x for x, _ in pts)
    b = F(n * sxy - sx * sy, n * sxx - sx * sx)
    return (sy - b * sx) / n, b

def fit_set(runs, mlen, crate, mode, s):
    ck = checks(runs, mlen, s, mode)
    mx = MAX[crate][s]
    top = max(c - msg_blocks(s, ln) + msg_blocks(s, 0) for _, c, ln in ck.values())  # C4: the count at the empty message
    if top > mx:
        fail("C4: %s %s has a count above the maximum %d: %d" % (crate, s, mx, top))
    a, b = least_squares([(c, u) for u, c, ln in ck.values() if ln == 0])
    resid = max(abs(u - a - b * c) / u for u, c, ln in ck.values() if ln == 0)
    if resid > F(1, 100):
        fail("C3: %s %s: the largest residual is %.4f %%, above 1 %%" % (crate, s, float(resid) * 100))
    slopes = []
    for key in sorted({i.rsplit("-m", 1)[0] for i in ck if ck[i][2] > 0}):  # C5, C5a
        u = {ln: units - b * (c - msg_blocks(s, ln)) for i, (units, c, ln) in ck.items() if i.rsplit("-m", 1)[0] == key}
        slope = (u[102400] - u[1024]) / (102400 - 1024)
        line0 = u[1024] - slope * 1024
        if abs(u[0] - line0) > line0 / 100:
            fail("C5a: %s %s %s: the 0-byte run is not within 1 %% of the key's line" % (crate, s, key))
        slopes.append(slope * 32)
    return {"a": a, "b": b, "max": mx, "residual": resid, "cost": a + b * mx, "wordUnits": max(slopes)}

def compute(runs, mlen):
    if not any(k[1:3] == ("2", "1") for k in runs):
        fail("C8: mode 2 with n = 1 was not run")
    for (s, md, n, inp), (u1, f1) in runs.items():  # C8, C8a
        if md == "2" and n == "1":
            u0, f0 = runs[(s, md, "0", inp)]
            if f1 - f0 != 1000 or not 8784 * 1000 <= u1 - u0 <= 10500 * 1000:
                fail("C8/C8a: mode 2 added %d compressions and %d units" % (f1 - f0, u1 - u0))
    res, detail, built = {}, {}, [(m, c) for m, c in CRATES.items() if any(k[1] == m for k in runs)]
    for mode, crate in built:
        sets = {s: fit_set(runs, mlen, crate, mode, s) for s in SETS}
        bases = {s: base(sets[s]["a"], sets[s]["b"], sets[s]["max"]) for s in SETS}
        pw = per_word(max(v["wordUnits"] for v in sets.values()))
        out = {"base" + s: bases[s] for s in SETS}
        out.update(perWord=pw, G=gas_g(bases["128s"], pw))
        for s in SETS:
            out[s] = {"a": float(round(sets[s]["a"], 4)), "b": float(round(sets[s]["b"], 4)), "max": sets[s]["max"], "residual": float(round(sets[s]["residual"], 6))}
        res[crate], detail[crate] = out, sets
    if len(detail) == 2:
        res["ratio"] = {s: float(round(detail["slh-dsa"][s]["cost"] / detail["fips205"][s]["cost"], 4)) for s in SETS}
    return res, detail

def results_md(res, detail):
    rows = ["# The cost of one SLH-DSA check in ZisK", "", "Made by `fit.py` from `data/runs.csv`. Units are ZisK cost units; one gas is 2,669.6 units.", ""]
    rows += ["| Crate | Set | a | b | max compressions | residual | cost at max (units) | base (gas) |", "|---|---|---|---|---|---|---|---|"]
    rows += ["| %s | %s | %.1f | %.2f | %d | %.4f %% | %d | %d |" % (c, s, v["a"], v["b"], v["max"], float(v["residual"]) * 100, v["cost"], res[c]["base" + s]) for c, sets in detail.items() for s, v in sets.items()]
    rows += ["", "| Crate | per word (gas) | G for 0x7715 |", "|---|---|---|"] + ["| %s | %d | %d |" % (c, res[c]["perWord"], res[c]["G"]) for c in detail]
    if "ratio" in res:
        rows += ["", "| Set | slh-dsa / fips205 at the maximum |", "|---|---|"] + ["| %s | %.4f |" % (s, res["ratio"][s]) for s in SETS]
        rows += ["", "The 128s ratio decides the design's 30 percent test (D5)."]
    return "\n".join(rows) + "\n"

def main():
    arg = sys.argv[1] if len(sys.argv) > 1 else ""
    if arg == "--self-test":
        return self_test()
    if arg not in ("", "--check"):
        sys.exit("usage: fit.py [--self-test | --check]")
    runs, mlen = load(os.path.join(HERE, "data", "runs.csv"))
    res, detail = compute(runs, mlen)
    text = json.dumps(res, indent=2, sort_keys=True) + "\n"
    if arg == "--check":
        with tempfile.TemporaryDirectory() as tmp:
            p = os.path.join(tmp, "fit.json")
            open(p, "w").write(text)
            if open(p).read() != open(os.path.join(HERE, "data", "fit.json")).read():
                fail("data/fit.json is not what data/runs.csv gives: run tests/slhdsa_cost/fit.py")
        print("fit.py --check: ok")
        return
    open(os.path.join(HERE, "data", "fit.json"), "w").write(text)
    open(os.path.join(HERE, "RESULTS.md"), "w").write(results_md(res, detail))


main()
