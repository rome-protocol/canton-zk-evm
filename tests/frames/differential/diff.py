#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
"""The differential run and the load run of the frame transaction work (see README.md).

  genesis  OUT --corpus DIR [--prices FILE] [--no-frames]
                       the chain's genesis: network/genesis.json with the corpus's accounts, a funded key (never printed), the probe contract and the
                       0x14 caller, ostiaMlDsa and ostiaFrames from the prices, and the corpus's block gas limit. Writes OUT/genesis.json, OUT/config.json and OUT/funding.key.
  pins     PINS --image IMAGE --gas-limit N
                       prints the run's copy of PINS: the node image under test and the block gas cap of the run (the node's --builder.gaslimit and --rpc.gascap).
  run      --state DIR --corpus DIR --out DIR [--load N] [--only CLASS,...] [--cut]
                       builds the plan's blocks on the node that network/reth/launch.sh started (the ports are launch.sh's) and exports each block, its
                       witness and its header into OUT/blocks/. With --cut the last blocks of the run are the pre-check's: over-budget candidates, cut
                       by the producer's own functions (builder/precheck.py), and a block after each.
  check    --out DIR --genesis FILE --elf FILE [--blocks-from DIR] [--stop-on-disagree]
                       for each exported block: the guest's input, the guest natively, and the guest in the emulator; the state root, the receipts root and
                       the gas used must be the node's. Writes OUT/results.jsonl and OUT/REPORT.md, and OUT/prove/ (the inputs and index.tsv for prove.sh).
  fetch    --rpc URL --from N --to M --out DIR
                       the same export for blocks of a node that holds them (a scratch node on a copy of a data folder, never the live one): read-only calls.
  scratch  --state COPY --out DIR
                       the state folder of the scratch node of the real-block run: the copy's genesis.json and reth-data, and a jwt.hex generated now (the copy's own is never used).
  real-genesis --genesis FILE --out DIR [--prices FILE] --frames-time T
                       the two chain configs a real block runs under: the chain's own (before the rule set) and one with the first rule set started. A prices file of the release's shape
                       (a `prices` list) gives the second the list at T, and ML-DSA-87 from T.
  config   --prices FILE --mldsa T --mldsa87 T --frames T
                       prints the two Ostia fields of the chain config for these times and prices (what `genesis` writes; the node's tests read it with the reader the node and the guest use).

Needs eth-account and websockets (demo/requirements.txt) for the commands that talk to the node or sign.
"""
import argparse
import hashlib
import importlib.util
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent.parent
sys.path.insert(0, str(ROOT / "builder"))
import precheck as pc  # noqa: E402  (the producer's own pre-check: the verdicts, the budgets and the cut)

TX_GAS_CAP = 16_777_216           # EIP-7825, in force on Osaka
BALANCE = 10**30
STOCK_MAX_FEE = 10**19            # per gas: far above the base fee after 100 full blocks
PROBE = "0x00000000000000000000000000000000000a11ce"
CALLER14 = "0x00000000000000000000000000000000000ca114"
CALLER_0B = {0x12: "0x00000000000000000000000000000000c0ffee12", 0x13: "0x00000000000000000000000000000000c0ffee13", 0x14: "0x00000000000000000000000000000000c0ffee14"}   # call the valid input at a message of 0 bytes
TIME_STEP = 2


# ---- the chain config ----

PRICE_KEYS = ("base44", "base65", "perWord", "base87")


def prices_of(path: Path | None) -> dict:
    """The prices file. Two shapes. Today's: the live `ostiaMlDsa` prices (`base44`, `base65`, `perWord`, `base87`) and the verifiers' gas of the rule set (`mldsa65Gas`, `mldsa87Gas`). The
    release's: the same, and a list `prices` of one entry (`base44`, `base65`, `base87`, `perWord`, and no time: it starts at the rule set's time, which is also the time ML-DSA-87
    starts at), the prices of the chain from the release; the top-level prices are the first entry, in force until then."""
    p = json.loads((path or HERE / "prices.json").read_text())
    for k in (*PRICE_KEYS, "mldsa65Gas", "mldsa87Gas"):
        assert isinstance(p.get(k), int), f"the prices file has no number {k}"
    if "prices" in p:
        assert isinstance(p["prices"], list) and len(p["prices"]) == 1, "the prices list has one entry, the release's"
        entry = p["prices"][0]
        assert isinstance(entry, dict) and set(entry) == set(PRICE_KEYS), f"the release entry has exactly {PRICE_KEYS}, and no time (it starts at the rule set's time)"
        assert all(isinstance(entry[k], int) for k in PRICE_KEYS), "the release entry's prices are numbers"
    return p


def release_of(prices: dict) -> dict | None:
    """The release's entry of a prices file (without its time), or None for today's shape."""
    return {k: prices["prices"][0][k] for k in PRICE_KEYS} if "prices" in prices else None


def config_fields(times: dict, prices: dict, frames: bool = True) -> dict:
    """The chain config's two Ostia fields for the corpus's times and prices. With the release's shape the first entry is today's prices, the list has the release's at the rule set's
    time, and `time87` is that time too (the reader's rule: the list's first time, `time87` and rule set 1's time are one number; the corpus is made for it)."""
    mldsa = {"time": times["mldsa"], "base44": prices["base44"], "base65": prices["base65"], "perWord": prices["perWord"], "time87": times["mldsa87"], "base87": prices["base87"]}
    release = release_of(prices)
    if release is not None:
        assert frames, "a price list needs the rule set whose time it starts at"
        assert times["mldsa87"] == times["frames"], "the corpus of the release's shape has ML-DSA-87 start at the rule set's time"
        mldsa["prices"] = [{"time": times["frames"], **release}]
    fields = {"ostiaMlDsa": mldsa}
    if frames:
        fields["ostiaFrames"] = [{"rev": 1, "time": times["frames"], "mldsa65Gas": prices["mldsa65Gas"], "mldsa87Gas": prices["mldsa87Gas"]}]
    return fields


def make_genesis(base: dict, corpus: dict, extra_alloc: dict, prices: dict, frames: bool = True) -> dict:
    g = json.loads(json.dumps(base))
    g["config"].update(config_fields(corpus["times"], prices, frames))
    assert g["config"]["chainId"] == corpus["chainId"], "the corpus is for another chain id"
    assert isinstance(corpus["gasLimit"], int) and corpus["gasLimit"] > 0, "the corpus has no gas limit"
    g["gasLimit"] = hex(corpus["gasLimit"])      # the run's block gas limit, the one the corpus was made for (the node's builder keeps it: PINS' GAS_CAP of the run)
    for source in (corpus["alloc"], extra_alloc):
        for address, account in source.items():
            assert address not in g["alloc"], f"{address} is in the genesis already"
            g["alloc"][address] = account
    return g


# ---- the contract that calls 0x14 in a loop ----

OP = {"STOP": 0x00, "SUB": 0x03, "ISZERO": 0x15, "CALLDATALOAD": 0x35, "CODECOPY": 0x39, "GAS": 0x5A, "JUMP": 0x56, "JUMPI": 0x57, "JUMPDEST": 0x5B,
      "PUSH0": 0x5F, "DUP1": 0x80, "SWAP1": 0x90, "STATICCALL": 0xFA, "REVERT": 0xFD}


