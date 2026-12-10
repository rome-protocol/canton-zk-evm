"""What the stand-in input tools read from the block file they are given: reth's raw block (the reply of debug_getRawBlock, as JSON text).
Usage: fake_block.py <block file> hash | text. It does not import builder.py: the stand-in tools run under the system python, which has no websockets."""
import json, sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from keccak import keccak256


def rlp_item(b: bytes, i: int) -> tuple:
    """(start, end, payload start) of the RLP item at i."""
    p = b[i]
    if p < 0x80:
        return i, i + 1, i
    if p < 0xB8:
        return i, i + 1 + p - 0x80, i + 1
    if p < 0xC0 or p >= 0xF8:
        n = p - (0xB7 if p < 0xC0 else 0xF7)
        return i, i + 1 + n + int.from_bytes(b[i + 1:i + 1 + n], "big"), i + 1 + n
    return i, i + 1 + p - 0xC0, i + 1


def read(path: str) -> tuple:
    """(block hash, transaction hashes) of a block file. Each transaction is one RLP string (type byte, then the body); the stand-in raw
    transactions carry their hash right after the type byte."""
    raw = bytes.fromhex(json.loads(Path(path).read_text())[2:])
    _, _, at = rlp_item(raw, 0)   # the block is a list: the header, then the transaction list
    h0, h1, _ = rlp_item(raw, at)
    _, end, i = rlp_item(raw, h1)
    hashes = []
    while i < end:
        _, i_end, payload = rlp_item(raw, i)
        hashes.append("0x" + raw[payload + 1:payload + 33].hex())
        i = i_end
    return "0x" + keccak256(raw[h0:h1]).hex(), hashes


if __name__ == "__main__":
    block_hash, hashes = read(sys.argv[1])
    print(block_hash if sys.argv[2] == "hash" else json.loads(Path(sys.argv[1]).read_text())[2:])
