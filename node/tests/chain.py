#!/usr/bin/env python3
"""The helper of node/tests/chain.sh: what it needs next to a real node that network/reth/launch.sh started (the ports are launch.sh's).

  genesis <state>                 the chain's genesis (network/genesis.json) plus a funded key ($state/funding.key, never printed) and the probe contract
                                  (tests/probe.py) at PROBE. Written to $state/genesis.json.
  add-field <genesis> <time>      adds the chain config's ostiaMlDsa to a genesis file in place (the node reads it at its start).
  add-level87 <genesis> <time87> [base87]
                                  adds time87 and base87 (the file's own, unless given) to the ostiaMlDsa that is there, which is how 0x14 is switched on.
  drop-key <genesis> <key>        takes one key out of ostiaMlDsa (for the node's refusal tests).
  build <state> <time> [call]     one block at exactly that time (testing_buildBlockV1, engine_newPayloadV4, engine_forkchoiceUpdatedV3): empty, or holding one
                                  transaction of the funded key to the probe with this calldata (hex). Prints the probe's four storage slots after it.
  call <block> <calldata-hex>     eth_call of the probe at a block ('latest' or a number); prints the four words as hex, one per line.
  vectors <file> active|active87|inactive
                                  replays a vectors file (the core crate's) through the probe at the latest block. active: every vector of 0x12 and 0x13 gives its
                                  word, its gas is the least that passes (one less fails the call), and 0x14 is not served (a plain account). active87: the same
                                  for all three. inactive: 0x12, 0x13 and 0x14 are plain accounts (the call succeeds and returns nothing).
Needs eth-account and websockets (demo/requirements.txt).
"""
import importlib.util, json, os, secrets, sys
from pathlib import Path

from eth_account import Account
from eth_utils import to_checksum_address

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
sys.path.insert(0, str(HERE))
import probe  # noqa: E402


def load(path: Path, name: str):
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


mb = load(ROOT / "prover" / "make-block.py", "make_block")
HTTP, ENGINE = mb.HTTP, mb.ENGINE
PROBE = "0x00000000000000000000000000000000000a11ce"
SETTINGS = {"base44": 39168, "base65": 65720, "perWord": 42}   # the provisional gas of the design; the vectors file holds the same
BASE87 = 112000                                                 # ML-DSA-87's, which comes with time87 and only then


def key_of(state: Path) -> str:
    return "0x" + (state / "funding.key").read_text().strip()