def call14_loop(input_bytes: bytes, addr: int = 0x14) -> bytes:
    """Runtime code: calldata word 0 is n; n times it copies `input_bytes` (an input of the precompile at `addr`) from its own code into memory and calls `addr` on it, and reverts if a
    call fails. The input follows the code."""
    program = [
        "PUSH0", "CALLDATALOAD",
        ("LABEL", "loop"), "JUMPDEST",
        "DUP1", "ISZERO", ("JUMP2", "end"), "JUMPI",
        ("PUSH2", len(input_bytes)), ("OFFSET",), "PUSH0", "CODECOPY",
        ("PUSH1", 0x20), "PUSH0", ("PUSH2", len(input_bytes)), "PUSH0", ("PUSH1", addr), "GAS", "STATICCALL",
        "ISZERO", ("JUMP2", "fail"), "JUMPI",
        ("PUSH1", 1), "SWAP1", "SUB",
        ("JUMP2", "loop"), "JUMP",
        ("LABEL", "end"), "JUMPDEST", "STOP",
        ("LABEL", "fail"), "JUMPDEST", "PUSH0", "PUSH0", "REVERT",
    ]
    # Pass one: the labels; pass two: the bytes (every push of an offset is a PUSH2, so the size does not depend on the value).
    def emit(labels: dict, data_at: int) -> bytes:
        out = bytearray()
        for item in program:
            if isinstance(item, str):
                out.append(OP[item])
            elif item[0] == "LABEL":
                labels.setdefault(item[1], len(out))
            elif item[0] == "JUMP2":
                out += bytes([0x61]) + labels.get(item[1], 0).to_bytes(2, "big")
            elif item[0] == "PUSH2":
                out += bytes([0x61]) + item[1].to_bytes(2, "big")
            elif item[0] == "PUSH1":
                out += bytes([0x60, item[1]])
            elif item[0] == "OFFSET":
                out += bytes([0x61]) + data_at.to_bytes(2, "big")
        return bytes(out)
    labels: dict = {}
    size = len(emit(labels, 0))
    labels = {}
    emit(labels, size)
    code = emit(labels, size)
    assert len(code) == size
    return code + input_bytes


FULL_INPUT = {"0x12": 3764, "0x13": 5293, "0x14": 7251}   # key + signature + a 32-byte message


def known_answer(vectors: dict, addr: str, valid: bool) -> dict:
    """A vector of the core crate's file at the full input length of the address: one whose signature verifies (the answer is 1) or one whose does not."""
    for v in vectors["vectors"]:
        if v["addr"] == addr and len(v["input"]) // 2 == FULL_INPUT[addr] and v["output"].endswith("1") == valid:
            return v
    raise AssertionError(f"no {'valid' if valid else 'invalid'} vector of {addr} at {FULL_INPUT[addr]} bytes")


