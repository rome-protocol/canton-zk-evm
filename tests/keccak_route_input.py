#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
# Makes the input of guest/keccak-route (its src/main.rs describes the layout) from the repository's vector files, and the words the guest must answer.
#   keccak_route_input.py suite   OUT_INPUT OUT_EXPECTED         every vector, edge row, NIST ACVP vector and known answer
#   keccak_route_input.py measure OUT_INPUT ADDR MSG_LEN N       N checks of one valid input of the crate's vectors (ADDR 0x12, 0x13 or 0x14)
#   keccak_route_input.py sha256  OUT_INPUT OUT_EXPECTED         the 512 NIST ACVP SHA2-256 known answers and the Monte Carlo test (guest mode KRH1)
#   keccak_route_input.py slhdsa  OUT_INPUT OUT_EXPECTED         every vector of guest/slhdsa/vectors/slhdsa.json and the 3 NIST SLH-DSA vectors with an empty context (guest mode KRL1)
# The expected file is worked out from the files only (the expected word, gas and result of each row), never by running the crate: the length and the FNV-1a 64-bit
# hash of the answer stream, and the count of the records of each kind (the guest's public output, which holds 256 bytes at most).
import json, os, struct, sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
MLDSA = os.path.join(ROOT, "guest", "mldsa")
SLHDSA = os.path.join(ROOT, "guest", "slhdsa")
KAT = os.path.join(ROOT, "guest", "keccak-route", "data", "sha3-kat.json")
KAT256 = os.path.join(ROOT, "guest", "keccak-route", "data", "sha256-kat.json")


def u8(x): return struct.pack("<B", x)
def u32(x): return struct.pack("<I", x)
def u64(x): return struct.pack("<Q", x)
def blob(b): return u32(len(b)) + b


def zisk_input(payload):
    # ziskemu's input file: the length as a u64, the bytes, padded to a multiple of 8 (what ziskos::io::read_slice reads)
    b = u64(len(payload)) + bytes(payload)
    return b + bytes(-len(b) % 8)


def load(path):
    with open(path) as f:
        return json.load(f)


def suite(out_in, out_exp):
    inp, exp = bytearray(b"KRS1"), bytearray()
    counts = [0] * 5
    vec = load(os.path.join(MLDSA, "vectors", "mldsa.json"))
    for v in vec["vectors"]:
        addr = int(v["addr"], 16)
        word = bytes.fromhex(v["output"])
        assert word[:31] == bytes(31)
        inp += u8(1) + u8(addr) + u8(word[31]) + blob(bytes.fromhex(v["input"]))
        exp += u8(word[31]) + u64(v["gas"])
        counts[0] += 1
    edges = load(os.path.join(MLDSA, "vectors", "mldsa-edges.json"))
    for r in edges["run"]:
        st = r["settings"]
        has87 = st["base87"] is not None
        res = {"ok": 0, "UnknownAddress": 1, "OutOfGas": 2}[r["result"]]
        kind, word = 0, bytes(32)
        gas = 0
        if res == 0:
            gas = int(r["gas"])
            if r["output"] == "word0or1":
                kind = 1
            else:
                kind, word = 2, bytes.fromhex(r["output"])
        inp += (u8(2) + u64(int(st["base44"])) + u64(int(st["base65"])) + u64(int(st["base87"]) if has87 else 0) + u8(int(has87)) + u64(int(st["perWord"]))
                + u8(int(r["addr"], 16)) + u32(int(r["len"])) + u64(int(r["gasLimit"])) + u8(res) + u64(gas) + u8(kind) + word)
        if res == 0:
            # a "word0or1" row is a zero-filled input, which no signature check accepts
            exp += u8(0) + u8(word[31] if kind == 2 else 0) + u64(gas)
        else:
            exp += u8(res)
        counts[1] += 1
    acvp = load(os.path.join(MLDSA, "tests", "data", "acvp-sigver.json"))
    lvl = {"ML-DSA-44": 44, "ML-DSA-65": 65, "ML-DSA-87": 87}
    for t in acvp["external_pure"]:
        ctx = bytes.fromhex(t["context"])
        inp += u8(3) + u8(lvl[t["set"]]) + u8(int(t["expected"])) + blob(bytes.fromhex(t["pk"])) + blob(bytes.fromhex(t["signature"])) + blob(bytes.fromhex(t["message"])) + blob(ctx)
        exp += u8(int(t["expected"]))
        if not ctx:
            exp += u8(int(t["expected"]))
        counts[2] += 1
    for t in acvp["internal"]:
        inp += u8(4) + u8(lvl[t["set"]]) + u8(int(t["expected"])) + blob(bytes.fromhex(t["pk"])) + blob(bytes.fromhex(t["signature"])) + blob(bytes.fromhex(t["message"]))
        exp += u8(int(t["expected"]))
        counts[3] += 1
    kat = load(KAT)
    algs = {"SHA3-224": 0, "SHA3-256": 1, "SHA3-384": 2, "SHA3-512": 3, "SHAKE-128": 4, "SHAKE-256": 5}
    for t in kat["tests"]:
        inp += u8(5) + u8(algs[t["alg"]]) + u32(t.get("outLen", 0)) + blob(bytes.fromhex(t["msg"])) + blob(bytes.fromhex(t["md"]))
        exp += u8(1)
        counts[4] += 1
    h = 0xCBF29CE484222325
    for x in exp:
        h = ((h ^ x) * 0x00000100000001B3) & ((1 << 64) - 1)
    digest = u32(len(exp)) + u64(h) + b"".join(u32(c) for c in counts)
    open(out_in, "wb").write(zisk_input(inp))
    open(out_exp, "wb").write(digest)
    print("suite: vectors %d, edge rows %d, ACVP external %d, ACVP internal %d, known answers %d" % tuple(counts))


