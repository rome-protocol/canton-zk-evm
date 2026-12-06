#!/usr/bin/env python3
"""The inputs and the transactions of tests/demo_mldsa_switch.sh (U's key is read from the demo folder, as in demo_osaka.py).

  demo_mldsa.py initcode                               the creation code of the probe contract (node/tests/probe.py), hex without 0x
  demo_mldsa.py vector <file> <addr> <valid|invalid> <message bytes>
                                                       the first vector of the core crate's file for that address, kind and message size, as JSON
  demo_mldsa.py call <addr> <gas> <input hex>          the probe's call data for one call to that address, hex without 0x
  demo_mldsa.py junk <bytes>                           that many bytes of 0x01, hex without 0x (an input no precompile answers)
  demo_mldsa.py send <state folder> create|<to> <data hex> <gas>
                                                       U sends a transaction; prints {"sent": <hash>} or {"refused": <reason>}
"""
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "node" / "tests"))
import probe  # noqa: E402


def initcode() -> bytes:
    """PUSH2 size, DUP1, PUSH1 12, PUSH1 0, CODECOPY, PUSH1 0, RETURN, then the probe code (12 bytes of header)."""
    runtime = probe.code()
    return b"\x61" + len(runtime).to_bytes(2, "big") + bytes.fromhex("80600c6000396000f3") + runtime


def vector(path: Path, addr: int, kind: str, message_bytes: int) -> dict:
    doc = json.loads(Path(path).read_text())
    key = {0x12: 1312 + 2420, 0x13: 1952 + 3309}[addr]
    want_last = "1" if kind == "valid" else "0"
    for v in doc["vectors"]:
        if int(v["addr"], 16) == addr and len(v["input"]) // 2 == key + message_bytes and v["output"].endswith(want_last):
            return {"addr": hex(addr), "input": v["input"], "output": v["output"], "gas": v["gas"]}
    raise SystemExit(f"no {kind} vector for {hex(addr)} with a message of {message_bytes} bytes in {path}")


def call(addr: int, gas: int, input_hex: str) -> str:
    return probe.calldata(addr, gas, bytes.fromhex(input_hex)).hex()


def send(folder: Path, to: str, data: str, gas: int) -> dict:
    sys.path.insert(0, str(HERE.parent / "demo"))
    import evm   # the demo's own transaction sender (the key is read from the file and used there only)
    try:
        return {"sent": evm.send(folder, "u", None if to == "create" else to, data, gas)}
    except SystemExit as e:
        return {"refused": str(e.code)}


def main(argv: list) -> str:
    if argv[:1] == ["initcode"] and len(argv) == 1:
        return initcode().hex()
    if argv[:1] == ["vector"] and len(argv) == 5:
        return json.dumps(vector(Path(argv[1]), int(argv[2], 16), argv[3], int(argv[4])))
    if argv[:1] == ["call"] and len(argv) == 4:
        return call(int(argv[1], 16), int(argv[2]), argv[3])
    if argv[:1] == ["junk"] and len(argv) == 2:
        return (b"\x01" * int(argv[1])).hex()
    if argv[:1] == ["send"] and len(argv) == 5:
        return json.dumps(send(Path(argv[1]), argv[2], argv[3], int(argv[4])))
    raise SystemExit(__doc__)


if __name__ == "__main__":
    print(main(sys.argv[1:]))
