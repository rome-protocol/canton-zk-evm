# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
"""Pure helpers of the M2b measurement (fold/MEASUREMENTS.md): which blocks form a window, the fold plan, statistics and the soundness terms of a level."""
import math
import re
from collections import namedtuple

Block = namedtuple("Block", "number hash name")
Fold = namedtuple("Fold", "k a b free_a free_b")

_NAME = re.compile(r"^blocks/(\d+)/(\d+)-([0-9a-f]{64})(?:-r(\d+))?\.json$")
GOLDILOCKS = 2**64 - 2**32 + 1
FIELD_BITS = 3 * math.log2(GOLDILOCKS)  # the cubic extension the STARKs are checked over


def pick_blocks(names, chain_id, start):
    """The blocks start, start+1, ... of the chain, up to the first gap. A block's own manifest wins over its revisions (-r<k>), then the lowest k."""
    best = {}
    for n in names:
        m = _NAME.match(n)
        if not m or int(m.group(1)) != chain_id:
            continue
        num, h, rev = int(m.group(2)), m.group(3), int(m.group(4) or 0)
        if num in best and best[num][1] != h:
            raise ValueError(f"block {num} has two hashes in the archive")
        if num not in best or rev < best[num][0]:
            best[num] = (rev, h, n)
    out, num = [], start
    while num in best:
        out.append(Block(num, best[num][1], best[num][2]))
        num += 1
    return out


def window_hashes(hashes, n):
    """The first n hashes of a window; past the real blocks the same blocks come round again (a size test, not a window of the chain)."""
    return [hashes[i % len(hashes)] for i in range(n)]


def real_in_window(real, n):
    return min(real, n)


def chain_fold_for_window(n):
    """In a left chain the fold that covers the first n leaves is fold n-1."""
    return n - 1


_DEC4 = re.compile(r"^\d+(,\d+){3}$")


def parse_plan(text):
    """`zk-fold free-inputs`: one line per fold, `<k> <a> <b> <free a> <free b>`."""
    out = []
    for line in text.splitlines():
        if not line.strip():
            continue
        f = line.split()
        if len(f) != 5 or not f[0].isdigit() or not _DEC4.match(f[3]) or not _DEC4.match(f[4]):
            raise ValueError(f"not a fold line: {line!r}")
        out.append(Fold(int(f[0]), f[1], f[2], f[3], f[4]))
    return out


def median(v):
    v = sorted(v)
    n = len(v)
    return v[n // 2] if n % 2 else (v[n // 2 - 1] + v[n // 2]) / 2


def percentile(v, q):
    v = sorted(v)
    return v[min(len(v) - 1, int(round((len(v) - 1) * q)))]


def query_bits(info):
    """Bits of the query part: queries * -log2(1 - delta) + grinding (the method of the design's section 2.6)."""
    s, sec = info["starkStruct"], info["security"]
    return s["numQueries"] * -math.log2(1 - sec["proximityParameter"]) + s["grindingBitsQueries"]


def batch_size(info):
    """l, the number of polynomials the FRI polynomial combines with powers of one challenge: the starkinfo's evaluation map (evMap), one entry per opened evaluation."""
    ev = info.get("evMap")
    if not isinstance(ev, list) or not ev:
        raise ValueError("the starkinfo has no evaluation map (evMap)")
    return len(ev)


def commit_bits(info):
    """Bits of the commit phase: batched FRI, whose polynomial is a random combination (powers of one challenge) of l = len(evMap) polynomials. Correlated
    agreement over that curve of degree l gives an error of l * eps, with eps the proximity-gap error of BCIKS20 theorem 1.2: (m+1/2)^7 n^2 / (3 rho^(3/2) |F|)
    for a word delta-far, valid for delta <= 1 - sqrt(rho) (1 + 1/(2m)), m >= 3 the smallest that holds (the first round's n; later rounds shrink n at the same rate,
    so they add less than it does and are not summed)."""
    s, sec = info["starkStruct"], info["security"]
    rho = 2.0 ** -(s["nBitsExt"] - s["nBits"])
    delta = sec["proximityParameter"]
    root = math.sqrt(rho)
    if delta >= 1 - root:
        raise ValueError("delta is not below the Johnson bound")
    m = max(3, math.ceil(root / (2 * (1 - root - delta))))
    log_eps = 7 * math.log2(m + 0.5) + 2 * s["nBitsExt"] - math.log2(3) + 1.5 * -math.log2(rho) - FIELD_BITS
    batch = batch_size(info)
    return {"m": m, "rho": rho, "batch": batch, "bits": -(log_eps + math.log2(batch))}


def level_bits(info):
    q, c = query_bits(info), commit_bits(info)["bits"]
    return {"query": q, "commit": c, "level": min(q, c)}
