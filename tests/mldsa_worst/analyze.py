#!/usr/bin/env python3
# analyze.py OUT.csv...: the worst case per level over all the files (the keys, the invalid forms and the directed cases) against rule (c): gas = ceil(units / 2669.6); the price of an input of w words = base0 + 6 * w.
import csv, math, sys, collections
RATIO = 2669.6
BASE0 = {0x12: 23835, 0x13: 37196, 0x14: 56608}
PER_WORD = 6
# The tail allowance of each level, in gas: what a search of 2^40 key seeds and challenges would add to the highest cost this search found. tail.py works it out from the exact
# distributions of the two scores (checked against data/*.hist) and rounds up to the next multiple of 5 (README.md, "The tail allowance"): 15, 25 and 35.
import os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tail
TAIL = {addr: tail.allowance(os.path.join(os.path.dirname(os.path.abspath(__file__)), "data"))[level][0] for addr, level in ((0x12, 44), (0x13, 65), (0x14, 87))}
PERMUTATION = 16  # one more accelerated Keccak-f (41,513 units)
rows = [r for path in sys.argv[1:] for r in csv.DictReader(open(path))]
by = collections.defaultdict(list)
for r in rows:
    by[int(r["addr"])].append(r)
perm = 41513 / RATIO
for addr in (0x12, 0x13, 0x14):
    rs = by[addr]
    best = None
    stat = collections.defaultdict(lambda: [10**18, 0, 0])
    for r in rs:
        u, m = int(r["units"]), int(r["msg_len"])
        w = -(-m // 32)
        g = math.ceil(u / RATIO)
        under = g - (BASE0[addr] + PER_WORD * w)
        if best is None or under > best[0]:
            best = (under, r, g, w)
        k = (r["class"], )
        s = stat[k]
        s[0] = min(s[0], u); s[1] = max(s[1], u); s[2] += 1
    under, r, g, w = best
    print("level %#x: %d cases; worst excess over base0+6w: %d gas (gas %d, words %d, class %s, key %s, len %s, units %s)" % (addr, len(rs), under, g, w, r["class"], r["key"], r["msg_len"], r["units"]))
    zero = [int(r["units"]) for r in rs if r["msg_len"] == "0" and r["class"] == "1"]
    print("   class 1 at 0 B: n=%d min %d max %d spread %d units (%.1f gas)" % (len(zero), min(zero), max(zero), max(zero) - min(zero), (max(zero) - min(zero)) / RATIO))
    t32 = [int(r["units"]) for r in rs if r["msg_len"] == "32" and r["class"] == "1"]
    print("   class 1 at 32 B: n=%d min %d max %d" % (len(t32), min(t32), max(t32)))
    for k, (lo, hi, n) in sorted(stat.items()):
        print("   class %s: n=%d min %d max %d" % (k[0], n, lo, hi))
    # per message length of class 2: the max excess
    per_len = collections.defaultdict(int)
    for r in rs:
        if r["class"] == "2":
            u, m = int(r["units"]), int(r["msg_len"])
            w = -(-m // 32)
            per_len[m] = max(per_len[m], math.ceil(u / RATIO) - (BASE0[addr] + PER_WORD * w))
    print("   class 2 worst excess by message length:", " ".join("%d:%d" % (k, v) for k, v in sorted(per_len.items())))
    margin = max(under, 0) + PERMUTATION + TAIL[addr]
    print("   one accelerated permutation = %.2f gas -> margin = highest excess %d + %d (a permutation) + %d (the tail allowance) = %d; price at 0 B = %d + %d = %d" % (perm, max(under, 0), PERMUTATION, TAIL[addr], margin, BASE0[addr], margin, BASE0[addr] + margin))
