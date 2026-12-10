"""What the stand-in input tools read from the block file they are given: reth's raw block (the reply of debug_getRawBlock, as JSON text) and, for a
file of the older kind, the JSON of eth_getBlockByNumber. Usage: fake_block.py <block file> hash | transactions | text"""
import json, sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import builder as b


def read(path: str) -> tuple:
    """(block hash, transaction hashes, the text the tools match a failing transaction against) of a block file."""
    doc = json.loads(Path(path).read_text())
    if isinstance(doc, dict):   # the JSON of eth_getBlockByNumber
        return doc["hash"], [t["hash"] for t in doc["transactions"]], json.dumps(doc)
    raw = bytes.fromhex(doc[2:])
    header, txs = b.split_block(raw)
    _, end_all, i = b.rlp_item(txs, 0)   # the transaction list's own header, then its items
    hashes = []
    while i < end_all:   # each transaction is one RLP string item (typed: type byte, then the body); the stand-in raw transactions carry their hash after the type byte
        start, end, at = b.rlp_item(txs, i)
        hashes.append("0x" + txs[at + 1:at + 33].hex())
        i = end
    return "0x" + b.keccak256(header).hex(), hashes, doc[2:]


if __name__ == "__main__":
    h, txs, text = read(sys.argv[1])
    print({"hash": h, "transactions": "\n".join(txs), "text": text}[sys.argv[2]])
