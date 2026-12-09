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
  add-frames <genesis> <time>     adds the chain config's ostiaFrames (one rule set at that time, the numbers of tests/frame-send.json) to a genesis file in place.
  break-frames <genesis> <key>    takes one key out of the rule set of ostiaFrames (for the node's refusal test).
  frame-block <state> <time> <n>  one block at exactly that time holding the fixture's ML-DSA-65 send (a type 0x06 transaction, tests/frame-send.json) through the same
                                  calls as `build`. n is how many transactions the block must hold: 0 before the rule set's time (the node leaves the type out), 1 from it. With 1
                                  the RPC's transaction, receipt and block are checked against the fixture, and so are the sender's nonce and the app's storage.
  pool-check <state>              the node's pool takes a type 2 transaction of the funded key (eth_sendRawTransaction answers its hash, and the transaction is pending).
  pool-refuse                     the node's pool refuses the fixture's pool send (a type 0x06 transaction) with an error that says the type is not active: the head is before
                                  the rule set's time.
  pool-block <state> <time>       from the rule set's time: the pool takes the fixture's pool send through eth_sendRawTransaction (the answer is the EIP's transaction hash, and the
                                  transaction is pending, with the type 0x6 and its sender), refuses a copy of it with a broken proof and one at a later nonce, and the node's payload
                                  builder (engine_forkchoiceUpdatedV3 with attributes at that time, engine_getPayloadV5) builds a block that holds it; the block is imported
                                  (engine_newPayloadV4) and made the head, the pool no longer holds the transaction, and the RPC's transaction, receipt and block are as expected. A third send, whose
                                  VERIFY frame cannot run in the gas it declares, is taken by the pool too, left out of the block, and dropped by the pool after a few more builds.
  policy-check tip|cap|none       the node's own pool settings (--txpool.minimum-priority-fee, --rpc.txfeecap) apply to a type 0x06 send: the pool refuses the fixture's priced send
                                  under a minimum tip above its tip (tip) or a fee cap below its max_fee (cap), and takes it with neither (none).
  config-check                    eth_config (EIP-7910) answers: the fork configuration at the head, with the chain's id and a fork id (reth's own add-ons serve it; a node
                                  without it answers "method not found").
  frame-check [pool]              the same RPC checks again at the latest block, which is where the node reads the transaction and its receipt from the database. With `pool`, for
                                  the pool send.
  call <block> <calldata-hex>     eth_call of the probe at a block ('latest' or a number); prints the four words as hex, one per line.
  vectors <file> active|active87|inactive
                                  replays a vectors file (the core crate's) through the probe at the latest block. active: every vector of 0x12 and 0x13 gives its
                                  word, its gas is the least that passes (one less fails the call), and 0x14 is not served (a plain account). active87: the same
                                  for all three. inactive: 0x12, 0x13 and 0x14 are plain accounts (the call succeeds and returns nothing).
Needs eth-account and websockets (demo/requirements.txt).
"""
import importlib.util, json, os, secrets, sys, time as time_module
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
FIXTURE = json.loads((HERE / "frame-send.json").read_text())   # made by chain_fixture.rs; its accounts are in every genesis (the genesis hash cannot change when a field is added)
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
    for send in (FIXTURE, FIXTURE["pool"], FIXTURE["bad"], FIXTURE["fresh"], FIXTURE["priced"], FIXTURE["expiring"], FIXTURE["expiringLater"]):
        for address, fixture_account in send["alloc"].items():
            assert address not in chain["alloc"], f"{address} is in the chain's genesis already"
            chain["alloc"][address] = fixture_account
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


def add_frames(path: Path, time: int) -> None:
    g = json.loads(path.read_text())
    g["config"]["ostiaFrames"] = [{"rev": FIXTURE["rule"]["rev"], "time": time, "mldsa65Gas": FIXTURE["rule"]["mldsa65Gas"], "mldsa87Gas": FIXTURE["rule"]["mldsa87Gas"]}]
    path.write_text(json.dumps(g, indent=2))
    print(f"ostiaFrames[0].time = {time} in {path}")


def break_frames(path: Path, key: str) -> None:
    g = json.loads(path.read_text())
    del g["config"]["ostiaFrames"][0][key]
    path.write_text(json.dumps(g, indent=2))
    print(f"ostiaFrames[0].{key} taken out of {path}")


def drop_key(path: Path, key: str) -> None:
    g = json.loads(path.read_text())
    del g["config"]["ostiaMlDsa"][key]
    path.write_text(json.dumps(g, indent=2))
    print(f"ostiaMlDsa.{key} taken out of {path}")


def import_block(state: Path, time: int, raws: list[str]) -> dict:
    """One block at exactly `time` holding `raws` (or fewer: the node leaves out a transaction it cannot run): built by the node (testing_buildBlockV1), imported through the
    Engine API and made the head. Returns the payload."""
    jwt = bytes.fromhex((state / "reth" / "jwt.hex").read_text().strip())
    parent = mb.rpc_http(HTTP, "eth_getBlockByNumber", ["latest", False])
    assert int(parent["timestamp"], 16) < time, "a block's time must be above its parent's"
    attributes = {"timestamp": hex(time), "prevRandao": mb.ZERO32, "suggestedFeeRecipient": "0x" + "00" * 20, "withdrawals": [], "parentBeaconBlockRoot": mb.ZERO32}
    built = mb.rpc_ws("testing_buildBlockV1", [parent["hash"], attributes, raws, None])
    payload = built["executionPayload"]
    status = mb.rpc_http(ENGINE, "engine_newPayloadV4", [payload, [], mb.ZERO32, built["executionRequests"]], jwt)
    assert status["status"] == "VALID", status
    head = payload["blockHash"]
    fcu = mb.rpc_http(ENGINE, "engine_forkchoiceUpdatedV3", [{"headBlockHash": head, "safeBlockHash": head, "finalizedBlockHash": head}, None], jwt)
    assert fcu["payloadStatus"]["status"] == "VALID", fcu
    return payload


def build(state: Path, time: int, calldata: str | None) -> None:
    raws = []
    if calldata is not None:
        account = Account.from_key(key_of(state))
        nonce = int(mb.rpc_http(HTTP, "eth_getTransactionCount", [account.address, "latest"]), 16)
        tx = Account.sign_transaction(
            {"type": 2, "chainId": int(mb.rpc_http(HTTP, "eth_chainId", []), 16), "nonce": nonce, "to": to_checksum_address(PROBE), "value": 0, "data": calldata,
             "gas": 3_000_000, "maxFeePerGas": 10 * 10**9, "maxPriorityFeePerGas": 10**9}, key_of(state))
        raws.append("0x" + tx.raw_transaction.hex().removeprefix("0x"))
    payload = import_block(state, time, raws)
    assert len(payload["transactions"]) == len(raws), f"the block holds {len(payload['transactions'])} transaction(s), expected {len(raws)}"
    slots = [int(mb.rpc_http(HTTP, "eth_getStorageAt", [PROBE, hex(i), "latest"]), 16) for i in range(4)]
    print(f"block {int(payload['blockNumber'], 16)} at time {time}; probe slots (success, return size, word, gas) {slots}")


def pool_check(state: Path) -> None:
    account = Account.from_key(key_of(state))
    nonce = int(mb.rpc_http(HTTP, "eth_getTransactionCount", [account.address, "latest"]), 16)
    tx = Account.sign_transaction(
        {"type": 2, "chainId": int(mb.rpc_http(HTTP, "eth_chainId", []), 16), "nonce": nonce, "to": to_checksum_address(PROBE), "value": 0, "data": "0x",
         "gas": 100_000, "maxFeePerGas": 10 * 10**9, "maxPriorityFeePerGas": 10**9}, key_of(state))
    raw = "0x" + tx.raw_transaction.hex().removeprefix("0x")
    sent = mb.rpc_http(HTTP, "eth_sendRawTransaction", [raw])
    assert sent == "0x" + tx.hash.hex().removeprefix("0x"), f"eth_sendRawTransaction answered {sent}"
    pending = mb.rpc_http(HTTP, "eth_getTransactionByHash", [sent])
    assert pending is not None and pending["blockNumber"] is None and pending["type"] == "0x2", pending
    print(f"ok: the pool took the type 2 transaction {sent}")


def send_error(raw: str) -> str:
    """The error eth_sendRawTransaction answers for these bytes (the helper exits on a JSON-RPC error, with its text)."""
    try:
        mb.rpc_http(HTTP, "eth_sendRawTransaction", [raw])
    except SystemExit as e:
        return str(e)
    raise AssertionError("the pool took the transaction")


def pool_refuse() -> None:
    error = send_error(FIXTURE["pool"]["raw"])
    assert "not active" in error, error
    assert mb.rpc_http(HTTP, "eth_getTransactionByHash", [FIXTURE["pool"]["txHash"]]) is None
    print(f"ok: the pool refused the type 0x06 transaction before the rule set's time: {error[:120]}")


def pool_hashes() -> list[str]:
    """The hashes of the transactions the pool holds (pending and queued), over the WebSocket's txpool module."""
    content = mb.rpc_ws("txpool_content", [])
    return [t["hash"] for sub in ("pending", "queued") for by_nonce in content[sub].values() for t in by_nonce.values()]


def pool_block(state: Path, time: int) -> None:
    p = FIXTURE["pool"]
    jwt = bytes.fromhex((state / "reth" / "jwt.hex").read_text().strip())
    # A copy whose signature is broken is refused at its claim, before any state is read; a copy at the nonce after is refused as a second pending transaction.
    error = send_error(p["forgedRaw"])
    assert "claim" in error, error
    error = send_error(p["laterNonceRaw"])
    assert "nonce" in error, error
    assert mb.rpc_http(HTTP, "eth_getTransactionByHash", [p["txHash"]]) is None, "a refused transaction is in the pool"
    # The pool simulates the validation prefix (EIP-8141, "Validation Trace Rules"): a send whose VERIFY frame cannot run in the gas it declares is refused at the door, and so is the
    # send of a fresh sender with no code that names an account with a balance as its sponsor (its deploy frame, to any contract, installs nothing at the sender).
    bad = FIXTURE["bad"]
    error = send_error(bad["raw"])
    assert "validation" in error, error
    fresh = FIXTURE["fresh"]
    error = send_error(fresh["raw"])
    assert "validation" in error, error
    assert mb.rpc_http(HTTP, "eth_getTransactionByHash", [bad["txHash"]]) is None and mb.rpc_http(HTTP, "eth_getTransactionByHash", [fresh["txHash"]]) is None, "a refused transaction is in the pool"
    sent = mb.rpc_http(HTTP, "eth_sendRawTransaction", [p["raw"]])
    assert sent == p["txHash"], f"eth_sendRawTransaction answered {sent}, the EIP's hash is {p['txHash']}"
    pending = mb.rpc_http(HTTP, "eth_getTransactionByHash", [sent])
    assert pending is not None and pending["blockNumber"] is None and pending["type"] == "0x6" and pending["from"].lower() == p["sender"].lower(), pending
    # The payload builder: a forkchoice update with attributes starts the job, and the payload it resolves to holds the pool's transaction.
    parent = mb.rpc_http(HTTP, "eth_getBlockByNumber", ["latest", False])
    assert int(parent["timestamp"], 16) < time, "a block's time must be above its parent's"
    head = parent["hash"]
    attributes = {"timestamp": hex(time), "prevRandao": mb.ZERO32, "suggestedFeeRecipient": "0x" + "00" * 20, "withdrawals": [], "parentBeaconBlockRoot": mb.ZERO32}
    fcu = mb.rpc_http(ENGINE, "engine_forkchoiceUpdatedV3", [{"headBlockHash": head, "safeBlockHash": head, "finalizedBlockHash": head}, attributes], jwt)
    assert fcu["payloadStatus"]["status"] == "VALID" and fcu["payloadId"], fcu
    envelope = mb.rpc_http(ENGINE, "engine_getPayloadV5", [fcu["payloadId"]], jwt)
    payload = envelope["executionPayload"]
    assert [t for t in payload["transactions"]] == [p["raw"]], f"the built block holds {len(payload['transactions'])} transaction(s), not just the pool's send"
    assert int(payload["timestamp"], 16) == time
    status = mb.rpc_http(ENGINE, "engine_newPayloadV4", [payload, [], mb.ZERO32, envelope["executionRequests"]], jwt)
    assert status["status"] == "VALID", status
    block_hash = payload["blockHash"]
    fcu = mb.rpc_http(ENGINE, "engine_forkchoiceUpdatedV3", [{"headBlockHash": block_hash, "safeBlockHash": block_hash, "finalizedBlockHash": block_hash}, None], jwt)
    assert fcu["payloadStatus"]["status"] == "VALID", fcu
    frame_check("pool")
    # The pool has dropped it: it is in a block now.
    assert p["txHash"] not in pool_hashes(), "the pool still holds the included transaction"
    print(f"ok: the pool took {sent}, the payload builder built block {int(payload['blockNumber'], 16)} at time {time} with it")
    expiring_eviction(state, time, block_hash, attributes, jwt)


def expiring_eviction(state: Path, time: int, head: str, attributes: dict, jwt: bytes) -> None:
    """Two sends with an expiry frame, taken by the pool while the head is before their deadlines.

    The first is offered to blocks after its deadline the way builder.py does it (testing_buildBlockV1 with the list of transactions, started with
    --testing.skip-invalid-transactions): each block leaves it out, the transaction stays in the pool, and after the bounded number of such builds the pool drops it.
    The second is dropped when a block after its deadline becomes the head (the pool checks its transactions again at a new head)."""
    first, later = FIXTURE["expiring"], FIXTURE["expiringLater"]
    assert first["deadline"] > time and later["deadline"] > time, "the deadlines are after the head"
    for e in (first, later):
        assert mb.rpc_http(HTTP, "eth_sendRawTransaction", [e["raw"]]) == e["txHash"]
    assert {first["txHash"], later["txHash"]} <= set(pool_hashes())
    after = max(first["deadline"], later["deadline"]) + 10
    for round_ in range(1, 4):
        assert first["txHash"] in pool_hashes(), f"the pool dropped the send after {round_ - 1} builds"
        built = mb.rpc_ws("testing_buildBlockV1", [head, {**attributes, "timestamp": hex(after + round_)}, [first["raw"]], None])
        assert built["executionPayload"]["transactions"] == [], "a block after the deadline holds the expired send"
    assert first["txHash"] not in pool_hashes(), "the pool still holds the send that cannot run after 3 builds"
    print("ok: the pool dropped the expired send after 3 testing_buildBlockV1 builds that left it out")
    # A block after both deadlines becomes the head: the pool checks its transactions again and drops the second.
    import_block(state, after + 5, [])
    for _ in range(20):
        if later["txHash"] not in pool_hashes():
            print("ok: the pool dropped the expired send when a block after its deadline became the head")
            return
        time_module.sleep(0.5)
    raise AssertionError("the pool still holds a send whose deadline has passed at the new head")


def frame_check(which: str = "first") -> None:
    """What the RPC says about the fixture's transaction (or the pool send's), which must be in the chain."""
    f = FIXTURE["pool"] if which == "pool" else FIXTURE
    e = f["expect"]
    sender = f["sender"]
    receipt = mb.rpc_http(HTTP, "eth_getTransactionReceipt", [f["txHash"]])
    assert receipt is not None, "the transaction has no receipt"
    assert receipt["type"] == "0x6", receipt
    assert receipt["transactionHash"] == f["txHash"], receipt
    assert receipt["payer"].lower() == e["payer"].lower(), receipt
    assert receipt["status"] == hex(e["receiptStatus"]), receipt
    assert int(receipt["cumulativeGasUsed"], 16) == e["cumulativeGasUsed"], f"cumulative gas {int(receipt['cumulativeGasUsed'], 16)}, expected {e['cumulativeGasUsed']}"
    assert [int(x["status"], 16) for x in receipt["frameReceipts"]] == e["frameStatuses"], receipt["frameReceipts"]
    assert [int(x["gasUsed"]["execution"], 16) for x in receipt["frameReceipts"]] == e["frameGasExecution"], receipt["frameReceipts"]
    tx = mb.rpc_http(HTTP, "eth_getTransactionByHash", [f["txHash"]])
    assert tx["type"] == "0x6" and tx["hash"] == f["txHash"] and tx["from"].lower() == sender.lower(), tx
    assert tx["input"] == f["raw"], "the transaction's input is not the EIP-2718 bytes sent"
    assert "r" not in tx and "s" not in tx and "v" not in tx, "a frame transaction has no signature"
    assert tx["blockHash"] == receipt["blockHash"] and tx["blockNumber"] == receipt["blockNumber"]
    block = mb.rpc_http(HTTP, "eth_getBlockByNumber", [receipt["blockNumber"], True])
    assert [t["hash"] for t in block["transactions"]] == [f["txHash"]], "the block holds the transaction"
    assert block["transactions"][0]["type"] == "0x6"
    assert int(mb.rpc_http(HTTP, "eth_getTransactionCount", [sender, "latest"]), 16) == e["senderNonceAfter"], "the sender's nonce"
    assert int(mb.rpc_http(HTTP, "eth_getStorageAt", [f["app"], "0x0", "latest"]), 16) == e["appSlot0"], "the app's storage"
    assert int(mb.rpc_http(HTTP, "eth_getBalance", [sender, "latest"]), 16) < int(f["alloc"][sender.removeprefix("0x")]["balance"], 16), "the payer paid"
    # The other reads the stack makes of a block: its receipts, its raw bytes (the prover's input), its execution witness and its traces (the explorer's).
    receipts = mb.rpc_http(HTTP, "eth_getBlockReceipts", [receipt["blockNumber"]])
    assert [r["transactionHash"] for r in receipts] == [f["txHash"]] and receipts[0]["type"] == "0x6", receipts
    raw_block = mb.rpc_http(HTTP, "debug_getRawBlock", [receipt["blockNumber"]])
    assert isinstance(raw_block, str) and f["raw"].removeprefix("0x") in raw_block, "debug_getRawBlock does not hold the transaction's bytes"
    witness = mb.rpc_http(HTTP, "debug_executionWitness", [receipt["blockNumber"]])
    assert witness["state"] and witness["headers"], "debug_executionWitness gave no state or headers"
    traces = mb.rpc_http(HTTP, "trace_replayBlockTransactions", [receipt["blockNumber"], ["trace"]])
    assert len(traces) == 1 and traces[0]["transactionHash"] == f["txHash"], traces
    print(f"ok: the frame transaction {f['txHash']} in block {int(receipt['blockNumber'], 16)}: type 0x6, payer {receipt['payer']}, {len(receipt['frameReceipts'])} frames, gas {int(receipt['cumulativeGasUsed'], 16)}")


def policy_check(which: str) -> None:
    """The node's own pool settings apply to a type 0x06 send: with a minimum tip above the send's the pool refuses it ("tip"), with a fee cap below its max_fee it refuses it
    ("cap"), and with neither it takes it ("none")."""
    p = FIXTURE["priced"]
    if which == "none":
        assert mb.rpc_http(HTTP, "eth_sendRawTransaction", [p["raw"]]) == p["txHash"]
        assert p["txHash"] in pool_hashes()
        print("ok: with no minimum tip and no fee cap the pool took the send")
        return
    error = send_error(p["raw"])
    expected = {"tip": "below the pool's minimum", "cap": "fee cap"}[which]
    assert expected in error, error
    assert p["txHash"] not in pool_hashes()
    print(f"ok: the pool refused the send under the node's own {which} setting: {error[:120]}")


def config_check() -> None:
    """eth_config answers, with the chain's id and a fork id at the head."""
    config = mb.rpc_http(HTTP, "eth_config", [])
    current = config["current"]
    assert current["chainId"] == mb.rpc_http(HTTP, "eth_chainId", []), config
    assert current["forkId"].startswith("0x"), config
    print(f"ok: eth_config answers, chain {int(current['chainId'], 16)}, fork id {current['forkId']}")


def frame_block(state: Path, time: int, expect: int) -> None:
    payload = import_block(state, time, [FIXTURE["raw"]])
    assert len(payload["transactions"]) == expect, f"the block holds {len(payload['transactions'])} transaction(s), expected {expect}"
    if expect == 0:
        assert mb.rpc_http(HTTP, "eth_getTransactionReceipt", [FIXTURE["txHash"]]) is None
        assert int(mb.rpc_http(HTTP, "eth_getTransactionCount", [FIXTURE["sender"], "latest"]), 16) == 1, "the sender's nonce moved"
        print(f"ok: block {int(payload['blockNumber'], 16)} at time {time} holds no transaction: the type is left out")
    else:
        frame_check()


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
    elif a[:1] == ["add-frames"]:
        add_frames(Path(a[1]), int(a[2]))
    elif a[:1] == ["break-frames"]:
        break_frames(Path(a[1]), a[2])
    elif a[:1] == ["frame-block"]:
        frame_block(Path(a[1]), int(a[2]), int(a[3]))
    elif a[:1] == ["pool-check"]:
        pool_check(Path(a[1]))
    elif a[:1] == ["pool-refuse"]:
        pool_refuse()
    elif a[:1] == ["pool-block"]:
        pool_block(Path(a[1]), int(a[2]))
    elif a[:1] == ["frame-check"]:
        frame_check(*a[1:2])
    elif a[:1] == ["policy-check"]:
        policy_check(a[1])
    elif a[:1] == ["config-check"]:
        config_check()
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