def zero_message_input(vectors: dict, addr: str) -> bytes:
    """The valid input of the core crate's file at a message of 0 bytes (the full input less its 32-byte message): the price of the address is then its base."""
    (v,) = [v for v in vectors["vectors"] if v["addr"] == addr and len(v["input"]) // 2 == FULL_INPUT[addr] - 32 and v["output"].endswith("1")]
    return bytes.fromhex(v["input"])


def zero_message_callers(vectors: dict) -> dict:
    """The genesis accounts of the callers of 0x12, 0x13 and 0x14 on the valid input at a message of 0 bytes."""
    return {caller.removeprefix("0x"): {"balance": "0x0", "nonce": "0x1", "code": "0x" + call14_loop(zero_message_input(vectors, hex(addr)), addr).hex()} for addr, caller in CALLER_0B.items()}


def valid_14_input(vectors: dict) -> tuple[bytes, int]:
    """A valid 0x14 input of the core crate's file: its bytes and its gas."""
    v = known_answer(vectors, "0x14", True)
    return bytes.fromhex(v["input"]), v["gas"]


def calls_for(budget_gas: int, per_call: int, base: int) -> int:
    """How many calls fit in `budget_gas` when one costs `per_call` and the transaction has `base` gas besides."""
    return max(0, (budget_gas - base) // per_call)


def call14_plan(gas_limit: int, per_call: int, base: int = 21_000 + 16 * 32 + 6_000, cap: int = TX_GAS_CAP) -> list[tuple[int, int]]:
    """The transactions of a block of direct calls to 0x14: `(calls, gas limit)` of each. They fill the block to 99.5 per cent of `gas_limit`. A transaction may not take more than `cap`
    (EIP-7825) of gas, so each takes the most that fits under it (the last one what is left); a gas limit is the gas the calls need and a margin, under the cap and under what the block
    has left when the transaction comes (a block takes a transaction whose gas limit fits what is left)."""
    budget = int(gas_limit * 0.995)
    used = 0
    out = []
    while True:
        n = calls_for(min(budget - used, cap), per_call, base)
        if n == 0:
            return out
        needs = base + n * per_call
        out.append((n, min(cap, needs + 200_000, gas_limit - used - 1_000)))
        used += needs


# ---- the plan ----

STOCK_PRE = ["stock-pre-1", "stock-pre-2"]


def load_corpus(directory: Path) -> dict:
    corpus = json.loads((directory / "corpus.json").read_text())
    corpus["_dir"] = str(directory)
    return corpus


def corpus_block(corpus: dict, entry: dict) -> dict:
    return json.loads((Path(corpus["_dir"]) / entry["file"]).read_text())


def plan(corpus: dict, load_blocks_call14: int, cut: bool) -> list[dict]:
    """The blocks of the run in order, each `{id, class, phase, mode, time, txs}`. A tx is `{"raw", "hash", "included"}` for a transaction of the corpus or `{"stock": ...}`
    for one signed when the block is built (it needs the nonce the chain has). The times only rise: the stock blocks before the first rule set, the ML-DSA blocks, the frame
    transaction offered before its time, and then the corpus."""
    t = corpus["times"]
    blocks: list[dict] = []

    def add(id_, class_, phase, mode, time_, txs):
        blocks.append({"id": id_, "class": class_, "phase": phase, "mode": mode, "time": time_, "txs": txs})

    # Before ostiaMlDsa: stock types only.
    add("stock-pre-1", "stock", "pre", "pool", t["mldsa"] // 2, [{"stock": "transfer"}, {"stock": "transfer"}])
    add("stock-pre-2", "stock", "pre", "pool", t["mldsa"] // 2 + TIME_STEP, [{"stock": "transfer"}])
    # From ostiaMlDsa: 0x12 and 0x13 answer, 0x14 is a plain account until time87; each through the probe contract and as a transaction.
    add("mldsa-12-13", "mldsa", "mldsa", "pool", t["mldsa"] + TIME_STEP, [{"stock": "probe", "addr": 0x12}, {"stock": "probe", "addr": 0x13, "valid": True}, {"stock": "probe", "addr": 0x14}])
    # With the release's shape (a price list) ML-DSA-87 starts at the rule set's time, which is also the time the new prices start at: 0x12 and 0x13 are called in a block before it (the
    # prices of today, 0x14 a plain account) and in the first block from it (the release's prices, 0x14 answering), with the known answers of the three.
    release = t["mldsa87"] == t["frames"]
    if release:
        add("mldsa-before-t", "mldsa", "mldsa", "pool", t["frames"] - 2 * TIME_STEP,
            [{"stock": "probe", "addr": 0x12, "valid": True}, {"stock": "probe", "addr": 0x13, "valid": True}, {"stock": "probe", "addr": 0x14, "valid": True}])
    else:
        add("mldsa-before-87", "mldsa", "mldsa", "pool", t["mldsa87"] - TIME_STEP, [{"stock": "probe", "addr": 0x14, "valid": True}])
        add("mldsa-at-87", "mldsa", "mldsa87", "pool", t["mldsa87"], [{"stock": "probe", "addr": 0x14, "valid": True}, {"stock": "probe", "addr": 0x14, "valid": False}, {"stock": "probe", "addr": 0x13, "valid": True}])
    by_id = {e["id"]: e for e in corpus["blocks"]}
    first = corpus_block(corpus, by_id["ci-01-first-send"])
    # A frame transaction before its rule set's time: the node leaves it out (the builder's call with the list), and the same transaction is in the first block of the rule set.
    add("frames-before-t", "ci", "preT", "list", t["frames"] - TIME_STEP, [{**x, "included": False} for x in first["txs"]])
    now = t["frames"]

    def next_time():
        nonlocal now
        now += TIME_STEP
        return now

    for entry in corpus["blocks"]:
        if entry["class"] not in ("ci", "gen", "pf"):
            continue
        b = corpus_block(corpus, entry)
        txs = [{k: x[k] for k in ("raw", "hash", "included", "label", "sender", "succeeds")} for x in b["txs"]]
        if entry["id"] == "ci-01-first-send":
            time_ = t["frames"]          # the first block from the rule set's time
            if release:
                # The block at the price change: the known answers of the four calls, at the release's prices, beside the first frame transaction.
                txs += [{"stock": "probe", "addr": 0x12, "valid": True}, {"stock": "probe", "addr": 0x13, "valid": True}, {"stock": "probe", "addr": 0x14, "valid": True},
                        {"stock": "probe", "addr": 0x14, "valid": False}]
        else:
            time_ = next_time()
        if entry["class"] == "gen":
            txs += [{"stock": "transfer"}, {"stock": "transfer"}]   # the older types beside the frame transactions
        if entry["id"] == "ci-02-self-paid":
            txs += [{"stock": "transfer"}, {"stock": "call14", "n": 1}]
        # The pool takes a frame transaction only when the head is at or after the rule set's time (it judges a transaction by the head it would be built on), so the first block
        # from that time is built by the builder's own list call, as every block of the producer is; the pool serves the blocks after it.
        mode = "list" if entry["id"] == "ci-01-first-send" else entry["mode"]
        add(entry["id"], entry["class"], "from", mode, time_, txs)
        if entry["id"] == "ci-07-refused-cases":
            # Direct calls to 0x14 from a contract, valid and invalid, after time87.
            add("ci-08-direct-0x14", "ci", "from", "pool", next_time(), [{"stock": "probe", "addr": 0x14, "valid": True}, {"stock": "probe", "addr": 0x14, "valid": False}, {"stock": "call14", "n": 3}])
    # The prices in a real block: n calls to each precompile on the valid input at a message of 0 bytes, for n = 0 and 10 (a per-call figure is the difference of the two blocks).
    for addr in CALLER_0B:
        for n in (0, 10):
            add(f"price-{addr:x}-n{n}", "price", "from", "pool", next_time(), [{"stock": "callzero", "addr": addr, "n": n}])
    ordinary = [e for e in corpus["blocks"] if e["class"] in ("load65", "load87", "mixed")]
    for cls in ("load65", "load87", "mixed"):
        for entry in [e for e in ordinary if e["class"] == cls]:
            if entry["id"].startswith("cut"):
                continue
            b = corpus_block(corpus, entry)
            add(entry["id"], cls, "from", "pool", next_time(), [{k: x[k] for k in ("raw", "hash", "included", "label", "sender", "succeeds")} for x in b["txs"]])
    for i in range(load_blocks_call14):
        add(f"call14-{i:03d}", "call14", "from", "pool", next_time(), [{"stock": "call14", "fill": True}])
    if cut:
        # Each candidate is cut by the pre-check's own functions, and a block after it shows that the chain goes on: a transfer, and after the last of the corpus's candidates the corpus's own
        # block of one send.
        candidates = [e for e in corpus["blocks"] if e["class"] in ("cut65", "cut87", "cutmixed")]
        for i, entry in enumerate(candidates):
            b = corpus_block(corpus, entry)
            add(entry["id"], entry["class"], "from", "list", next_time(), [{k: x[k] for k in ("raw", "hash", "included", "label", "sender", "succeeds")} for x in b["txs"]])
            if i + 1 < len(candidates):
                add(f"after-{entry['id']}", "after", "from", "pool", next_time(), [{"stock": "transfer"}])
        for entry in corpus["blocks"]:
            if entry["class"] == "after":
                b = corpus_block(corpus, entry)
                add(entry["id"], "after", "from", "pool", next_time(), [{k: x[k] for k in ("raw", "hash", "included", "label", "sender", "succeeds")} for x in b["txs"]])
        add("cut14-000", "cut14", "from", "list", next_time(), [{"stock": "call14", "fill": True}])
        add("after-cut14", "after", "from", "pool", next_time(), [{"stock": "transfer"}])
    times = [b["time"] for b in blocks]
    assert times == sorted(set(times)), "the block times must rise"
    return blocks


# ---- stock transactions ----

class Stock:
    """Signs type 2 transactions of the funded key, keeping its nonce."""

    def __init__(self, key: str, chain_id: int, nonce: int):
        self.key, self.chain_id, self.nonce = key, chain_id, nonce

    def raw(self, to: str, data: bytes = b"", gas: int = 100_000, value: int = 0) -> str:
        from eth_account import Account
        from eth_utils import to_checksum_address
        tx = {"type": 2, "chainId": self.chain_id, "nonce": self.nonce, "to": to_checksum_address(to), "value": value, "data": "0x" + data.hex(), "gas": gas,
              "maxFeePerGas": STOCK_MAX_FEE, "maxPriorityFeePerGas": 10**9}
        self.nonce += 1
        return "0x" + Account.sign_transaction(tx, self.key).raw_transaction.hex().removeprefix("0x")


# ---- the node ----

def load_module(path: Path, name: str):
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


class Node:
    """The node that launch.sh started: its ports are launch.sh's, and every call goes over the loopback."""

    def __init__(self, state: Path):
        self.mb = load_module(ROOT / "prover" / "make-block.py", "make_block")
        self.jwt = bytes.fromhex((state / "reth" / "jwt.hex").read_text().strip())
        self.zero = self.mb.ZERO32

    def http(self, method: str, params: list):
        return self.mb.rpc_http(self.mb.HTTP, method, params)

    def ws(self, method: str, params: list):
        return self.mb.rpc_ws(method, params)

    def engine(self, method: str, params: list):
        return self.mb.rpc_http(self.mb.ENGINE, method, params, self.jwt)

    def send(self, raw: str) -> str | None:
        """The pool's answer: None when it took the transaction, else the error."""
        try:
            self.http("eth_sendRawTransaction", [raw])
            return None
        except SystemExit as e:
            return str(e)

    def head(self) -> dict:
        return self.http("eth_getBlockByNumber", ["latest", False])

    def attributes(self, time_: int) -> dict:
        return {"timestamp": hex(time_), "prevRandao": self.zero, "suggestedFeeRecipient": "0x" + "00" * 20, "withdrawals": [], "parentBeaconBlockRoot": self.zero}

    def make_head(self, block_hash: str) -> None:
        fcu = self.engine("engine_forkchoiceUpdatedV3", [{"headBlockHash": block_hash, "safeBlockHash": block_hash, "finalizedBlockHash": block_hash}, None])
        assert fcu["payloadStatus"]["status"] == "VALID", fcu

    def import_payload(self, payload: dict, requests: list) -> None:
        status = self.engine("engine_newPayloadV4", [payload, [], self.zero, requests])
        assert status["status"] == "VALID", status
        self.make_head(payload["blockHash"])

    def build_list(self, raws: list[str], time_: int) -> dict:
        """The producer's own call: reth builds a block of exactly this list at this time (a transaction it cannot run is left out), and it becomes the head."""
        parent = self.head()
        assert int(parent["timestamp"], 16) < time_, "a block's time must be above its parent's"
        built = self.ws("testing_buildBlockV1", [parent["hash"], self.attributes(time_), raws, None])
        self.import_payload(built["executionPayload"], built["executionRequests"])
        return built["executionPayload"]

    def build_pool(self, raws: list[str], time_: int) -> tuple[dict, list[str]]:
        """The pool and the payload builder: the transactions go through eth_sendRawTransaction (the errors are returned), a forkchoice update with attributes starts the job, and
        engine_getPayloadV5 gives the block, which is imported and made the head."""
        errors = [e for raw in raws if (e := self.send(raw)) is not None]
        parent = self.head()
        assert int(parent["timestamp"], 16) < time_, "a block's time must be above its parent's"
        head = parent["hash"]
        fcu = self.engine("engine_forkchoiceUpdatedV3", [{"headBlockHash": head, "safeBlockHash": head, "finalizedBlockHash": head}, self.attributes(time_)])
        assert fcu["payloadStatus"]["status"] == "VALID" and fcu["payloadId"], fcu
        envelope = self.engine("engine_getPayloadV5", [fcu["payloadId"]])
        self.import_payload(envelope["executionPayload"], envelope["executionRequests"])
        return envelope["executionPayload"], errors

    def rewind(self, block_hash: str) -> None:
        self.make_head(block_hash)

    def export(self, number: int, dest: Path, meta: dict) -> dict:
        n = hex(number)
        dest.mkdir(parents=True, exist_ok=True)
        (dest / "block.rlp").write_text(self.http("debug_getRawBlock", [n]))
        (dest / "witness.json").write_text(json.dumps(self.http("debug_executionWitness", [n])))
        header = self.http("eth_getBlockByNumber", [n, False])
        (dest / "header.json").write_text(json.dumps(header))
        (dest / "meta.json").write_text(json.dumps(meta, indent=1))
        return header


def hash_of(raw: str) -> str:
    """The hash a block lists for a transaction of types 0 to 4 is keccak of its bytes; for a frame transaction the corpus gives it. Only used to match what a payload holds."""
    from eth_utils import keccak
    return "0x" + keccak(bytes.fromhex(raw.removeprefix("0x"))).hex()


class Run:
    """The run's state: the node, the stock signer, the probe and the 0x14 caller."""

    def __init__(self, node: Node, state: Path, corpus: dict, out: Path):
        from eth_account import Account
        self.node, self.out, self.corpus = node, out, corpus
        key = "0x" + (state / "funding.key").read_text().strip()
        self.account = Account.from_key(key)
        chain_id = int(node.http("eth_chainId", []), 16)
        self.stock = Stock(key, chain_id, int(node.http("eth_getTransactionCount", [self.account.address, "latest"]), 16))
        self.vectors = json.loads((ROOT / "guest" / "mldsa" / "vectors" / "mldsa.json").read_text())
        probe = load_module(ROOT / "node" / "tests" / "probe.py", "probe")
        self.probe = probe
        self.input14, self.gas14 = valid_14_input(self.vectors)
        self.per_call14 = None

    def probe_raw(self, spec: dict) -> str:
        addr = spec["addr"]
        if "valid" in spec:
            data = bytes.fromhex(known_answer(self.vectors, hex(addr), spec["valid"])["input"])
        else:
            data = bytes(6000)       # a call to an address that is not served (a plain account) or with an input that is nothing
        return self.stock.raw(PROBE, self.probe.calldata(addr, 10_000_000, data), gas=3_000_000)

    def calibrate14(self) -> int:
        """The gas one more iteration of the caller costs, by the node's own estimate (the slope between two loop counts)."""
        if self.per_call14 is None:
            def estimate(n: int) -> int:
                return int(self.node.http("eth_estimateGas", [{"from": self.account.address, "to": CALLER14, "data": "0x" + n.to_bytes(32, "big").hex()}, "latest"]), 16)
            lo, hi = estimate(2), estimate(12)
            self.per_call14 = (hi - lo) // 10
        return self.per_call14

    def call14_raws(self, spec: dict) -> list[str]:
        if not spec.get("fill"):
            return [self.stock.raw(CALLER14, spec["n"].to_bytes(32, "big"), gas=2_000_000)]
        per = self.calibrate14()
        return [self.stock.raw(CALLER14, n.to_bytes(32, "big"), gas=gas) for n, gas in call14_plan(self.corpus["gasLimit"], per)]

    def resolve(self, b: dict) -> list[dict]:
        """The block's transactions with their bytes: the corpus's own as they are and the stock ones signed now, in the order they were listed."""
        out = []
        for x in b["txs"]:
            if "stock" not in x:
                out.append(x)
                continue
            kind = x["stock"]
            if kind == "transfer":
                raws = [self.stock.raw("0x000000000000000000000000000000000000dEaD", gas=21_000, value=1)]
            elif kind == "probe":
                raws = [self.probe_raw(x)]
            elif kind == "call14":
                raws = self.call14_raws(x)
            elif kind == "callzero":
                raws = [self.stock.raw(CALLER_0B[x["addr"]], x["n"].to_bytes(32, "big"), gas=2_000_000)]
            else:
                raise AssertionError(kind)
            out.extend({"raw": r, "hash": hash_of(r), "included": True, "label": f"{kind}", "succeeds": True} for r in raws)
        return out


def compare_inclusion(txs: list[dict], payload: dict, ordered: bool) -> list[str]:
    """What the node did with the offered transactions: the problems (empty: it put exactly the ones that were to be included in the block, and none other; with `ordered`, in the
    order offered, which the builder's own list call keeps and the pool's payload builder does not). A frame transaction's hash is the EIP's, which keccak of its bytes is not, so
    the transactions are matched by their bytes."""
    want = [x["raw"].lower() for x in txs if x["included"]]
    got = [r.lower() for r in payload["transactions"]]
    problems = []
    if (got != want) if ordered else (sorted(got) != sorted(want)):
        missing = [x.get("label", "?") for x in txs if x["included"] and x["raw"].lower() not in got]
        extra = [x.get("label", "?") for x in txs if not x["included"] and x["raw"].lower() in got]
        problems.append(f"the block holds {len(got)} transactions, {len(want)} were to be included; left out: {missing[:8]}; included but refused cases: {extra[:8]}")
    return problems


def run_plan(args) -> int:
    out = Path(args.out)
    state = Path(args.state)
    corpus = load_corpus(Path(args.corpus))
    node = Node(state)
    run = Run(node, state, corpus, out)
    blocks = plan(corpus, args.load, args.cut)
    cut_ctx = None
    if args.cut:
        cut_ctx = {"genesis": Path(args.genesis).resolve(), "elf": Path(args.elf).resolve(), "emu": args.emu or str(Path(os.environ.get("ZISK_DIR", Path.home() / ".zisk")) / "bin" / "ziskemu"),
                   "cut_budgets": pc.Budgets(timeout=args.cut_timeout), "cut_seconds": args.cut_seconds}
    only = set(args.only.split(",")) if args.only else None
    problems_total = 0
    for seq, b in enumerate(blocks):
        if only and b["class"] not in only:
            continue
        txs = run.resolve(b)
        raws = [x["raw"] for x in txs]
        errors: list[str] = []
        cut = None
        if b["class"].startswith("cut"):
            payload, cut = cut_live(run, b, txs, cut_ctx, out, args.cut_control)
            txs = [x for x in txs if x["raw"].lower() in {r.lower() for r in payload["transactions"]}]   # what the cut kept is what was to be included
            run.stock.nonce = int(node.http("eth_getTransactionCount", [run.account.address, "latest"]), 16)   # the ones it left out were never sent
        elif b["mode"] == "pool":
            payload, errors = node.build_pool(raws, b["time"])
        else:
            payload = node.build_list(raws, b["time"])
        problems = compare_inclusion(txs, payload, b["mode"] == "list")
        number = int(payload["blockNumber"], 16)
        gas_used = int(payload["gasUsed"], 16)
        meta = {"id": b["id"], "class": b["class"], "phase": b["phase"], "mode": b["mode"], "seq": seq, "number": number, "time": b["time"], "txCount": len(payload["transactions"]),
                "offered": len(raws), "gasUsed": gas_used, "gasLimit": int(payload["gasLimit"], 16), "baseFee": int(payload["baseFeePerGas"], 16), "poolErrors": errors[:5],
                "inclusionProblems": problems, "refused": [x["label"] for x in txs if not x["included"]], "cut": cut}
        node.export(number, out / "blocks" / f"{seq:04d}-{b['id']}", meta)
        problems_total += len(problems)
        print(f"{b['id']}: block {number}, {meta['txCount']} of {len(raws)} transactions, gas {gas_used:,} of {meta['gasLimit']:,}" + (f"  PROBLEMS {problems}" if problems else ""), flush=True)
    return 1 if problems_total else 0


# ---- the check ----

def sh(cmd: list[str], **kw) -> subprocess.CompletedProcess:
    return subprocess.run(cmd, capture_output=True, text=True, **kw)


def compare(header: dict, native: dict | None, zisk: dict) -> list[str]:
    """Why the engines do not agree with the node's block (empty: they all do). `header` is the node's block header (eth_getBlockByNumber), `native` the JSON line of
    the guest's native run, `zisk` `{"hash": the hash the emulator committed or None, "verdict": the pre-check's verdict}`."""
    why = []
    want_hash = header["hash"].lower()
    if native is None:
        why.append("the native run gave no answer")
    else:
        if not native.get("accepted"):
            why.append(f"the guest refuses the block natively: {native.get('error', '?')[:200]}")
        else:
            if native.get("hash", "").lower() != want_hash or native.get("validatedHash", "").lower() != want_hash:
                why.append("the native run's block hash is not the node's")
            if native.get("stateRoot", "").lower() != header["stateRoot"].lower():
                why.append("state root")
            if native.get("receiptsRoot", "").lower() != header["receiptsRoot"].lower():
                why.append("receipts root")
            if native.get("gasUsed") != int(header["gasUsed"], 16):
                why.append("gas used")
    if zisk.get("verdict") == pc.GUEST:
        why.append("the guest fails in the emulator")
    elif zisk.get("hash") is None:
        why.append(f"the emulator committed no block hash (verdict {zisk.get('verdict')})")
    elif zisk["hash"].lower().removeprefix("0x") != want_hash.removeprefix("0x"):
        why.append("the emulator committed another block hash than the node's")
    return why


def committed_hash(out_file: Path) -> str | None:
    """The block hash the guest commits: a 256-byte output that starts with the byte string of the hash (0x20, then 32 bytes)."""
    if not out_file.is_file():
        return None
    data = out_file.read_bytes()
    if len(data) != 256 or data[0] != 0x20:
        return None
    return "0x" + data[1:33].hex()


def check_one(d: Path, ctx: dict) -> dict:
    meta = json.loads((d / "meta.json").read_text())
    header = json.loads((d / "header.json").read_text())
    rec = {"id": meta["id"], "class": meta["class"], "phase": meta.get("phase"), "number": meta["number"], "txCount": meta["txCount"], "gasUsed": int(header["gasUsed"], 16),
           "gasLimit": int(header["gasLimit"], 16), "baseFee": int(header.get("baseFeePerGas") or "0x0", 16), "hash": header["hash"], "stateRoot": header["stateRoot"], "receiptsRoot": header["receiptsRoot"], "dir": d.name}
    made = sh([str(ROOT / "prover" / "make-input.sh"), str(d / "block.rlp"), str(d / "witness.json"), str(ctx["genesis"]), str(d / "input.bin"), str(d / "slices")])
    if made.returncode != 0:
        rec.update(agree=False, why=[f"the input tool failed: {made.stderr.strip()[-300:]}"], verdict="input_tool")
        return rec
    rec["inputBytes"] = (d / "input.bin").stat().st_size
    native_run = sh([ctx["native"], str(d / "slices.public"), str(d / "slices.witness")])
    native = None
    for line in reversed(native_run.stdout.strip().splitlines()):
        try:
            native = json.loads(line)
            break
        except json.JSONDecodeError:
            continue
    rec["native"] = native
    out_file = d / "zisk.out"
    out_file.unlink(missing_ok=True)
    emu = pc.Emulator(f"{ctx['emu']} -o {out_file}", str(ctx["elf"]))
    try:
        v = pc.evaluate(emu, ctx["run_budgets"], d / "input.bin", d / "witness.json")
    except pc.PrecheckFailed as e:
        rec.update(agree=False, why=[f"the emulator failed: {e}"], verdict="emulator_failed")
        return rec
    rec.update(steps=v.steps, cost=v.cost, predictedSeconds=None if v.predicted is None else round(v.predicted, 1), emuSeconds=None if v.seconds is None else round(v.seconds, 1),
               codes=v.codes, codeBytes=v.code_bytes, runVerdict=v.verdict, verdict=production_verdict(v, ctx["budgets"]))
    if v.cost and rec["gasUsed"]:
        rec["unitsPerGas"] = round(v.cost / rec["gasUsed"], 1)
    why = compare(header, native, {"hash": committed_hash(out_file), "verdict": v.verdict})
    rec.update(agree=not why, why=why)
    return rec


def production_verdict(v: "pc.Verdict", budgets: "pc.Budgets") -> str:
    """The verdict the producer's pre-check (its default budgets) gives for the numbers the emulator measured: the run is made to its end whatever they are, so that the engines can
    be compared, and this is what the pre-check would have done with the block. The pre-check kills the emulator at its timeout (`budgets.timeout`, 40 s) and the block is then over the
    budget whatever it costs, so the wall time of the run is checked first (it depends on the machine: the record names it)."""
    if v.verdict not in (pc.OK, pc.COST, pc.STEPS):
        return v.verdict
    if v.seconds is not None and v.seconds > budgets.timeout:
        return pc.TIME
    if v.steps is not None and v.steps > budgets.max_steps:
        return pc.STEPS
    if v.predicted is not None and v.predicted > budgets.budget_seconds:
        return pc.COST
    return pc.OK


def fee_change(gas_used: int, gas_limit: int) -> float:
    """The change of the base fee after a block, as a fraction (EIP-1559 with the elasticity of 2 and the denominator of 8: the target is half the limit): a block under the target
    lowers the fee, one over it raises it, a full one by an eighth."""
    target = gas_limit // 2
    return (gas_used - target) / target / 8


def with_fee_effect(records: list[dict]) -> None:
    """Adds to each record the base fee the next block (the next of the run) had, so that the report shows what the block did to the fee: `feeAfter`, the change in per cent."""
    ordered = sorted((r for r in records if r.get("baseFee")), key=lambda r: r["number"])
    for a, b in zip(ordered, ordered[1:]):
        if b["number"] == a["number"] + 1:
            a["feeAfter"] = round((b["baseFee"] / a["baseFee"] - 1) * 100, 2)


def build_native(ctx_args) -> str:
    guest = ROOT / "guest" / "bin" / "guests" / "stateless-validator-reth"
    env = {**os.environ, "LIBCRUX_DISABLE_SIMD128": "1", "LIBCRUX_DISABLE_SIMD256": "1"}
    done = subprocess.run(["cargo", "build", "--release", "--locked", "-p", "guest-reth", "--example", "native_run"], cwd=guest, env=env, capture_output=True, text=True)
    if done.returncode != 0:
        sys.exit(f"the native run of the guest did not build:\n{done.stderr[-2000:]}")
    target = json.loads(subprocess.run(["cargo", "metadata", "--locked", "--format-version", "1", "--no-deps"], cwd=guest, capture_output=True, text=True, check=True).stdout)["target_directory"]
    return str(Path(target) / "release" / "examples" / "native_run")


def table(rows: list[list]) -> str:
    out = ["| " + " | ".join(str(c) for c in rows[0]) + " |", "|" + "|".join("---" for _ in rows[0]) + "|"]
    out += ["| " + " | ".join(str(c) for c in r) + " |" for r in rows[1:]]
    return "\n".join(out)


def report(records: list[dict], budgets: pc.Budgets) -> str:
    with_fee_effect(records)
    classes: dict[str, list[dict]] = {}
    for r in records:
        classes.setdefault(r["class"], []).append(r)
    rows = [["class", "blocks", "agree", "txs/block (min-max)", "gas fill (min)", "cost per block, G (min / mean / max)", "units per gas (max)", "predicted s (max)", "emulator s (max)", "pre-check verdicts",
             "steps M (max)", "gas vs target (mean)", "base fee after the block (mean)"]]
    for cls, rs in classes.items():
        costs = [r["cost"] for r in rs if r.get("cost")]
        verdicts: dict[str, int] = {}
        for r in rs:
            verdicts[r.get("verdict", "?")] = verdicts.get(r.get("verdict", "?"), 0) + 1
        fills = [r["gasUsed"] / r["gasLimit"] for r in rs]
        vs_target = [r["gasUsed"] / (r["gasLimit"] // 2) for r in rs]
        fees = [r["feeAfter"] for r in rs if "feeAfter" in r]
        rows.append([cls, len(rs), sum(1 for r in rs if r["agree"]), f"{min(r['txCount'] for r in rs)}-{max(r['txCount'] for r in rs)}", f"{min(fills):.1%}",
                     f"{min(costs) / 1e9:.2f} / {sum(costs) / len(costs) / 1e9:.2f} / {max(costs) / 1e9:.2f}" if costs else "-",
                     max((r.get("unitsPerGas", 0) for r in rs), default=0) or "-", max((r.get("predictedSeconds") or 0 for r in rs), default=0) or "-",
                     max((r.get("emuSeconds") or 0 for r in rs), default=0) or "-",
                     ", ".join(f"{k} {v}" for k, v in sorted(verdicts.items())), f"{max((r.get('steps') or 0 for r in rs), default=0) / 1e6:.0f}" if any(r.get("steps") for r in rs) else "-",
                     f"{sum(vs_target) / len(vs_target):.2f}", f"{sum(fees) / len(fees):+.2f}%" if fees else "-"])
    budget_cost = (budgets.budget_seconds - budgets.cost_intercept) * budgets.cost_per_second
    limit = records[0]["gasLimit"]
    slow = [r for r in records if (r.get("emuSeconds") or 0) > budgets.timeout]
    text = [f"# Differential and load run\n", f"Blocks checked: {len(records)}; the engines agree with the node on {sum(1 for r in records if r['agree'])}.\n",
            f"The pre-check's model: predicted proof time = cost / {budgets.cost_per_second:,.0f} + {budgets.cost_intercept:g} s; the budget is {budgets.budget_seconds:g} s, which is a cost of {budget_cost / 1e9:.2f} G "
            f"and at most {budgets.max_steps / 1e6:.0f} M emulator steps. At a gas limit of {limit / 1e6:.0f} M that is {budget_cost / limit:.0f} units of cost for each gas: "
            f"a block that costs more per gas than that cannot be proven in the budget when it is full. The pre-check also kills the emulator at {budgets.timeout:g} s: "
            f"{len(slow)} of the {len(records)} blocks ran longer than that on this machine (the verdict column counts them as `time`).\n",
            "Gas vs target is the gas used over the target of the block (half its limit); the base fee after the block is the change of the next block's base fee from this block's, the mean "
            "over the class: a cut block lowers the base fee only when it holds less than the target (half the limit). At 60 M the ML-DSA cuts stay over the target and the fee keeps rising; "
            "the 0x14 cut is under the target and the fee falls.\n", table(rows), ""]
    disagree = [r for r in records if not r["agree"]]
    if disagree:
        text.append(f"## Blocks where the engines do not agree with the node: {len(disagree)}\n")
        text += [f"- {r['id']} (block {r['number']}): {r['why']}" for r in disagree]
    return "\n".join(text) + "\n"


def copy_blocks(src: Path, dest: Path) -> None:
    """The exported blocks of another run, copied (never linked) into this one's own folder: the check writes each block's input beside it, and two checks under different chain configs
    must not write the same file."""
    shutil.rmtree(dest, ignore_errors=True)
    shutil.copytree(src, dest, symlinks=False)


def check(args) -> int:
    out = Path(args.out)
    if args.blocks_from:
        copy_blocks(Path(args.blocks_from), out / "blocks")
    dirs = sorted(p for p in (out / "blocks").iterdir() if (p / "meta.json").is_file())
    ctx = {"genesis": Path(args.genesis).resolve(), "elf": Path(args.elf).resolve(), "emu": args.emu or str(Path(os.environ.get("ZISK_DIR", Path.home() / ".zisk")) / "bin" / "ziskemu"),
           "native": args.native or build_native(args), "budgets": pc.Budgets(),
           "run_budgets": pc.Budgets(max_steps=args.max_steps, timeout=args.timeout)}
    records = []
    disagreed = None
    with (out / "results.jsonl").open("w") as f:
        for d in dirs:
            rec = check_one(d, ctx)
            records.append(rec)
            f.write(json.dumps(rec) + "\n")
            f.flush()
            print(f"{rec['id']}: {'agree' if rec['agree'] else 'DISAGREE'} verdict {rec.get('verdict')} cost {rec.get('cost')} steps {rec.get('steps')}", flush=True)
            if not rec["agree"] and args.stop_on_disagree:
                disagreed = rec
                break
    (out / "REPORT.md").write_text(report(records, ctx["budgets"]))      # also adds each record's effect on the base fee
    (out / "results.jsonl").write_text("".join(json.dumps(r) + "\n" for r in records))
    pack_prove(out, records, args.elf)
    if disagreed:
        print(f"STOPPED: the engines do not agree with the node on {disagreed['id']} (block {disagreed['number']}): {disagreed['why']}", file=sys.stderr)
        return 3
    return 0


def pack_prove(out: Path, records: list[dict], elf: str) -> None:
    """The inputs of the checked blocks, in order, for prove.sh, with each block's hash and the ELF's: what the GPU run proves."""
    folder = out / "prove"
    folder.mkdir(exist_ok=True)
    elf_sha = hashlib.sha256(Path(elf).read_bytes()).hexdigest() if Path(elf).is_file() else ""
    lines = []
    for r in records:
        src = out / "blocks" / r["dir"] / "input.bin"
        if not src.is_file():
            continue
        dst = folder / f"{r['dir']}.bin"
        if dst.exists() or dst.is_symlink():
            dst.unlink()
        shutil.copyfile(src, dst)      # a copy: a later check of the same blocks under another chain config rewrites the block's own input
        lines.append(f"{dst.name}\t{r['number']}\t{r['hash']}\t{r['class']}")
    (folder / "index.tsv").write_text("\n".join(lines) + "\n")
    (folder / "ELF.sha256").write_text(elf_sha + "\n")


# ---- the pre-check's cut, live ----

def lowered(budgets: "pc.Budgets", predicted: float) -> "pc.Budgets":
    """Budgets 40 per cent under what a block was predicted to need (the control that shows a cut when no block of the run is over the real budget)."""
    seconds = budgets.cost_intercept + 0.6 * (predicted - budgets.cost_intercept)
    return pc.Budgets(max_steps=budgets.max_steps, timeout=budgets.timeout, max_input_bytes=budgets.max_input_bytes, max_codes=budgets.max_codes, max_code_bytes=budgets.max_code_bytes,
                      budget_seconds=seconds, cost_per_second=budgets.cost_per_second, cost_intercept=budgets.cost_intercept)


def cut_live(run: "Run", b: dict, txs: list[dict], ctx: dict, out: Path, control: bool) -> tuple[dict, dict]:
    """The producer's pre-check on a candidate block, with its own functions (builder/precheck.py): the block is built on the node (the builder's own list call), run in the
    emulator, and, over the budget, cut back to the longest prefix that fits by `precheck.select`: each try is a block of exactly those transactions at the same time, made the
    node's tip, with its input made and run, and taken back. What is kept is the block that is the node's tip at the end, and the chain goes on from it. Returns that block's
    payload and the record of the cut."""
    node = run.node
    parent = node.head()["hash"]
    items = [{"hash": x["hash"], "from": x.get("sender", run.account.address).lower(), "raw": x["raw"]} for x in txs]
    emu = pc.Emulator(ctx["emu"], str(ctx["elf"]))
    state = {"budgets": ctx["cut_budgets"], "hashes": None, "payload": None}
    trial = out / "trial"
    trials: list[dict] = []

    def tip_is(sub: list[dict]) -> dict:
        hashes = [i["hash"] for i in sub]
        if state["hashes"] != hashes:
            if state["hashes"] is not None:
                node.rewind(parent)
            state["payload"] = node.build_list([i["raw"] for i in sub], b["time"])
            state["hashes"] = hashes
        return state["payload"]

    def check(sub: list[dict]) -> "pc.Verdict":
        payload = tip_is(sub)
        if len(payload["transactions"]) != len(sub):
            v = pc.Verdict(pc.UNBUILDABLE, detail=f"the node built {len(payload['transactions'])} of {len(sub)}")
        else:
            def make_input():
                node.export(int(payload["blockNumber"], 16), trial, {})
                made = sh([str(ROOT / "prover" / "make-input.sh"), str(trial / "block.rlp"), str(trial / "witness.json"), str(ctx["genesis"]), str(trial / "input.bin")])
                if made.returncode == 1:
                    raise pc.InputToolFailed(made.stderr[-200:])
                if made.returncode != 0:
                    raise RuntimeError(f"the input tool could not work: {made.stderr[-300:]}")
                return trial / "input.bin", trial / "witness.json"
            v = pc.check_block(emu, state["budgets"], make_input)
        trials.append({"txs": len(sub), "verdict": v.verdict, "cost": v.cost, "steps": v.steps, "predictedSeconds": None if v.predicted is None else round(v.predicted, 1)})
        return v

    first = check(items)
    record = {"offered": len(items), "firstVerdict": first.verdict, "firstCost": first.cost, "firstPredictedSeconds": trials[0]["predictedSeconds"], "control": False}
    if first.ok and control and first.predicted is not None:
        state["budgets"] = lowered(state["budgets"], first.predicted)
        record["control"] = True
        trials.clear()
    if first.ok and not record["control"]:
        record.update(kept=len(items), waiting=0, convicted=0, checks=1, cut=False, budgetSeconds=state["budgets"].budget_seconds, trials=trials)
        return state["payload"], record
    sel = pc.select(items, check, 64, dependents=lambda c, later: [t for t in later if t["from"] == c["from"]], max_seconds=ctx["cut_seconds"])
    payload = tip_is(sel.kept)
    final = check(sel.kept) if sel.kept else pc.Verdict(pc.OK)
    record.update(kept=len(sel.kept), waiting=len(sel.waiting), convicted=len(sel.convicted), convictedReasons=[v.verdict for _, v in sel.convicted], checks=sel.checks, exhausted=sel.exhausted,
                  cut=True, budgetSeconds=state["budgets"].budget_seconds, keptVerdict=final.verdict, keptCost=final.cost, keptPredictedSeconds=None if final.predicted is None else round(final.predicted, 1),
                  trials=trials)
    shutil.rmtree(trial, ignore_errors=True)
    return payload, record


def fetch_real(args) -> int:
    """Blocks of a node that holds them, over its HTTP port: the raw block, its execution witness and its header, read-only. The node must be a scratch node on a copy of a data
    folder; this refuses an address that is not the machine's own."""
    import urllib.parse
    import urllib.request
    host = urllib.parse.urlparse(args.rpc).hostname
    if host not in ("127.0.0.1", "localhost", "::1"):
        sys.exit("fetch reads from a scratch node on this machine (127.0.0.1); it will not read from another address")

    def rpc(method: str, params: list):
        body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).encode()
        with urllib.request.urlopen(urllib.request.Request(args.rpc, body, {"content-type": "application/json"}), timeout=600) as r:
            reply = json.load(r)
        if "error" in reply:
            sys.exit(f"{method} failed: {reply['error']}")
        return reply["result"]

    out = Path(args.out)
    for n in range(args.start, args.end + 1):
        h = hex(n)
        dest = out / "blocks" / f"{n:09d}-real"
        dest.mkdir(parents=True, exist_ok=True)
        header = rpc("eth_getBlockByNumber", [h, False])
        (dest / "header.json").write_text(json.dumps(header))
        (dest / "block.rlp").write_text(rpc("debug_getRawBlock", [h]))
        (dest / "witness.json").write_text(json.dumps(rpc("debug_executionWitness", [h])))
        (dest / "meta.json").write_text(json.dumps({"id": f"real-{n}", "class": "real", "phase": args.phase, "number": n, "txCount": len(header["transactions"]), "time": int(header["timestamp"], 16)}))
        print(f"block {n}: {len(header['transactions'])} transactions", flush=True)
    return 0


def real_genesis(args) -> int:
    """The two chain configs a real block runs under: the chain's own (before the first frame rule set) and the same with a rule set that has started (from it). The second also
    brings the ML-DSA-87 level (the first rule set needs it) from the same time."""
    g = json.loads(Path(args.genesis).read_text())
    prices = prices_of(Path(args.prices) if args.prices else None)
    out = Path(args.out)
    for name, frames in (("real-before-t", False), ("real-from-t", True)):
        v = json.loads(json.dumps(g))
        v["config"].pop("ostiaFrames", None)       # before the first rule set, whatever the genesis says
        if frames:
            mldsa = v["config"].get("ostiaMlDsa")
            assert mldsa and "time" in mldsa, "the chain's config has no ostiaMlDsa: the first rule set needs it"
            t = args.frames_time
            assert t >= mldsa["time"], "the rule set may not start before ostiaMlDsa.time"
            release = release_of(prices)
            if release is None:
                # The rule set needs ML-DSA-87 from its time or before: a level the chain does not have yet starts at the rule set's time (no block of the run calls 0x14).
                mldsa["time87"] = min(mldsa.get("time87", t), t)
                mldsa.setdefault("base87", prices["base87"])
            else:
                # The release's shape: the copy's own prices stay as the first entry (the file's verifier gas is for the prices from the release, not for these), the list has the release's
                # prices at the rule set's time, and ML-DSA-87 starts at that time too (the reader's rule). A copied block from that time that calls 0x12, 0x13 or 0x14 is priced by the
                # release, so it does not match the chain's header (README).
                assert t > mldsa["time"], "a price list starts after ostiaMlDsa.time"
                assert "prices" not in mldsa, "the chain's config has a price list already"
                mldsa["time87"] = t
                mldsa.setdefault("base87", prices["base87"])
                mldsa["prices"] = [{"time": t, **release}]
            v["config"]["ostiaFrames"] = [{"rev": 1, "time": t, "mldsa65Gas": prices["mldsa65Gas"], "mldsa87Gas": prices["mldsa87Gas"]}]
        (out / name).mkdir(parents=True, exist_ok=True)
        (out / name / "genesis.json").write_text(json.dumps(v, indent=2))
        print(f"wrote {out / name / 'genesis.json'}")
    return 0


def pins_text(text: str, image: str, gas_limit: int) -> str:
    """PINS with the node image under test and the run's block gas cap: the node is started by launch.sh, which gives reth --builder.gaslimit and --rpc.gascap of GAS_CAP. A line the file
    does not have is an error."""
    assert isinstance(gas_limit, int) and gas_limit > 0, "the gas limit is a positive number"
    lines = text.splitlines()
    for key, value in (("RETH_IMAGE", image), ("GAS_CAP", str(gas_limit))):
        hits = [i for i, line in enumerate(lines) if line.startswith(key + "=")]
        assert len(hits) == 1, f"PINS must have exactly one {key}= line"
        lines[hits[0]] = f"{key}={value}"
    return "\n".join(lines) + "\n"


def pins_cmd(args) -> int:
    sys.stdout.write(pins_text(Path(args.pins).read_text(), args.image, args.gas_limit))
    return 0


def scratch_state(copy: Path, out: Path) -> Path:
    """The state folder of the scratch node that reads a copy of a chain's data: launch.sh looks for genesis.json, jwt.hex and reth-data in it. Only the copy's genesis and its reth-data
    are used; the jwt.hex is generated here, so that the scratch node never holds the live chain's Engine secret. Returns the folder."""
    import secrets
    genesis, data = copy / "genesis.json", copy / "reth-data"
    if not genesis.is_file() or not data.is_dir():
        sys.exit(f"{copy} is not a copy of a state folder: it needs genesis.json and reth-data")
    folder = out / "reth"
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir(parents=True)
    shutil.copyfile(genesis, folder / "genesis.json")
    (folder / "reth-data").symlink_to(data.resolve())
    fd = os.open(folder / "jwt.hex", os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(fd, "w") as f:
        f.write(secrets.token_hex(32) + "\n")
    return folder


def scratch_cmd(args) -> int:
    folder = scratch_state(Path(args.state), Path(args.out))
    print(f"scratch state folder {folder}: the copy's genesis.json and reth-data, and a new jwt.hex")
    return 0


def config_cmd(args) -> int:
    print(json.dumps(config_fields({"mldsa": args.mldsa, "mldsa87": args.mldsa87, "frames": args.frames}, prices_of(Path(args.prices) if args.prices else None))))
    return 0


def genesis_cmd(args) -> int:
    from eth_account import Account
    import secrets
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    corpus = load_corpus(Path(args.corpus))
    prices = prices_of(Path(args.prices) if args.prices else None)
    key_file = out / "funding.key"
    if not key_file.exists():
        fd = os.open(key_file, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(fd, "w") as f:
            f.write(secrets.token_hex(32))
    account = Account.from_key("0x" + key_file.read_text().strip())
    probe = load_module(ROOT / "node" / "tests" / "probe.py", "probe")
    vectors = json.loads((ROOT / "guest" / "mldsa" / "vectors" / "mldsa.json").read_text())
    input14, _ = valid_14_input(vectors)
    extra = {
        **zero_message_callers(vectors),
        account.address.lower().removeprefix("0x"): {"balance": hex(BALANCE)},
        PROBE.removeprefix("0x"): {"balance": "0x0", "nonce": "0x1", "code": "0x" + probe.code().hex()},
        CALLER14.removeprefix("0x"): {"balance": "0x0", "nonce": "0x1", "code": "0x" + call14_loop(input14).hex()},
    }
    base = json.loads((ROOT / "network" / "genesis.json").read_text())
    g = make_genesis(base, corpus, extra, prices, frames=not args.no_frames)
    (out / "genesis.json").write_text(json.dumps(g, indent=2))
    (out / "config.json").write_text(json.dumps(g["config"], indent=2))
    # The genesis the node is first started on: the same accounts under the repository's own chain config. network/make-state.sh refuses any other config; the two Ostia fields are
    # put into the node's copy of the genesis before its first block, as the chain test does (a field of the config is not part of the genesis block).
    (out / "launch-genesis.json").write_text(json.dumps({**g, "config": base["config"]}, indent=2))
    print(f"funded {account.address}; the probe is at {PROBE}, the 0x14 caller at {CALLER14}; {len(corpus['alloc'])} accounts of the corpus")
    return 0


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    g = sub.add_parser("genesis")
    g.add_argument("out")
    g.add_argument("--corpus", required=True)
    g.add_argument("--prices")
    g.add_argument("--no-frames", action="store_true")
    r = sub.add_parser("run")
    r.add_argument("--state", required=True)
    r.add_argument("--corpus", required=True)
    r.add_argument("--out", required=True)
    r.add_argument("--load", type=int, default=25, help="blocks of direct calls to 0x14")
    r.add_argument("--only")
    r.add_argument("--cut", action="store_true", help="end the run with the pre-check's blocks (needs --genesis and --elf)")
    r.add_argument("--cut-control", action="store_true", help="when a candidate is within the real budget, cut it under a lowered one (a control that shows the cut)")
    r.add_argument("--cut-timeout", type=float, default=pc.DEFAULT_TIMEOUT, help="the emulator's timeout in a cut's tries (the producer's own, %g s)" % pc.DEFAULT_TIMEOUT)
    r.add_argument("--cut-seconds", type=float, default=pc.DEFAULT_CUT_SECONDS, help="the most time a cut may search (the producer's own, %g s)" % pc.DEFAULT_CUT_SECONDS)
    r.add_argument("--genesis")
    r.add_argument("--elf")
    r.add_argument("--emu")
    cf = sub.add_parser("config")
    cf.add_argument("--prices")
    cf.add_argument("--mldsa", type=int, required=True)
    cf.add_argument("--mldsa87", type=int, required=True)
    cf.add_argument("--frames", type=int, required=True)
    pn = sub.add_parser("pins")
    pn.add_argument("pins")
    pn.add_argument("--image", required=True)
    pn.add_argument("--gas-limit", type=int, required=True)
    sc = sub.add_parser("scratch")
    sc.add_argument("--state", required=True)
    sc.add_argument("--out", required=True)
    f = sub.add_parser("fetch")
    f.add_argument("--rpc", required=True)
    f.add_argument("--from", dest="start", type=int, required=True)
    f.add_argument("--to", dest="end", type=int, required=True)
    f.add_argument("--out", required=True)
    f.add_argument("--phase", default="real")
    rg = sub.add_parser("real-genesis")
    rg.add_argument("--genesis", required=True)
    rg.add_argument("--out", required=True)
    rg.add_argument("--prices")
    rg.add_argument("--frames-time", type=int, required=True)
    c = sub.add_parser("check")
    c.add_argument("--out", required=True)
    c.add_argument("--genesis", required=True)
    c.add_argument("--elf", required=True)
    c.add_argument("--emu")
    c.add_argument("--native")
    c.add_argument("--blocks-from", help="copy the exported blocks of this run's folder into OUT/blocks first (the real-block run checks the same blocks under two chain configs, each in its own folder)")
    c.add_argument("--max-steps", type=int, default=10**12, help="the emulator's step cap for the run (the producer's own is %d: the verdict under it is computed from the measured steps)" % pc.DEFAULT_MAX_STEPS)
    c.add_argument("--timeout", type=float, default=3600.0, help="the most wall time of one emulator run, in seconds")
    c.add_argument("--stop-on-disagree", action="store_true", default=True)
    a = ap.parse_args(argv)
    return {"genesis": genesis_cmd, "run": run_plan, "check": check, "fetch": fetch_real, "real-genesis": real_genesis, "pins": pins_cmd, "scratch": scratch_cmd, "config": config_cmd}[a.cmd](a)


if __name__ == "__main__":
    sys.exit(main())
