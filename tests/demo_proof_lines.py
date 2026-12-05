#!/usr/bin/env python3
"""Part of tests/demo_proof_switch.sh: the lines the sidecar's verify2 and verify3 take, as Zk.Hex writes them, for a header and transactions.
Usage: demo_proof_lines.py verify3 <proof sha256> <header hex> <txs hex>
       demo_proof_lines.py verify2-plonk <programVK> <rootC> <header hex> <txs hex>   (a stand-in PLONK proof of the header's block, as demo_fake_prove.sh writes it)
       demo_proof_lines.py header-of <verify3 line>   (prints the header hex and the transactions hex, one per line)
       demo_proof_lines.py chain-seed <chain id> <parent hash> | chain-link <previous> <block hash>   (the hash chain of Chain.daml)"""
import hashlib, sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "builder"))
from keccak import keccak256


def lp(field: str) -> str:
    return f"{len(field):010d}{field}"


def line(body: str) -> str:
    return hashlib.sha256(body.encode()).hexdigest() + body


def main(argv: list) -> str:
    cmd, args = argv[0], argv[1:]
    if cmd == "verify3":
        sha, header, txs = args
        return line(sha + lp(header) + txs)
    if cmd == "verify2-plonk":
        vk, rc, header, txs = args
        words = (bytes([0x20]) + keccak256(bytes.fromhex(header))).ljust(256, b"\0")
        public = b"".join(words[i:i + 4] + b"\0" * 4 for i in range(0, 256, 4))
        return line(lp((b"\xee" * 768 + bytes.fromhex(vk) + bytes.fromhex(rc) + public).hex()) + lp(header) + txs)
    if cmd == "header-of":
        body = args[0][64:]
        n = int(body[64:74])
        return body[74:74 + n] + "\n" + body[74 + n:]
    if cmd == "chain-seed":
        return hashlib.sha256(f"ostia-hash-chain-v1,{args[0]},{args[1]}".encode()).hexdigest()
    if cmd == "chain-link":
        return hashlib.sha256((args[0] + args[1]).encode()).hexdigest()
    raise SystemExit(__doc__)


if __name__ == "__main__":
    print(main(sys.argv[1:]))
