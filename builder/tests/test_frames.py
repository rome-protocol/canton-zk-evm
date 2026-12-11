"""Type 0x06 (frame) transactions in the builder: the sender is the transaction's own field, never recovered from a signature (a frame transaction has none),
and a pending frame transaction that the pool shows with no `gas` or `from` of its own is still chosen, priced and attributed to its sender.
The reader follows the frame crate's `decode` rule for rule and error for error (its vector file is replayed here); it does not apply the static rules or
the profile, which only makes it more permissive than the node. Run: python3 -m unittest discover -s builder/tests"""
import json, sys, unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent))
import builder as b
import frames
import test_builder as tb
from fakes import HEAD_HASH, raw_of, tx

VECTORS = HERE.parent.parent / "guest" / "frames" / "vectors"
CORE = json.loads((VECTORS / "frames.json").read_text())
EIP = json.loads((VECTORS / "eip8141-transaction-hash-vectors.json").read_text())
ALICE, BOB = "0x" + "a1" * 20, "0x" + "b2" * 20
SENDER = "0x" + "11" * 20


def raw_bytes(h: str) -> bytes:
    return bytes.fromhex(h[2:])


def by_name(section: str, name: str) -> dict:
    return next(v for v in CORE[section] if v["name"] == name)


class FrameReader(unittest.TestCase):
    def test_refuses_what_the_core_crate_refuses_with_the_same_reason_and_reads_what_it_reads(self):
        self.assertGreaterEqual(len(CORE["decode"]), 45)
        for v in CORE["decode"]:
            try:
                frames.decode(raw_bytes(v["tx"]))
                got = None
            except frames.FrameTxError as e:
                got = e.code
            self.assertEqual((v["name"], got), (v["name"], v["error"]))

    def test_reads_the_sender_from_the_field_for_every_vector(self):
        for v in [*CORE["hash"], *({"name": e["name"], "tx": e["rawTransaction"]} for e in EIP)]:
            self.assertEqual((v["name"], frames.sender_of(raw_bytes(v["tx"]))), (v["name"], SENDER))

    def test_works_out_the_same_gas_as_the_core_crate_for_every_transaction_whose_static_rules_pass(self):
        with_anchors = [v for v in CORE["static"] if "anchors" in v["expect"]]
        self.assertGreaterEqual(len(with_anchors), 18)
        for v in with_anchors:
            tx = frames.decode(raw_bytes(v["tx"]))
            a = frames.anchors(tx.sender, tx.frames)
            self.assertEqual((v["name"], a.intrinsic, a.floor, a.standard, a.max_gas),
                             (v["name"], v["expect"]["anchors"]["intrinsic"], v["expect"]["anchors"]["floor"], v["expect"]["anchors"]["standard"], v["expect"]["anchors"]["maxGas"]))

    def test_does_not_apply_the_static_rules(self):
        self.assertEqual(frames.decode(raw_bytes(by_name("static", "c5-frames-0")["tx"])).frames, [])
        self.assertTrue(any(f.state_limit > 0 for f in frames.decode(raw_bytes(by_name("static", "c13-state-limit-1-in-default")["tx"])).frames))

    def test_a_transaction_of_another_type_is_not_one(self):
        with self.assertRaises(frames.FrameTxError) as e:
            frames.decode(bytes.fromhex("02c0"))
        self.assertEqual(e.exception.code, "WrongType")
        self.assertIsNone(frames.sender_if_frame("0x02c0"))
        self.assertIsNone(frames.sender_if_frame("0x"))


def json_frame_tx(sender=SENDER, nonce=0, mpf="0x1", max_fee="0x2540be400", frame_gas="0x10000", **extra) -> dict:
    """A pending frame transaction as the pool shows it, with the node's frame fields (mode and flags are numbers, the gas limits quantities) but no gas: no input, no per-gas fee; the max fee is a total."""
    return {"type": "0x6", "hash": "0x" + "c1" * 32, "chainId": "0x1", "nonce": hex(nonce), "from": sender, "maxPriorityFeePerGas": mpf, "maxFee": max_fee,
            "frames": [{"mode": 1, "flags": 3, "target": None, "gasLimit": frame_gas, "stateGasLimit": "0x0", "value": "0x0", "data": "0x"},
                       {"mode": 2, "flags": 0, "target": "0x" + "33" * 20, "gasLimit": "0x5208", "stateGasLimit": "0x0", "value": "0x5", "data": "0x1234"}],
            "blobVersionedHashes": [], **extra}