def genesis(state: Path) -> None:
    state.mkdir(parents=True, exist_ok=True)
    key_file = state / "funding.key"
    if not key_file.exists():
        fd = os.open(key_file, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(fd, "w") as f:
            f.write(secrets.token_hex(32))
    account = Account.from_key(key_of(state))
    chain = json.loads((ROOT / "network" / "genesis.json").read_text())
    chain["alloc"][account.address.lower().removeprefix("0x")] = {"balance": hex(10 * 10**18)}
    chain["alloc"][PROBE.removeprefix("0x")] = {"balance": "0x0", "nonce": "0x1", "code": "0x" + probe.code().hex()}
    (state / "genesis.json").write_text(json.dumps(chain, indent=2))
    print(f"funded {account.address}; the probe is at {PROBE}")


def add_field(path: Path, time: int) -> None:
    g = json.loads(path.read_text())
    g["config"]["ostiaMlDsa"] = {"time": time, **SETTINGS}
    path.write_text(json.dumps(g, indent=2))
    print(f"ostiaMlDsa.time = {time} in {path}")


def add_level87(path: Path, time87: int, base87: int) -> None:
    g = json.loads(path.read_text())
    g["config"]["ostiaMlDsa"].update({"time87": time87, "base87": base87})
    path.write_text(json.dumps(g, indent=2))
    print(f"ostiaMlDsa.time87 = {time87}, base87 = {base87} in {path}")


def drop_key(path: Path, key: str) -> None:
    g = json.loads(path.read_text())
    del g["config"]["ostiaMlDsa"][key]
    path.write_text(json.dumps(g, indent=2))
    print(f"ostiaMlDsa.{key} taken out of {path}")


def build(state: Path, time: int, calldata: str | None) -> None:
    jwt = bytes.fromhex((state / "reth" / "jwt.hex").read_text().strip())
    raws = []
    if calldata is not None:
        account = Account.from_key(key_of(state))
        nonce = int(mb.rpc_http(HTTP, "eth_getTransactionCount", [account.address, "latest"]), 16)
        tx = Account.sign_transaction(
            {"type": 2, "chainId": int(mb.rpc_http(HTTP, "eth_chainId", []), 16), "nonce": nonce, "to": to_checksum_address(PROBE), "value": 0, "data": calldata,
             "gas": 3_000_000, "maxFeePerGas": 10 * 10**9, "maxPriorityFeePerGas": 10**9}, key_of(state))
        raws.append("0x" + tx.raw_transaction.hex().removeprefix("0x"))
    parent = mb.rpc_http(HTTP, "eth_getBlockByNumber", ["latest", False])
    assert int(parent["timestamp"], 16) < time, "a block's time must be above its parent's"
    attributes = {"timestamp": hex(time), "prevRandao": mb.ZERO32, "suggestedFeeRecipient": "0x" + "00" * 20, "withdrawals": [], "parentBeaconBlockRoot": mb.ZERO32}
    built = mb.rpc_ws("testing_buildBlockV1", [parent["hash"], attributes, raws, None])
    payload = built["executionPayload"]
    assert len(payload["transactions"]) == len(raws), f"the block holds {len(payload['transactions'])} transaction(s), expected {len(raws)}"
    status = mb.rpc_http(ENGINE, "engine_newPayloadV4", [payload, [], mb.ZERO32, built["executionRequests"]], jwt)
    assert status["status"] == "VALID", status
    head = payload["blockHash"]
    fcu = mb.rpc_http(ENGINE, "engine_forkchoiceUpdatedV3", [{"headBlockHash": head, "safeBlockHash": head, "finalizedBlockHash": head}, None], jwt)
    assert fcu["payloadStatus"]["status"] == "VALID", fcu
    slots = [int(mb.rpc_http(HTTP, "eth_getStorageAt", [PROBE, hex(i), "latest"]), 16) for i in range(4)]
    print(f"block {int(payload['blockNumber'], 16)} at time {time}; probe slots (success, return size, word, gas) {slots}")


def words(out: str) -> list[str]:
    raw = out.removeprefix("0x")
    return [raw[i:i + 64] for i in range(0, len(raw), 64)]


def call(block: str, calldata: str) -> None:
    out = mb.rpc_http(HTTP, "eth_call", [{"to": PROBE, "data": calldata, "gas": hex(20_000_000)}, block])
    print("\n".join(words(out)))


def probe_call(addr: int, gas: int, data: bytes, block: str = "latest") -> list[str]:
    out = mb.rpc_http(HTTP, "eth_call", [{"to": PROBE, "data": "0x" + probe.calldata(addr, gas, data).hex(), "gas": hex(20_000_000)}, block])
    return words(out)


COLD, WARM = 2600, 100   # EIP-2929: the call's access cost to an account that is not warm, and to one that is (a precompile is)


def vectors(path: Path, mode: str) -> None:
    """The probe's gas reading is a constant plus the call's cost. A call to 0x15 (a plain, cold account) gives the constant plus COLD, so a precompile that
    is served costs (its gas + WARM - COLD) more than that, and one that is not served costs the same."""
    assert mode in ("active", "active87", "inactive"), mode
    doc = json.loads(path.read_text())
    n = 0
    for i, v in enumerate(doc["vectors"]):
        addr, data, want, gas = int(v["addr"], 16), bytes.fromhex(v["input"]), v["output"], v["gas"]
        label = f"vector {i} (0x{addr:x}, {len(data)} bytes)"
        ok, size, spent, word = probe_call(addr, 10_000_000, data)
        plain = int(probe_call(0x15, 10_000_000, data)[2], 16)
        served = mode == "active87" or (mode == "active" and addr != 0x14)
        if not served:
            assert (int(ok, 16), int(size, 16), int(word, 16)) == (1, 0, 0), f"{label}: not a plain account: {ok} {size} {word}"
            assert int(spent, 16) == plain, f"{label}: costs {int(spent, 16)}, a plain account costs {plain}: the address is not a plain cold account"
        else:
            assert (int(ok, 16), int(size, 16), word) == (1, 32, want), f"{label}: success {ok}, size {size}, word {word}, expected {want}"
            assert int(spent, 16) == plain + gas + WARM - COLD, f"{label}: costs {int(spent, 16)}, expected {plain + gas + WARM - COLD} (gas {gas})"
            assert probe_call(addr, gas, data)[0] == "0" * 63 + "1", f"{label}: the call with exactly {gas} gas fails"
            assert probe_call(addr, gas - 1, data)[0] == "0" * 64, f"{label}: the call with {gas - 1} gas passes"
        n += 1
    for addr in (0x14, 0x15):
        if addr == 0x14 and mode == "active87":
            continue
        ok, size, spent, word = probe_call(addr, 1_000_000, b"\x01" * 7300)
        assert (int(ok, 16), int(size, 16), int(word, 16)) == (1, 0, 0), f"0x{addr:x} is not a plain account"
    print(f"ok: {n} vectors, {mode}")


if __name__ == "__main__":
    a = sys.argv[1:]
    if a[:1] == ["genesis"]:
        genesis(Path(a[1]))
    elif a[:1] == ["add-field"]:
        add_field(Path(a[1]), int(a[2]))
    elif a[:1] == ["add-level87"]:
        add_level87(Path(a[1]), int(a[2]), int(a[3]) if len(a) > 3 else BASE87)
    elif a[:1] == ["drop-key"]:
        drop_key(Path(a[1]), a[2])
    elif a[:1] == ["build"]:
        build(Path(a[1]), int(a[2]), a[3] if len(a) > 3 else None)
    elif a[:1] == ["call"]:
        call(a[1], a[2])
    elif a[:1] == ["vectors"]:
        vectors(Path(a[1]), a[2])
    else:
        sys.exit(__doc__)
