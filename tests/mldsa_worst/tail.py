#!/usr/bin/env python3
# tail.py [DIR]: the tail allowance of the ML-DSA prices (README.md, "The tail allowance").
#
# The directed search counts, for random key seeds (rho: the extra 24-byte SHAKE128 chunks ExpandA needs over its k*l matrix entries) and for random challenges (c-tilde: the
# bytes SampleInBall rejects), a score per try and writes the histogram of the scores (directed/*.hist of run.sh; the ones the prices were made from are in data/). The emulator
# ran the best seeds and challenges the search found, so the margin covers the highest score found, S_found. A longer search finds a higher one. Both scores have an exact
# distribution, so the allowance is worked out from it, not fitted:
#
#   rho: one matrix entry draws 24-byte chunks (8 candidates of 23 bits each) until 256 are below q = 8,380,417; a candidate is rejected with probability 8191 / 2^23. The entry
#        needs m extra chunks or fewer when at most 8m of its first 256 + 8m candidates are rejected: P(extra <= m) = P(Bin(256 + 8m, 8191 / 2^23) <= 8m). The score of a key seed
#        is the sum over its k*l entries: the entry's distribution convolved k*l times (16, 30 and 56 entries), about a binomial of k*l tries with probability 0.221271.
#   c-tilde: SampleInBall draws a byte for each i from 256 - tau to 255 and rejects it when it is above i, which has probability (255 - i) / 256; the rejected bytes of one i are
#        a geometric count. The score of a challenge is the sum over the tau values of i (39, 49 and 60).
#
#   1. S_40 is the highest score whose probability of that score or above, times 2^40, is at least 1: the highest score a search of 2^40 tries is expected to find (what a few
#      thousand core-hours count natively);
#   2. the excess S_40 - S_found, if positive, is priced at COST_PER_STEP[kind] cost units for each step (see below), converted at 2,669.6 units per gas;
#   3. the allowance of a level is the sum over the two inputs, rounded up to the next multiple of 5 gas;
#   4. the histograms are the check: each bin with an expected count of 1,000 or more is within MAX_Z standard deviations (Poisson) of the exact distribution's count.
#
# Cost of a step: an extra chunk of ExpandA is 12,081, 7,951 and 12,233 cost units in the directed run at -44, -65 and -87 (class 15, the slope of cost against score; 41,513 / 7 =
# 5,930 of it is the accelerated Keccak-f that one chunk in seven costs): 12,300 is used for all three levels. A rejected byte of SampleInBall is 106, 1,189 and 206 units
# (class 16): 1,300 is used.
import ast, functools, math, os, re, sys
from fractions import Fraction

RATIO = 2669.6
SEARCH = 2 ** 40
COST_PER_STEP = {"rho": 12_300, "ctilde": 1_300}
ROUND_TO = 5
MAX_Z = 5.0
MIN_EXPECTED = 1000
# level: (k * l matrix entries, tau)
LEVELS = {44: (16, 39), 65: (30, 49), 87: (56, 60)}
REJECT = Fraction(8191, 2 ** 23)
LENGTH = 200  # scores above this have probability far below 2^-40
ENTRY_MAX = 60  # extra chunks of one entry; the probability of more is far below 2^-40

def read(path):
    text = open(path).read()
    tried = int(re.search(r"(\d+) tried", text).group(1))
    hist = ast.literal_eval(text[text.index("{"):text.rindex("}") + 1])
    return tried, hist

def convolve(a, b):
    out = [0.0] * LENGTH
    for i, x in enumerate(a):
        if x:
            for j, y in enumerate(b):
                if i + j >= LENGTH:
                    break
                out[i + j] += x * y
    return out

def entry_pmf():
    # above[m + 1] = P(extra > m) = P(Bin(256 + 8m, REJECT) > 8m), exactly; above[0] = 1
    above = [Fraction(1)]
    for m in range(ENTRY_MAX + 1):
        n = 256 + 8 * m
        above.append(sum(math.comb(n, j) * REJECT ** j * (1 - REJECT) ** (n - j) for j in range(8 * m + 1, n + 1)))
    return [float(above[m] - above[m + 1]) for m in range(ENTRY_MAX)]

def rho_pmf(entries):
    one = entry_pmf()
    out = [1.0] + [0.0] * (LENGTH - 1)
    for _ in range(entries):
        out = convolve(out, one)
    return out

def ctilde_pmf(tau):
    out = [1.0] + [0.0] * (LENGTH - 1)
    for i in range(256 - tau, 256):
        p = (255 - i) / 256
        out = convolve(out, [(1 - p) * p ** r for r in range(LENGTH)])
    return out

@functools.lru_cache(maxsize=None)
def pmf(kind, level):
    entries, tau = LEVELS[level]
    return rho_pmf(entries) if kind == "rho" else ctilde_pmf(tau)

def highest_expected(dist):
    # the highest score s with P(score >= s) * 2^40 >= 1
    tail = 0.0
    for s in range(len(dist) - 1, -1, -1):
        tail += dist[s]
        if tail * SEARCH >= 1:
            return s
    return 0

def worst_z(dist, tried, hist):
    worst = 0.0
    for s, c in hist.items():
        e = dist[s] * tried
        if e >= MIN_EXPECTED:
            worst = max(worst, abs(c - e) / math.sqrt(e))
    return worst

def allowance(folder):
    out = {}
    for level in LEVELS:
        gas = 0.0
        notes = []
        for kind in ("rho", "ctilde"):
            tried, hist = read(os.path.join(folder, "%s%d.hist" % (kind, level)))
            dist = pmf(kind, level)
            z = worst_z(dist, tried, hist)
            if z > MAX_Z:
                raise SystemExit("%s%d.hist is %.1f standard deviations from the exact distribution (limit %.1f)" % (kind, level, z, MAX_Z))
            found = max(hist)
            s40 = highest_expected(dist)
            extra = max(0, s40 - found)
            g = extra * COST_PER_STEP[kind] / RATIO
            gas += g
            notes.append("%s: %d tries, highest found %d, highest expected in 2^40 tries %d, %d steps = %.2f gas (histogram within %.1f sd of the exact distribution)" % (kind, tried, found, s40, extra, g, z))
        out[level] = (math.ceil(gas / ROUND_TO) * ROUND_TO, gas, notes)
    return out

if __name__ == "__main__":
    folder = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(os.path.abspath(__file__)), "data")
    for level, (rounded, gas, notes) in allowance(folder).items():
        print("ML-DSA-%d: tail allowance %d gas (%.2f before rounding)" % (level, rounded, gas))
        for n in notes:
            print("   " + n)