def sha256(out_in, out_exp):
    inp, exp = bytearray(b"KRH1"), bytearray()
    kat = load(KAT256)
    for t in kat["aft"]:
        inp += u8(1) + blob(bytes.fromhex(t["msg"])) + blob(bytes.fromhex(t["md"]))
        exp += bytes.fromhex(t["md"])
    m = kat["mct"]
    inp += u8(2) + blob(bytes.fromhex(m["seed"])) + u32(len(m["md"])) + b"".join(bytes.fromhex(x) for x in m["md"])
    exp += b"".join(bytes.fromhex(x) for x in m["md"])
    h = 0xCBF29CE484222325
    for x in exp:
        h = ((h ^ x) * 0x00000100000001B3) & ((1 << 64) - 1)
    open(out_in, "wb").write(zisk_input(inp))
    open(out_exp, "wb").write(u32(len(exp)) + u64(h) + u32(len(kat["aft"])) + u32(1))
    print("sha256: known answers %d, Monte Carlo %d digests" % (len(kat["aft"]), len(m["md"])))


def slhdsa(out_in, out_exp):
    inp, exp = bytearray(b"KRL1"), bytearray()
    counts = [0, 0]
    vec = load(os.path.join(SLHDSA, "vectors", "slhdsa.json"))
    # the settings the guest runs under (its constant SA): the file's bases and gas of a word
    st = vec["settings"]
    assert (st["base128s"], st["base192s"], st["base256s"], st["perWord"]) == (1000, 2000, 3000, 6), st
    for v in vec["vectors"]:
        addr = int(v["addr"], 16)
        word = bytes.fromhex(v["output"])
        assert word[:31] == bytes(31)
        inp += u8(1) + u8(addr) + u8(word[31]) + u64(v["gas"]) + blob(bytes.fromhex(v["input"]))
        exp += u8(word[31]) + u64(v["gas"])
        counts[0] += 1
    acvp = load(os.path.join(SLHDSA, "tests", "data", "acvp-sigver.json"))
    addrs = {"SLH-DSA-SHA2-128s": 0x15, "SLH-DSA-SHA2-192s": 0x16, "SLH-DSA-SHA2-256s": 0x17}
    for t in acvp["external_pure"]:
        if t["context"] != "":
            continue
        inp += u8(2) + u8(addrs[t["set"]]) + u8(int(t["expected"])) + blob(bytes.fromhex(t["pk"])) + blob(bytes.fromhex(t["signature"])) + blob(bytes.fromhex(t["message"]))
        exp += u8(int(t["expected"]))
        counts[1] += 1
    assert counts[1] == 3, counts
    h = 0xCBF29CE484222325
    for x in exp:
        h = ((h ^ x) * 0x00000100000001B3) & ((1 << 64) - 1)
    open(out_in, "wb").write(zisk_input(inp))
    open(out_exp, "wb").write(u32(len(exp)) + u64(h) + u32(counts[0]) + u32(counts[1]))
    print("slhdsa: vectors %d, NIST vectors with an empty context %d" % tuple(counts))


def measure(out_in, addr, msg_len, n):
    addr = int(addr, 16)
    fixed = {0x12: 3732, 0x13: 5261, 0x14: 7219}[addr]
    vec = load(os.path.join(MLDSA, "vectors", "mldsa.json"))
    for v in vec["vectors"]:
        b = bytes.fromhex(v["input"])
        if int(v["addr"], 16) == addr and len(b) == fixed + msg_len and bytes.fromhex(v["output"])[31] == 1:
            open(out_in, "wb").write(zisk_input(b"KRM1" + u32(int(n)) + u8(addr) + u8(1) + blob(b)))
            return
    sys.exit("no valid vector at %#x with a %d-byte message" % (addr, msg_len))


if __name__ == "__main__":
    a = sys.argv[1:]
    if len(a) == 3 and a[0] == "suite":
        suite(a[1], a[2])
    elif len(a) == 3 and a[0] == "sha256":
        sha256(a[1], a[2])
    elif len(a) == 3 and a[0] == "slhdsa":
        slhdsa(a[1], a[2])
    elif len(a) == 5 and a[0] == "measure":
        measure(a[1], a[2], int(a[3]), a[4])
    else:
        sys.exit(__doc__)
