#!/usr/bin/env python3
# Worst-case search driver: runs every case of gen's file through the routed guest build (ziskemu -X) and records the cost units of one check
# (the emulator's total for 2 checks less the total for 1: the input's own read cancels).
#   search.py CASES ELF OUT.csv [WORKERS]
import csv, os, struct, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor

EMU = os.path.join(os.environ.get("ZISK_DIR", os.path.expanduser("~/.zisk")), "bin", "ziskemu")

def u32(x): return struct.pack("<I", x)
def u64(x): return struct.pack("<Q", x)

def zisk_input(payload):
    b = u64(len(payload)) + bytes(payload)
    return b + bytes(-len(b) % 8)

def total(report):
    for line in report.splitlines():
        p = line.split()
        if p and p[0] == "TOTAL":
            return int(p[1].replace(",", ""))
    raise SystemExit("no TOTAL in report")

def read_cases(path):
    b = open(path, "rb").read()
    o, out = 0, []
    while o < len(b):
        addr, exp, cls = b[o], b[o + 1], b[o + 2]
        key, mlen, n = struct.unpack_from("<III", b, o + 3)
        o += 15
        out.append((addr, exp, cls, key, mlen, b[o:o + n]))
        o += n
    return out

def run_one(args):
    idx, (addr, exp, cls, key, mlen, inp), elf, tmp = args
    tot = []
    for n in (1, 2):
        f = os.path.join(tmp, "c%d_%d.in" % (idx, n))
        # n checks; the guest asserts the answer word equals `expected` for every check
        open(f, "wb").write(zisk_input(b"KRM1" + u32(n) + bytes([addr, exp]) + u32(len(inp)) + inp))
        r = subprocess.run([EMU, "-e", elf, "-i", f, "-X"], capture_output=True, text=True)
        os.remove(f)
        if r.returncode != 0:
            raise SystemExit("emulator stopped on case %d (addr %#x class %d key %d len %d): %s" % (idx, addr, cls, key, mlen, (r.stdout + r.stderr)[-400:]))
        tot.append(total(r.stdout + r.stderr))
    return idx, addr, cls, key, mlen, tot[1] - tot[0]

def main():
    cases_path, elf, out_path = sys.argv[1:4]
    workers = int(sys.argv[4]) if len(sys.argv) > 4 else 12
    cases = read_cases(cases_path)
    print("cases:", len(cases), flush=True)
    tmp = tempfile.mkdtemp(prefix="mldsa-worst-")
    rows = []
    with ThreadPoolExecutor(workers) as ex, open(out_path, "w", newline="") as fh:
        w = csv.writer(fh)
        w.writerow(["idx", "addr", "class", "key", "msg_len", "units"])
        for i, row in enumerate(ex.map(run_one, [(i, c, elf, tmp) for i, c in enumerate(cases)])):
            w.writerow(row)
            if i % 500 == 0:
                print(i, flush=True)
                fh.flush()
    print("done", flush=True)

main()