NODE_BLOCK = json.loads((HERE.parent.parent / "explorer" / "test" / "fixtures" / "frames" / "node-rpc-block.json").read_text())


class NodeJson(unittest.TestCase):
    """The block the node's own serializer gives (node/tests/node_types.rs writes the fixture): the builder reads its frame transaction's frames."""

    def test_reads_the_frames_and_the_anchors_give_the_nodes_gas(self):
        tx, expect = NODE_BLOCK["block"]["transactions"][0], NODE_BLOCK["expect"]
        got = frames.frames_of_json(tx)
        self.assertEqual([(f.mode, f.flags, f.exec_limit, f.state_limit) for f in got], [(f["mode"], f["flags"], f["gasLimit"], f["stateGasLimit"]) for f in expect["frames"]])
        self.assertEqual(sum(f.value for f in got), int(expect["value"]))
        self.assertGreater(int(expect["value"]), 0)
        self.assertEqual(frames.anchors(tx["from"], got).max_gas, expect["gas"])
        self.assertEqual(b.gas_of({k: v for k, v in tx.items() if k != "gas"}), expect["gas"])
        self.assertEqual(b.gas_of(tx), expect["gas"])
        self.assertEqual(tx["from"], expect["from"])
        pending = NODE_BLOCK["pending"]
        self.assertEqual(b.gas_of(pending), expect["gas"])
        self.assertEqual(b.price(pending), int(pending["maxFee"], 16) // expect["gas"])


class PendingFrameTransactions(unittest.TestCase):
    # 12,000 + 2 * 475 + 6,000 (a value to another account) + 4 tokens of 4 per byte for the 2 data bytes, then the frames' execution limits
    GAS = 12_000 + 950 + 6_000 + 32 + 0x10000 + 0x5208

    def test_gas_is_the_nodes_own_or_the_most_the_frames_may_use(self):
        self.assertEqual(b.gas_of(json_frame_tx()), self.GAS)
        self.assertEqual(b.gas_of({**json_frame_tx(), "gas": "0x1234"}), 0x1234)
        self.assertEqual(b.gas_of({"gas": "0x5208", "from": ALICE}), 21000)

    def test_price_is_the_max_fee_for_each_unit_of_the_gas_it_may_use(self):
        self.assertEqual(b.price(json_frame_tx()), 0x2540be400 // self.GAS)
        self.assertEqual(b.price({"maxFeePerGas": "0x9"}), 9)
        self.assertEqual(b.price({"gasPrice": "0x7"}), 7)
        self.assertEqual(b.price({}), 0)

    def test_a_pool_shown_with_no_gas_is_chosen_from_in_price_order_and_a_transaction_over_the_budget_ends_its_senders_turn(self):
        rich = json_frame_tx(max_fee=hex(1_000 * self.GAS))
        poor = json_frame_tx(sender=BOB, max_fee=hex(2 * self.GAS))
        other = {"hash": "0x" + "d2" * 32, "from": ALICE, "nonce": "0x0", "gas": "0x5208", "maxFeePerGas": hex(100)}
        picked = b.choose_txs({SENDER: {"0": rich}, BOB: {"0": poor}, ALICE: {"0": other}}, budget=10**9, exclude=set())
        self.assertEqual([t["hash"] for t in picked], [rich["hash"], other["hash"], poor["hash"]])
        self.assertEqual(b.choose_txs({SENDER: {"0": rich}, ALICE: {"0": other}}, budget=self.GAS - 1, exclude=set()), [other])

    def test_the_sender_is_the_one_in_the_transaction_bytes_whatever_the_pool_says(self):
        raw = EIP[0]["rawTransaction"]
        self.assertEqual(b.with_frame_sender({"from": BOB, "hash": "0x01"}, raw)["from"], SENDER)
        self.assertEqual(b.with_frame_sender({"hash": "0x01"}, raw)["from"], SENDER)
        # another type, or no raw: the pool's `from` as it is
        self.assertEqual(b.with_frame_sender({"from": BOB}, "0x02" + "ab" * 40), {"from": BOB})
        self.assertEqual(b.with_frame_sender({"from": BOB}, None), {"from": BOB})
        # a frame transaction that cannot be read says so, naming the code
        with self.assertRaises(b.BuilderError) as e:
            b.with_frame_sender({"from": BOB}, raw[:-4])
        self.assertIn("Rlp(Truncated)", str(e.exception))


class BuildWithFrameTransactions(tb.Case):
    """A block built through the fake reth with a pending type 0x06 transaction whose JSON `from` is not its sender field and that has no gas of its own."""
    RAW = EIP[0]["rawTransaction"]   # its sender field is SENDER (0x1111...)

    def frame(self) -> dict:
        return {**json_frame_tx(sender=BOB), "_raw": self.RAW, "_used": 21000}   # the pool says BOB; the bytes say SENDER

    def build(self, s, known=None, exclude=()):
        """build_and_import, as the producer calls it; returns (payload, the (transaction, raw) pairs in the block)."""
        with b.connect(s.cfg.ws_url, max_size=None) as ws:
            reth = b.Reth(s.cfg, ws)
            chain = b.Ledger(s.cfg).head()
            head = "0x" + chain["headHash"]
            reth.forkchoice(head, head, head)
            return b.build_and_import(s.cfg, reth, chain, head, set(exclude), known=known)

    def test_offers_a_pool_transaction_with_no_gas_and_a_json_from_that_is_not_its_field_as_its_field_says(self):
        frame = self.frame()
        rich = tx(ALICE, 0, price=10**12)
        s = self.setup({ALICE: [rich], BOB: [frame]})
        payload, pairs = self.build(s)
        self.assertEqual([raw for _, raw in pairs], [raw_of(rich), self.RAW])
        self.assertEqual([t["from"] for t, _ in pairs], [ALICE, SENDER])   # the field, not the pool's BOB
        self.assertEqual(s.builds()[0], [raw_of(rich), self.RAW])

    def test_a_frame_transaction_left_out_for_the_size_of_the_block_stops_the_sender_the_field_names_and_not_the_one_the_pool_names(self):
        frame = self.frame()
        first, behind = tx(ALICE, 0, price=10**12), tx(SENDER, 1, price=1)
        later_bob = tx(BOB, 1, price=1)
        s = self.setup({ALICE: [first], BOB: [frame, later_bob], SENDER: [behind]})
        size = (len(raw_of(first)) - 2) // 2 + (len(self.RAW) - 2) // 2
        s.cfg = b.dataclasses.replace(s.cfg, max_block_tx_bytes=size - 1)   # the frame transaction does not fit after the first
        payload, pairs = self.build(s)
        # SENDER (the field) is stopped: its later transaction is not offered; BOB (the pool's word) is not: its later transaction is.
        self.assertEqual(s.builds()[0], [raw_of(first), raw_of(later_bob)])
        self.assertNotIn(raw_of(behind), s.builds()[0])
        self.assertEqual([t["hash"] for t, _ in pairs], [first["hash"], later_bob["hash"]])

    def test_a_known_transaction_is_kept_and_excluded_by_the_sender_the_field_names(self):
        frame = self.frame()
        behind = tx(SENDER, 1, price=1)
        alice = tx(ALICE, 0)
        s = self.setup({ALICE: [alice]})
        s.reth.mined[behind["hash"]] = behind   # known to reth: the raw bytes are in hand, in the pool or not
        s.reth.mined[frame["hash"]] = frame
        # the frame transaction is excluded: its sender (the field) has its turn ended, and the one behind it is not taken
        payload, pairs = self.build(s, known=[(frame, self.RAW), (behind, raw_of(behind))], exclude={frame["hash"]})
        self.assertEqual(s.builds()[0], [raw_of(alice)])
        # not excluded: it is a candidate as the sender's own, under the sender's name
        s2 = self.setup({ALICE: [tx(ALICE, 0)]})
        s2.reth.mined[frame["hash"]] = frame
        payload, pairs = self.build(s2, known=[(frame, self.RAW)])
        self.assertIn(self.RAW, s2.builds()[0])
        self.assertEqual([t["from"] for t, raw in pairs if raw == self.RAW], [SENDER])


if __name__ == "__main__":
    unittest.main()
