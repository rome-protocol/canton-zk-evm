#!/usr/bin/env python3
# Makes KRV1 inputs of the verifier-path measure from the crates' vectors/mldsa.json and vectors/slhdsa.json: a valid input at 0x13, 0x14 or 0x15 with a 32-byte message, as a claim key||msg||proof.
#   krv.py OUT LEVEL N G65 G87 B44 B65 B87 PW [G7715 B128 B192 B256 PWS]
# LEVEL is 65, 87 or slh128s (the level byte written is 65, 87 or 0x15). The five last numbers (0 when left out) are for level slh128s: the gas of 0x7715, the base gas of the three SLH-DSA sets and its gas per word.
import json, struct, sys, os
def u32(x): return struct.pack("<I", x)
def u64(x): return struct.pack("<Q", x)
M = (1 << 64) - 1
RC = [0x0000000000000001,0x0000000000008082,0x800000000000808A,0x8000000080008000,0x000000000000808B,0x0000000080000001,0x8000000080008081,0x8000000000008009,0x000000000000008A,0x0000000000000088,0x0000000080008009,0x000000008000000A,0x000000008000808B,0x800000000000008B,0x8000000000008089,0x8000000000008003,0x8000000000008002,0x8000000000000080,0x000000000000800A,0x800000008000000A,0x8000000080008081,0x8000000000008080,0x0000000080000001,0x8000000080008008]
ROT = [[0,36,3,41,18],[1,44,10,45,2],[62,6,43,15,61],[28,55,25,21,56],[27,20,39,8,14]]
def rol(x, n): return ((x << n) | (x >> (64 - n))) & M if n else x
def f1600(a):
    for rc in RC:
        c = [a[x][0]^a[x][1]^a[x][2]^a[x][3]^a[x][4] for x in range(5)]
        d = [c[(x-1)%5] ^ rol(c[(x+1)%5], 1) for x in range(5)]
        a = [[a[x][y]^d[x] for y in range(5)] for x in range(5)]
        b = [[0]*5 for _ in range(5)]
        for x in range(5):
            for y in range(5):
                b[y][(2*x+3*y)%5] = rol(a[x][y], ROT[x][y])
        a = [[b[x][y] ^ ((~b[(x+1)%5][y]) & b[(x+2)%5][y]) & M for y in range(5)] for x in range(5)]
        a[0][0] ^= rc
    return a
def keccak256(m):
    rate = 136
    m = bytearray(m) + b"\x01"
    m += bytes(-len(m) % rate)
    m[-1] |= 0x80
    a = [[0]*5 for _ in range(5)]
    for o in range(0, len(m), rate):
        for i in range(rate // 8):
            a[i % 5][i // 5] ^= struct.unpack_from("<Q", m, o + 8*i)[0]
        a = f1600(a)
    return b"".join(struct.pack("<Q", a[i % 5][i // 5]) for i in range(4))
assert keccak256(b"").hex() == "c5d2460186f7233c927e7db2dcc703c0e500b653ca82273b7bfad8045d85a470"
out, n = sys.argv[1], int(sys.argv[3])
g65, g87, b44, b65, b87, pw = [int(x) for x in sys.argv[4:10]]
g_slh, b128, b192, b256, pws = [int(x) for x in sys.argv[10:15]] or [0] * 5
# the repository root (this file is tests/mldsa_worst/verifier_path/claim_input.py), unless KR_ROOT says another checkout
root = os.environ.get("KR_ROOT", os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "..")))
if sys.argv[2] == "slh128s":
    level, vectors, addr, pk_len, fixed = 0x15, "slhdsa", 0x15, 32, 7888
else:
    level, vectors = int(sys.argv[2]), "mldsa"
    addr, pk_len, fixed = (0x13, 1952, 5261) if level == 65 else (0x14, 2592, 7219)
vec = json.load(open(f"{root}/guest/{vectors}/vectors/{vectors}.json"))
for v in vec["vectors"]:
    b = bytes.fromhex(v["input"])
    if int(v["addr"], 16) == addr and len(b) == fixed + 32 and bytes.fromhex(v["output"])[31] == 1:
        pk, sig, msg = b[:pk_len], b[pk_len:fixed], b[fixed:]
        data = keccak256(pk) + msg + pk + sig
        payload = b"KRV1" + u32(n) + bytes([level]) + u64(10**9) + u64(g65) + u64(g87) + u64(b44) + u64(b65) + u64(b87) + u64(pw) + u64(g_slh) + u64(b128) + u64(b192) + u64(b256) + u64(pws) + u32(len(data)) + data
        body = u64(len(payload)) + payload
        body += bytes(-len(body) % 8)
        open(out, "wb").write(body)
        sys.exit(0)
sys.exit("no vector")
