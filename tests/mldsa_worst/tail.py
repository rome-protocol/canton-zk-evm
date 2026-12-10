#!/usr/bin/env python3
# tail.py [DIR]: the tail allowance of the ML-DSA prices (README.md, "The tail allowance").
#
# The directed search counts, for random key seeds (rho: the extra 24-byte SHAKE128 chunks ExpandA needs over its k*l matrix entries) and for random challenges (c-tilde: the
# bytes SampleInBall rejects), a score per try and writes the histogram of the scores (directed/*.hist of run.sh; the ones the prices were made from are in data/). The emulator
# ran the best seeds and challenges the search found, so the margin covers the highest score found, S_found. A longer search finds a higher one. This script extrapolates the
# histogram to a search of 2^40 tries (what an attacker with a few thousand core-hours counts natively) and prices the difference:
#
#   1. the tail of the histogram, from its mode up, over the scores with at least 100 tries, is fitted by a parabola in the logarithm of the count (weights = the counts: the
#      variance of the log of a Poisson count is 1 / count). The tail of a sum of many small rejection counts is shaped like a normal one, which a parabola in the log is;
#   2. the fit gives the expected count of each score in 2^40 tries (the fitted count times 2^40 / tries); S_40 is the highest score whose expected tail count (that score and
#      above) is at least 1;
#   3. the excess S_40 - S_found, if positive, is priced at COST_PER_STEP[kind] cost units for each step (see below), converted at 2,669.6 units per gas;
#   4. the allowance of a level is the sum over the two inputs, rounded up to the next multiple of 5 gas.
#
# Cost of a step: an extra chunk of ExpandA is 12,081, 7,951 and 12,233 cost units in the directed run at -44, -65 and -87 (class 15, the slope of cost against score; 41,513 / 7 =
# 5,930 of it is the accelerated Keccak-f that one chunk in seven costs): 12,300 is used for all three levels. A rejected byte of SampleInBall is 106, 1,189 and 206 units
# (class 16): 1,300 is used.
import ast, math, os, re, sys

RATIO = 2669.6
SEARCH = 2 ** 40
COST_PER_STEP = {"rho": 12_300, "ctilde": 1_300}
MIN_COUNT = 100
ROUND_TO = 5

def read(path):
    text = open(path).read()
    tried = int(re.search(r"(\d+) tried", text).group(1))
    hist = ast.literal_eval(text[text.index("{"):text.rindex("}") + 1])
    return tried, hist

def solve3(a, b):
    # Gaussian elimination with partial pivoting for a 3x3 system
    m = [row[:] + [v] for row, v in zip(a, b)]
    for i in range(3):
        p = max(range(i, 3), key=lambda r: abs(m[r][i]))
        m[i], m[p] = m[p], m[i]
        for r in range(i + 1, 3):
            f = m[r][i] / m[i][i]
            m[r] = [x - f * y for x, y in zip(m[r], m[i])]
    x = [0.0] * 3
    for i in (2, 1, 0):
        x[i] = (m[i][3] - sum(m[i][j] * x[j] for j in range(i + 1, 3))) / m[i][i]
    return x

def fit(hist):
    mode = max(hist, key=hist.get)
    pts = [(s, c) for s, c in sorted(hist.items()) if s >= mode and c >= MIN_COUNT]
    s0 = mode
    a = [[0.0] * 3 for _ in range(3)]
    b = [0.0] * 3
    for s, c in pts:
        x = s - s0
        row = [1.0, x, x * x]
        for i in range(3):
            for j in range(3):
                a[i][j] += c * row[i] * row[j]
            b[i] += c * row[i] * math.log(c)
    return s0, solve3(a, b)

def highest_expected(tried, hist):
    s0, (p0, p1, p2) = fit(hist)
    m = SEARCH / tried
    top = max(hist)
    tail = 0.0
    for s in range(top + 60, s0 - 1, -1):
        x = s - s0
        tail += m * math.exp(p0 + p1 * x + p2 * x * x)
        if tail >= 1:
            return s, top
    return top, top

def allowance(folder):
    out = {}
    for level in (44, 65, 87):
        gas = 0.0
        notes = []
        for kind in ("rho", "ctilde"):
            tried, hist = read(os.path.join(folder, "%s%d.hist" % (kind, level)))
            s40, found = highest_expected(tried, hist)
            extra = max(0, s40 - found)
            g = extra * COST_PER_STEP[kind] / RATIO
            gas += g
            notes.append("%s: %d tries, highest found %d, highest expected in 2^40 tries %d, %d steps = %.2f gas" % (kind, tried, found, s40, extra, g))
        out[level] = (math.ceil(gas / ROUND_TO) * ROUND_TO, gas, notes)
    return out

if __name__ == "__main__":
    folder = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(os.path.abspath(__file__)), "data")
    for level, (rounded, gas, notes) in allowance(folder).items():
        print("ML-DSA-%d: tail allowance %d gas (%.2f before rounding)" % (level, rounded, gas))
        for n in notes:
            print("   " + n)
