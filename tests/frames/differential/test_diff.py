# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
"""The parts of diff.py that need no node: the 0x14 caller on a tiny EVM, the plan, the comparison of the engines, the verdicts, the genesis and the report."""
import json
import os
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, os.path.dirname(__file__))
import diff  # noqa: E402

pc = diff.pc
ROOT = diff.ROOT


def run_evm(code: bytes, calldata: bytes, call):
    """A tiny EVM for the opcodes of the 0x14 caller. `call(addr, input)` answers success. Returns ("stop" | "revert", the calls made)."""
    stack: list[int] = []
    mem = bytearray(64 * 1024)
    pc_ = 0
    calls = []
    jumpdests = {i for i, b in enumerate(code) if b == 0x5B}   # the caller's push data never holds 0x5b as an instruction we jump to; checked below
    steps = 0
    while True:
        steps += 1
        assert steps < 100_000, "runs away"
        op = code[pc_]
        pc_ += 1
        if op == 0x5F:
            stack.append(0)
        elif op in (0x60, 0x61):
            n = op - 0x5F
            stack.append(int.from_bytes(code[pc_:pc_ + n], "big"))
            pc_ += n
        elif op == 0x35:
            off = stack.pop()
            stack.append(int.from_bytes(calldata[off:off + 32].ljust(32, b"\0"), "big"))
        elif op == 0x5B:
            pass
        elif op == 0x80:
            stack.append(stack[-1])
        elif op == 0x90:
            stack[-1], stack[-2] = stack[-2], stack[-1]
        elif op == 0x15:
            stack.append(int(stack.pop() == 0))
        elif op == 0x03:
            a, b = stack.pop(), stack.pop()
            stack.append((a - b) % 2**256)
        elif op == 0x57:
            dest, cond = stack.pop(), stack.pop()
            if cond:
                assert dest in jumpdests and code[dest] == 0x5B, f"jump to {dest}, not a JUMPDEST"
                pc_ = dest
        elif op == 0x56:
            dest = stack.pop()
            assert code[dest] == 0x5B, f"jump to {dest}, not a JUMPDEST"
            pc_ = dest
        elif op == 0x39:
            dest, off, size = stack.pop(), stack.pop(), stack.pop()
            mem[dest:dest + size] = code[off:off + size].ljust(size, b"\0")
        elif op == 0x5A:
            stack.append(10**9)
        elif op == 0xFA:
            gas, addr, aoff, asize, roff, rsize = (stack.pop() for _ in range(6))
            calls.append((addr, bytes(mem[aoff:aoff + asize])))
            stack.append(int(call(addr, bytes(mem[aoff:aoff + asize]))))
        elif op == 0x00:
            return "stop", calls
        elif op == 0xFD:
            return "revert", calls
        else:
            raise AssertionError(f"opcode {op:#x} at {pc_ - 1}")


class Call14Test(unittest.TestCase):
    INPUT = bytes(range(256)) * 28 + b"\x07" * 83   # 7,251 bytes

    def test_the_input_is_the_vectors_full_length(self):
        vectors = json.loads((ROOT / "guest" / "mldsa" / "vectors" / "mldsa.json").read_text())
        data, gas = diff.valid_14_input(vectors)
        self.assertEqual(len(data), 7251)
        self.assertGreater(gas, 100_000)
        for addr, size in diff.FULL_INPUT.items():
            self.assertEqual(len(bytes.fromhex(diff.known_answer(vectors, addr, True)["input"])), size)
            self.assertTrue(diff.known_answer(vectors, addr, False)["output"].endswith("0"))

    def test_n_calls_to_0x14_each_with_the_whole_input(self):
        code = diff.call14_loop(self.INPUT)
        for n in (0, 1, 5):
            how, calls = run_evm(code, n.to_bytes(32, "big"), lambda a, d: True)
            self.assertEqual(how, "stop")
            self.assertEqual(calls, [(0x14, self.INPUT)] * n)

    def test_a_failed_call_reverts(self):
        how, calls = run_evm(diff.call14_loop(self.INPUT), (3).to_bytes(32, "big"), lambda a, d: False)
        self.assertEqual(how, "revert")
        self.assertEqual(len(calls), 1)

    def test_the_code_is_small_and_the_input_follows_it(self):
        code = diff.call14_loop(self.INPUT)
        self.assertTrue(code.endswith(self.INPUT))
        self.assertLess(len(code), 24_576)      # EIP-170
        self.assertLess(len(code) - len(self.INPUT), 64)

    def test_a_full_block_of_calls_is_as_many_transactions_as_the_cap_needs(self):
        per, base = 113_000, 27_000
        for limit, txs in ((30_000_000, 2), (60_000_000, 4)):
            plan = diff.call14_plan(limit, per, base)
            self.assertEqual(len(plan), txs, limit)
            used = 0
            for n, gas in plan:
                needs = base + n * per
                self.assertLessEqual(gas, diff.TX_GAS_CAP, "no transaction takes more than the cap")
                self.assertGreaterEqual(gas, needs, "its limit covers the calls")
                self.assertLessEqual(gas, limit - used - 1_000, "and fits what the block has left")
                used += needs
            self.assertLessEqual(used, int(limit * 0.995))
            self.assertGreater(used, int(limit * 0.98), "the block is full")
        # The last transaction's limit, the gas it needs and a margin, is over the cap when the calls fill the cap: it is cut to it.
        self.assertTrue(all(gas <= diff.TX_GAS_CAP for _, gas in diff.call14_plan(60_000_000, 113_000, 27_000)))

    def test_how_many_calls_fit(self):
        self.assertEqual(diff.calls_for(16_000_000, 113_000, 27_000), 141)
        self.assertEqual(diff.calls_for(1_000, 113_000, 27_000), 0)


class ZeroMessageCallerTest(unittest.TestCase):
    """The callers of 0x12, 0x13 and 0x14 that the price measurement uses: the valid vector at a message of 0 bytes, called n times."""
    VECTORS = json.loads((ROOT / "guest" / "mldsa" / "vectors" / "mldsa.json").read_text())
    SIZES = {"0x12": 3732, "0x13": 5261, "0x14": 7219}

    def test_the_input_is_the_valid_vector_of_the_address_at_a_message_of_0_bytes(self):
        for addr, size in self.SIZES.items():
            data = diff.zero_message_input(self.VECTORS, addr)
            self.assertEqual(len(data), size, addr)
            self.assertEqual(len(data), diff.FULL_INPUT[addr] - 32, addr)
            self.assertIn(data.hex(), [v["input"] for v in self.VECTORS["vectors"] if v["addr"] == addr and v["output"].endswith("1")])

    def test_the_loop_calls_the_address_it_is_given_with_the_whole_input(self):
        for addr, size in self.SIZES.items():
            data = diff.zero_message_input(self.VECTORS, addr)
            code = diff.call14_loop(data, int(addr, 16))
            for n in (0, 1, 10):
                how, calls = run_evm(code, n.to_bytes(32, "big"), lambda a, d: True)
                self.assertEqual(how, "stop")
                self.assertEqual(calls, [(int(addr, 16), data)] * n)
            self.assertTrue(code.endswith(data))

    def test_the_caller_of_0x14_is_the_one_of_before(self):
        data = bytes(range(256)) * 28
        self.assertEqual(diff.call14_loop(data), diff.call14_loop(data, 0x14))

    def test_the_genesis_has_the_three_callers_beside_the_one_of_before(self):
        import argparse
        with tempfile.TemporaryDirectory() as d:
            corpus = Path(d) / "corpus"
            fake_corpus(corpus)
            out = Path(d) / "chain"
            diff.genesis_cmd(argparse.Namespace(out=str(out), corpus=str(corpus), prices=None, no_frames=False))
            alloc = json.loads((out / "genesis.json").read_text())["alloc"]
        self.assertEqual(len(set(diff.CALLER_0B.values())), 3)
        self.assertNotIn(diff.CALLER14, diff.CALLER_0B.values())
        for addr, caller in diff.CALLER_0B.items():
            data = diff.zero_message_input(self.VECTORS, hex(addr))
            code = bytes.fromhex(alloc[caller.removeprefix("0x")]["code"].removeprefix("0x"))
            self.assertEqual(code, diff.call14_loop(data, addr))
        self.assertEqual(set(diff.CALLER_0B), {0x12, 0x13, 0x14})
        self.assertIn(diff.CALLER14.removeprefix("0x"), alloc)

    def test_a_stock_transaction_calls_the_caller_of_the_address_n_times(self):
        import rlp
        run = diff.Run.__new__(diff.Run)
        key = "0x" + "11" * 32
        run.stock = diff.Stock(key, 770101, 0)
        for addr, caller in diff.CALLER_0B.items():
            for n in (0, 10):
                (tx,) = run.resolve({"txs": [{"stock": "callzero", "addr": addr, "n": n}]})
                raw = bytes.fromhex(tx["raw"].removeprefix("0x"))
                fields = rlp.decode(raw[1:])            # a type 2 transaction: [chain id, nonce, tip, fee cap, gas, to, value, data, ...]
                self.assertEqual(fields[5].hex(), caller.removeprefix("0x").lower())
                self.assertEqual(int.from_bytes(fields[7], "big"), n)
        self.assertEqual(run.stock.nonce, 6)


def fake_corpus(directory: Path, gas_limit: int = 60_000_000, times: dict | None = None) -> dict:
    """A corpus of the shape the Rust test writes, with the blocks the plan reads and a few transactions each."""
    (directory / "blocks").mkdir(parents=True)
    ids = [("ci-01-first-send", "ci"), ("ci-02-self-paid", "ci"), ("ci-07-refused-cases", "ci"), ("gen-000", "gen"), ("load65-000", "load65"), ("load65-001", "load65"),
           ("load87-000", "load87"), ("mixed-000", "mixed"), ("cut65-000", "cut65"), ("cut87-000", "cut87"), ("cutmixed-000", "cutmixed"), ("after-cut-000", "after")]
    entries = []
    for id_, cls in ids:
        txs = [{"label": f"{id_}-{i}", "raw": f"0x06{i:02x}{len(id_):02x}", "hash": f"0x{i:064x}", "sender": f"0x{i:040x}", "included": True, "succeeds": True} for i in range(3)]
        if id_ == "ci-07-refused-cases":
            txs[2]["included"] = False
        (directory / "blocks" / f"{id_}.json").write_text(json.dumps({"id": id_, "txs": txs}))
        entries.append({"id": id_, "class": cls, "mode": "list" if id_ == "ci-07-refused-cases" else "pool", "txs": 3, "file": f"blocks/{id_}.json"})
    corpus = {"chainId": 770101, "gasLimit": gas_limit, "times": times or {"mldsa": 1000, "mldsa87": 2000, "frames": 3000}, "alloc": {"aa" * 20: {"balance": "0x1"}}, "blocks": entries}
    (directory / "corpus.json").write_text(json.dumps(corpus))
    return diff.load_corpus(directory)


class PlanTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.corpus = fake_corpus(Path(self.tmp.name))

    def tearDown(self):
        self.tmp.cleanup()

    def test_the_times_rise_and_the_phases_come_in_order(self):
        blocks = diff.plan(self.corpus, 2, True)
        times = [b["time"] for b in blocks]
        self.assertEqual(times, sorted(set(times)))
        phases = [b["phase"] for b in blocks]
        self.assertEqual(phases, sorted(phases, key=["pre", "mldsa", "mldsa87", "preT", "from"].index))
        t = self.corpus["times"]
        self.assertTrue(all(b["time"] < t["mldsa"] for b in blocks if b["phase"] == "pre"))
        self.assertTrue(all(t["mldsa"] <= b["time"] < t["mldsa87"] for b in blocks if b["phase"] == "mldsa"))
        self.assertTrue(all(b["time"] < t["frames"] for b in blocks if b["phase"] in ("mldsa87", "preT")) and all(b["time"] >= t["frames"] for b in blocks if b["phase"] == "from"))

    def test_a_frame_transaction_is_offered_before_its_time_and_left_out_then_sent_at_it(self):
        blocks = {b["id"]: b for b in diff.plan(self.corpus, 0, False)}
        before = blocks["frames-before-t"]
        self.assertEqual(before["mode"], "list")
        self.assertTrue(all(not x["included"] for x in before["txs"]))
        first = blocks["ci-01-first-send"]
        self.assertEqual(first["time"], self.corpus["times"]["frames"])
        # The pool opens when the head is at the rule set's time, so this first block is the builder's own list call.
        self.assertEqual(first["mode"], "list")
        self.assertEqual([x["raw"] for x in before["txs"]], [x["raw"] for x in first["txs"]])

    def test_the_classes_of_the_load_run_and_the_cut(self):
        blocks = diff.plan(self.corpus, 2, True)
        ids = [b["id"] for b in blocks]
        self.assertEqual([i for i in ids if i.startswith("load65")], ["load65-000", "load65-001"])
        self.assertEqual(sum(1 for b in blocks if b["class"] == "call14"), 2)
        # The cut blocks come last, in the builder's own call, and a block that shows the chain goes on follows each of them.
        self.assertEqual([b["id"] for b in blocks[-8:]], ["cut65-000", "after-cut65-000", "cut87-000", "after-cut87-000", "cutmixed-000", "after-cut-000", "cut14-000", "after-cut14"])
        self.assertTrue(all(b["mode"] == "list" for b in blocks if b["class"].startswith("cut")))
        without = diff.plan(self.corpus, 2, False)
        self.assertFalse(any(b["class"].startswith("cut") or b["class"] == "after" for b in without))

    def test_the_older_types_ride_in_the_generated_blocks(self):
        blocks = {b["id"]: b for b in diff.plan(self.corpus, 0, False)}
        self.assertEqual(sum(1 for x in blocks["gen-000"]["txs"] if "stock" in x), 2)
        self.assertTrue(any(x.get("stock") == "call14" for x in blocks["ci-02-self-paid"]["txs"]))


class PriceBlocksTest(unittest.TestCase):
    """The blocks that measure the prices in a real block: two blocks of each precompile (n = 0 and 10 calls) and the corpus's four sends with 1 and 11 proof frames."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.corpus = fake_corpus(Path(self.tmp.name), times=RELEASE_TIMES)
        entries = []
        for level in ("65", "87"):
            for n in (0, 10):
                id_ = f"pf{level}-n{n}"
                txs = [{"label": id_, "raw": "0x06ab", "hash": "0x" + "00" * 32, "sender": "0x" + "00" * 20, "included": True, "succeeds": True}]
                (Path(self.corpus["_dir"]) / "blocks" / f"{id_}.json").write_text(json.dumps({"id": id_, "txs": txs}))
                entries.append({"id": id_, "class": "pf", "mode": "list", "txs": 1, "file": f"blocks/{id_}.json"})
        raw = json.loads((Path(self.corpus["_dir"]) / "corpus.json").read_text())
        raw["blocks"][3:3] = entries            # after the ci blocks, as the corpus writes them
        (Path(self.corpus["_dir"]) / "corpus.json").write_text(json.dumps(raw))
        self.blocks = diff.plan(diff.load_corpus(Path(self.corpus["_dir"])), 2, True)
        self.by_id = {b["id"]: b for b in self.blocks}

    def tearDown(self):
        self.tmp.cleanup()

    def test_each_precompile_has_a_block_of_0_calls_and_a_block_of_10_calls(self):
        for addr in (0x12, 0x13, 0x14):
            for n in (0, 10):
                b = self.by_id[f"price-{addr:x}-n{n}"]
                self.assertEqual(b["class"], "price")
                self.assertEqual(b["mode"], "pool")
                self.assertEqual(b["txs"], [{"stock": "callzero", "addr": addr, "n": n}])
        self.assertEqual(sum(1 for b in self.blocks if b["class"] == "price"), 6)

    def test_each_level_has_a_send_with_one_proof_frame_and_a_send_with_eleven_in_the_builders_list_call(self):
        ids = [b["id"] for b in self.blocks if b["class"] == "pf"]
        self.assertEqual(ids, ["pf65-n0", "pf65-n10", "pf87-n0", "pf87-n10"])
        self.assertTrue(all(self.by_id[i]["mode"] == "list" for i in ids))

    def test_the_measurement_blocks_come_after_the_ci_blocks_from_the_rule_sets_time_with_times_rising(self):
        last_ci = max(i for i, b in enumerate(self.blocks) if b["class"] == "ci")
        mine = [i for i, b in enumerate(self.blocks) if b["class"] in ("price", "pf")]
        self.assertEqual(len(mine), 10)
        self.assertTrue(all(i > 0 for i in mine))
        self.assertTrue(all(self.blocks[i]["time"] >= RELEASE_TIMES["frames"] for i in mine))
        times = [b["time"] for b in self.blocks]
        self.assertEqual(times, sorted(set(times)))
        self.assertGreater(min(i for i in mine if self.blocks[i]["class"] == "price"), last_ci)


class CompareTest(unittest.TestCase):
    H = "0x" + "ab" * 32
    HEADER = {"hash": H, "stateRoot": "0x" + "11" * 32, "receiptsRoot": "0x" + "22" * 32, "gasUsed": hex(1234)}
    NATIVE = {"accepted": True, "hash": H, "validatedHash": H, "stateRoot": "0x" + "11" * 32, "receiptsRoot": "0x" + "22" * 32, "gasUsed": 1234}

    def test_all_agree(self):
        self.assertEqual(diff.compare(self.HEADER, self.NATIVE, {"hash": self.H, "verdict": "ok"}), [])

    def test_each_difference_is_named(self):
        for field, value, name in (("stateRoot", "0x" + "33" * 32, "state root"), ("receiptsRoot", "0x" + "33" * 32, "receipts root"), ("gasUsed", 1235, "gas used")):
            why = diff.compare(self.HEADER, {**self.NATIVE, field: value}, {"hash": self.H, "verdict": "ok"})
            self.assertEqual(why, [name])
        self.assertTrue(diff.compare(self.HEADER, {**self.NATIVE, "accepted": False, "error": "x"}, {"hash": self.H, "verdict": "ok"}))
        self.assertTrue(diff.compare(self.HEADER, None, {"hash": self.H, "verdict": "ok"}))

    def test_the_emulator_must_commit_the_nodes_hash(self):
        self.assertEqual(diff.compare(self.HEADER, self.NATIVE, {"hash": "0x" + "cd" * 32, "verdict": "ok"}), ["the emulator committed another block hash than the node's"])
        self.assertTrue(diff.compare(self.HEADER, self.NATIVE, {"hash": None, "verdict": "ok"}))
        self.assertEqual(diff.compare(self.HEADER, self.NATIVE, {"hash": None, "verdict": pc.GUEST}), ["the guest fails in the emulator"])

    def test_the_committed_hash_is_a_256_byte_output_that_starts_with_the_byte_string(self):
        with tempfile.TemporaryDirectory() as d:
            f = Path(d) / "out"
            f.write_bytes(bytes([0x20]) + bytes.fromhex("ab" * 32) + bytes(223))
            self.assertEqual(diff.committed_hash(f), self.H)
            f.write_bytes(bytes([0x21]) + bytes(255))
            self.assertIsNone(diff.committed_hash(f))
            f.write_bytes(b"short")
            self.assertIsNone(diff.committed_hash(f))
            self.assertIsNone(diff.committed_hash(Path(d) / "none"))


class VerdictTest(unittest.TestCase):
    def test_the_production_verdict_is_the_pre_checks_on_the_measured_numbers(self):
        b = pc.Budgets()
        # 28.8 G of cost is the budget: 120 s less the intercept of 15 s at 274,725,275 units a second.
        edge = int((b.budget_seconds - b.cost_intercept) * b.cost_per_second)
        under = pc.Verdict(pc.COST, steps=10, cost=edge - 1_000_000, predicted=b.predicted_seconds(edge - 1_000_000))
        over = pc.Verdict(pc.COST, steps=10, cost=edge + 1_000_000, predicted=b.predicted_seconds(edge + 1_000_000))
        steps = pc.Verdict(pc.OK, steps=b.max_steps + 1, cost=1, predicted=15.0)
        self.assertAlmostEqual(edge / 1e9, 28.846, places=2)
        self.assertEqual(diff.production_verdict(under, b), pc.OK)
        self.assertEqual(diff.production_verdict(over, b), pc.COST)
        self.assertEqual(diff.production_verdict(steps, b), pc.STEPS)
        self.assertEqual(diff.production_verdict(pc.Verdict(pc.GUEST), b), pc.GUEST)

    def test_a_run_over_the_emulators_timeout_is_a_time_verdict_whatever_it_costs(self):
        b = pc.Budgets()
        self.assertEqual(b.timeout, 40.0)
        cheap = dict(steps=10, cost=1_000_000_000, predicted=b.predicted_seconds(1_000_000_000))
        self.assertEqual(diff.production_verdict(pc.Verdict(pc.OK, seconds=39.9, **cheap), b), pc.OK)
        self.assertEqual(diff.production_verdict(pc.Verdict(pc.OK, seconds=40.1, **cheap), b), pc.TIME)
        # The time is the pre-check's first verdict: a block over the cost budget that also ran long was never measured by the pre-check.
        over = dict(steps=10, cost=40_000_000_000, predicted=b.predicted_seconds(40_000_000_000))
        self.assertEqual(diff.production_verdict(pc.Verdict(pc.COST, seconds=60.0, **over), b), pc.TIME)
        self.assertEqual(diff.production_verdict(pc.Verdict(pc.COST, seconds=30.0, **over), b), pc.COST)
        self.assertEqual(diff.production_verdict(pc.Verdict(pc.OK, **cheap), b), pc.OK)      # no wall time recorded

    def test_lowered_budgets_cut_a_block_the_real_ones_keep(self):
        b = pc.Budgets()
        predicted = b.predicted_seconds(10_000_000_000)
        low = diff.lowered(b, predicted)
        self.assertLess(low.budget_seconds, predicted)
        self.assertGreater(low.budget_seconds, b.cost_intercept)
        self.assertEqual(low.cost_per_second, b.cost_per_second)

    def test_the_select_of_the_producer_cuts_to_the_longest_prefix_that_fits(self):
        # Each transaction costs 3 G, the budget fits 9: a block of 12 transactions is cut to 9, and the rest wait.
        b = pc.Budgets()
        items = [{"hash": str(i), "from": f"s{i}"} for i in range(12)]

        def check(sub):
            cost = 3_000_000_000 * len(sub)
            p = b.predicted_seconds(cost * 1)
            return pc.Verdict(pc.OK if p <= b.budget_seconds else pc.COST, cost=cost, predicted=p)
        sel = pc.select(items, check, 64, dependents=lambda c, later: [t for t in later if t["from"] == c["from"]])
        # 9 x 3 G = 27 G is 113 s, 10 x 3 G is 124 s: nine fit.
        self.assertEqual(len(sel.kept), 9)
        self.assertEqual(len(sel.waiting), 3)
        self.assertEqual(sel.convicted, [])

    def test_the_prefix_found_is_the_largest_that_fits(self):
        items = list(range(40))
        k, bad = pc.longest_prefix(len(items), lambda n: pc.Verdict(pc.OK if n <= 17 else pc.COST))
        self.assertEqual(k, 17)
        self.assertEqual(bad.verdict, pc.COST)


class GenesisTest(unittest.TestCase):
    def test_the_config_follows_the_prices(self):
        prices = diff.prices_of(None)
        times = {"mldsa": 1000, "mldsa87": 2000, "frames": 3000}
        c = diff.config_fields(times, prices)
        self.assertEqual(c["ostiaMlDsa"], {"time": 1000, "base44": 39168, "base65": 65720, "perWord": 42, "time87": 2000, "base87": 112000})
        self.assertEqual(c["ostiaFrames"], [{"rev": 1, "time": 3000, "mldsa65Gas": 66200, "mldsa87Gas": 112600}])
        self.assertNotIn("ostiaFrames", diff.config_fields(times, prices, frames=False))
        moved = dict(prices, mldsa65Gas=70_000, base65=70_000)
        self.assertEqual(diff.config_fields(times, moved)["ostiaFrames"][0]["mldsa65Gas"], 70_000)

    def test_the_prices_file_is_the_live_settings(self):
        fixture = json.loads((ROOT / "node" / "tests" / "frame-send.json").read_text())
        p = diff.prices_of(None)
        self.assertEqual((p["mldsa65Gas"], p["mldsa87Gas"]), (fixture["rule"]["mldsa65Gas"], fixture["rule"]["mldsa87Gas"]))
        chain_py = (ROOT / "node" / "tests" / "chain.py").read_text()
        self.assertIn('{"base44": %d, "base65": %d, "perWord": %d}' % (p["base44"], p["base65"], p["perWord"]), chain_py)
        self.assertIn("BASE87 = %d" % p["base87"], chain_py)

    def test_a_genesis_takes_the_corpus_and_refuses_a_collision_or_another_chain(self):
        base = json.loads((ROOT / "network" / "genesis.json").read_text())
        corpus = {"chainId": 770101, "gasLimit": 30_000_000, "times": {"mldsa": 1000, "mldsa87": 2000, "frames": 3000}, "alloc": {"e5" + "00" * 19: {"balance": "0x1"}}}
        g = diff.make_genesis(base, corpus, {"ff" * 20: {"balance": "0x2"}}, diff.prices_of(None))
        self.assertIn("ostiaFrames", g["config"])
        self.assertEqual(g["gasLimit"], hex(30_000_000))
        self.assertEqual(len(g["alloc"]), len(base["alloc"]) + 2)
        self.assertNotIn("ostiaMlDsa", base["config"])      # the base is not changed
        with self.assertRaises(AssertionError):
            diff.make_genesis(base, dict(corpus, chainId=1), {}, diff.prices_of(None))
        clash = next(iter(base["alloc"]))
        with self.assertRaises(AssertionError):
            diff.make_genesis(base, corpus, {clash: {"balance": "0x1"}}, diff.prices_of(None))


    def test_the_genesis_has_the_corpus_gas_limit_and_the_base_is_not_changed(self):
        base = json.loads((ROOT / "network" / "genesis.json").read_text())
        corpus = {"chainId": 770101, "gasLimit": 60_000_000, "times": {"mldsa": 1000, "mldsa87": 2000, "frames": 3000}, "alloc": {}}
        g = diff.make_genesis(base, corpus, {}, diff.prices_of(None))
        self.assertEqual(int(g["gasLimit"], 16), 60_000_000)
        self.assertEqual(int(base["gasLimit"], 16), 30_000_000)
        with self.assertRaises(AssertionError):
            diff.make_genesis(base, dict(corpus, gasLimit=0), {}, diff.prices_of(None))


RELEASE_PRICES = Path(diff.HERE) / "prices-release.json"
RELEASE_TIMES = {"mldsa": 1000, "mldsa87": 3000, "frames": 3000}


def reader_rules(config: dict) -> list[str]:
    """The rules of the chain config reader of the node and the guest (guest/frames/src/config.rs and schedule.rs) that a written config must keep, worked out here on their own:
    what is wrong with the config (empty: nothing). The node's own tests read the same config with the reader itself (node/tests/frames_corpus.rs)."""
    problems = []
    mldsa, frames = config.get("ostiaMlDsa"), config.get("ostiaFrames")
    prices = mldsa.get("prices", []) if mldsa else []
    if prices and not frames:
        return ["a price list needs a rule set"]
    if not frames:
        return problems
    t = frames[0]["time"]
    if prices:
        if prices[0]["time"] != t:
            problems.append("the list's first time is not rule set 1's time")
        if mldsa.get("time87") != t:
            problems.append("time87 is not rule set 1's time")
    if t < mldsa["time"]:
        problems.append("rule set 1 starts before ostiaMlDsa")
    if t < mldsa["time87"]:
        problems.append("rule set 1 starts before ML-DSA-87")
    # The prices in force while rule set 1 is (it has no next one here): the ones at its start and those of every entry that starts later.
    in_force = [{k: mldsa[k] for k in ("base44", "base65", "perWord", "base87")}]
    for e in prices:
        if e["time"] <= t:
            in_force = [e]
    in_force += [e for e in prices if e["time"] > t]
    for m in in_force:
        # the precompile's gas for one message word, and the keccak of the key (30 + 6 per word): 61 words for the 1,952-byte key, 81 for the 2,592-byte one
        if frames[0]["mldsa65Gas"] < m["base65"] + m["perWord"] + 30 + 6 * 61:
            problems.append("the ML-DSA-65 verifier's gas is below its cost")
        if frames[0]["mldsa87Gas"] < m["base87"] + m["perWord"] + 30 + 6 * 81:
            problems.append("the ML-DSA-87 verifier's gas is below its cost")
    return problems


class ReleaseShapeTest(unittest.TestCase):
    def test_the_release_file_is_the_price_schedules_numbers_and_todays_are_the_first_entry(self):
        p = diff.prices_of(RELEASE_PRICES)
        vectors = json.loads((ROOT / "guest" / "mldsa" / "vectors" / "mldsa-prices.json").read_text())["settings"]
        self.assertEqual(diff.release_of(p), {"base44": vectors["base44"], "base65": vectors["base65"], "base87": vectors["base87"], "perWord": vectors["perWord"]})
        self.assertEqual(diff.release_of(p), {"base44": 23_906, "base65": 37_287, "base87": 56_743, "perWord": 6})
        self.assertEqual((p["mldsa65Gas"], p["mldsa87Gas"]), (37_700, 57_300))
        today = diff.prices_of(None)
        self.assertEqual({k: p[k] for k in diff.PRICE_KEYS}, {k: today[k] for k in diff.PRICE_KEYS})      # the first entry is today's
        self.assertIsNone(diff.release_of(today))

    def test_a_list_that_is_not_one_entry_without_a_time_is_refused(self):
        base = json.loads(RELEASE_PRICES.read_text())
        entry = base["prices"][0]
        for bad in ([], [entry, entry], [{**entry, "time": 5}], [{k: v for k, v in entry.items() if k != "base87"}], [{**entry, "base87": "x"}], entry):
            with tempfile.TemporaryDirectory() as d:
                f = Path(d) / "p.json"
                f.write_text(json.dumps({**base, "prices": bad}))
                with self.assertRaises(AssertionError, msg=str(bad)):
                    diff.prices_of(f)

    def test_the_release_config_has_the_list_and_the_three_times_are_one_number(self):
        c = diff.config_fields(RELEASE_TIMES, diff.prices_of(RELEASE_PRICES))
        self.assertEqual(c["ostiaMlDsa"], {"time": 1000, "base44": 39168, "base65": 65720, "perWord": 42, "time87": 3000, "base87": 112000,
                                           "prices": [{"time": 3000, "base44": 23906, "base65": 37287, "base87": 56743, "perWord": 6}]})
        self.assertEqual(c["ostiaFrames"], [{"rev": 1, "time": 3000, "mldsa65Gas": 37700, "mldsa87Gas": 57300}])
        self.assertEqual({c["ostiaMlDsa"]["prices"][0]["time"], c["ostiaMlDsa"]["time87"], c["ostiaFrames"][0]["time"]}, {3000})
        self.assertEqual(reader_rules(c), [])

    def test_the_release_shape_needs_the_rule_set_and_a_corpus_made_for_it(self):
        p = diff.prices_of(RELEASE_PRICES)
        with self.assertRaises(AssertionError):
            diff.config_fields(RELEASE_TIMES, p, frames=False)
        with self.assertRaises(AssertionError):
            diff.config_fields({"mldsa": 1000, "mldsa87": 2000, "frames": 3000}, p)

    def test_todays_file_still_gives_todays_flat_config(self):
        c = diff.config_fields({"mldsa": 1000, "mldsa87": 2000, "frames": 3000}, diff.prices_of(None))
        self.assertNotIn("prices", c["ostiaMlDsa"])
        self.assertEqual(c["ostiaMlDsa"]["time87"], 2000)
        self.assertEqual(reader_rules(c), [])

    def test_the_written_genesis_keeps_the_rules_of_the_price_schedule(self):
        base = json.loads((ROOT / "network" / "genesis.json").read_text())
        for prices, times in ((diff.prices_of(RELEASE_PRICES), RELEASE_TIMES), (diff.prices_of(None), {"mldsa": 1000, "mldsa87": 2000, "frames": 3000})):
            corpus = {"chainId": 770101, "gasLimit": 60_000_000, "times": times, "alloc": {}}
            g = diff.make_genesis(base, corpus, {}, prices)
            self.assertEqual(reader_rules(g["config"]), [])
            m, f = g["config"]["ostiaMlDsa"], g["config"]["ostiaFrames"][0]
            if "prices" in m:
                self.assertEqual({m["prices"][0]["time"], m["time87"], f["time"]}, {times["frames"]})
            # neither verifier's gas is below its cost at the prices in force from the rule set's time
            in_force = m["prices"][0] if "prices" in m else m
            self.assertGreaterEqual(f["mldsa65Gas"], in_force["base65"] + in_force["perWord"] + 30 + 6 * 61)
            self.assertGreaterEqual(f["mldsa87Gas"], in_force["base87"] + in_force["perWord"] + 30 + 6 * 81)

    def test_the_rules_check_names_what_a_wrong_config_breaks(self):
        good = diff.config_fields(RELEASE_TIMES, diff.prices_of(RELEASE_PRICES))
        later = json.loads(json.dumps(good))
        later["ostiaMlDsa"]["prices"][0]["time"] = 3100
        self.assertIn("the list's first time is not rule set 1's time", reader_rules(later))
        t87 = json.loads(json.dumps(good))
        t87["ostiaMlDsa"]["time87"] = 2000
        self.assertIn("time87 is not rule set 1's time", reader_rules(t87))
        low = json.loads(json.dumps(good))
        low["ostiaFrames"][0]["mldsa65Gas"] = 37_688
        low["ostiaFrames"][0]["mldsa87Gas"] = 57_264
        self.assertEqual(reader_rules(low), ["the ML-DSA-65 verifier's gas is below its cost", "the ML-DSA-87 verifier's gas is below its cost"])
        # a release's verifier gas under today's prices, with no list: below the cost
        flat = diff.config_fields({"mldsa": 1000, "mldsa87": 2000, "frames": 3000}, {**diff.prices_of(None), "mldsa65Gas": 37_700, "mldsa87Gas": 57_300})
        self.assertEqual(len(reader_rules(flat)), 2)
        self.assertEqual(reader_rules({"ostiaMlDsa": good["ostiaMlDsa"]}), ["a price list needs a rule set"])

    def test_the_config_command_prints_the_fields(self):
        import contextlib
        import io
        import argparse
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            diff.config_cmd(argparse.Namespace(prices=str(RELEASE_PRICES), mldsa=1000, mldsa87=3000, frames=3000))
        self.assertEqual(json.loads(out.getvalue()), diff.config_fields(RELEASE_TIMES, diff.prices_of(RELEASE_PRICES)))


class ReleasePlanTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.corpus = fake_corpus(Path(self.tmp.name), times=RELEASE_TIMES)
        self.blocks = diff.plan(self.corpus, 2, True)

    def tearDown(self):
        self.tmp.cleanup()

    @staticmethod
    def probes(block):
        return [(x["addr"], x.get("valid")) for x in block["txs"] if x.get("stock") == "probe"]

    def test_the_times_rise_and_the_blocks_before_t_are_before_it(self):
        times = [b["time"] for b in self.blocks]
        self.assertEqual(times, sorted(set(times)))
        t = RELEASE_TIMES["frames"]
        before = [b for b in self.blocks if b["time"] < t]
        self.assertEqual([b["id"] for b in before], ["stock-pre-1", "stock-pre-2", "mldsa-12-13", "mldsa-before-t", "frames-before-t"])
        self.assertTrue(all(b["time"] >= t for b in self.blocks if b not in before))
        self.assertFalse(any(b["phase"] == "mldsa87" for b in self.blocks), "ML-DSA-87 starts at T: no block between its time and the rule set's")

    def test_0x12_and_0x13_are_called_in_a_block_before_t_and_in_a_block_from_it(self):
        by_id = {b["id"]: b for b in self.blocks}
        for id_ in ("mldsa-before-t", "ci-01-first-send"):
            calls = self.probes(by_id[id_])
            self.assertIn((0x12, True), calls, id_)
            self.assertIn((0x13, True), calls, id_)
        at_t = by_id["ci-01-first-send"]
        self.assertEqual(at_t["time"], RELEASE_TIMES["frames"], "the block at T")
        self.assertEqual(at_t["mode"], "list")

    def test_0x14_is_a_plain_account_until_t_and_answers_from_it(self):
        t = RELEASE_TIMES["frames"]
        by_id = {b["id"]: b for b in self.blocks}
        # the known answers of 0x14, valid and invalid, are in the block at T
        calls = self.probes(by_id["ci-01-first-send"])
        self.assertIn((0x14, True), calls)
        self.assertIn((0x14, False), calls)
        # before T the calls are to a plain account (the chain does not serve 0x14 yet): the plan only checks that it does not answer then
        for b in self.blocks:
            if b["time"] < t and b["class"] != "ci":
                self.assertTrue(all(a != 0x14 or v in (None, True) for a, v in self.probes(b)))
        self.assertTrue(any(a == 0x14 for b in self.blocks if b["time"] < t for a, _ in self.probes(b)))
        # direct calls to 0x14 in the blocks of the load run come from T
        self.assertTrue(all(b["time"] >= t for b in self.blocks if b["class"] == "call14"))

    def test_the_flat_plan_is_the_one_of_before(self):
        with tempfile.TemporaryDirectory() as d:
            flat = diff.plan(fake_corpus(Path(d)), 2, True)
        self.assertEqual([b["id"] for b in flat][:6], ["stock-pre-1", "stock-pre-2", "mldsa-12-13", "mldsa-before-87", "mldsa-at-87", "frames-before-t"])
        self.assertEqual(self.probes(next(b for b in flat if b["id"] == "ci-01-first-send")), [])

    def test_the_vectors_have_a_known_answer_of_each_address_valid_and_invalid(self):
        vectors = json.loads((ROOT / "guest" / "mldsa" / "vectors" / "mldsa.json").read_text())
        for addr in ("0x12", "0x13", "0x14"):
            for valid in (True, False):
                self.assertTrue(diff.known_answer(vectors, addr, valid)["input"])


class PinsTest(unittest.TestCase):
    TEXT = "# a comment\nCHAIN_ID=770101\nGAS_CAP=30000000\nRETH_VERSION=2.11.0\nRETH_IMAGE=old@sha256:abc\nRETH_IMAGE_ID=sha256:def\n"

    def test_the_image_and_the_gas_cap_are_put_in_and_nothing_else_moves(self):
        out = diff.pins_text(self.TEXT, "ostia-node:test", 60_000_000)
        self.assertIn("GAS_CAP=60000000\n", out)
        self.assertIn("RETH_IMAGE=ostia-node:test\n", out)
        self.assertIn("RETH_IMAGE_ID=sha256:def\n", out)      # another key that starts the same is left alone
        self.assertEqual(set(out.splitlines()) ^ set(self.TEXT.splitlines()), {"GAS_CAP=30000000", "GAS_CAP=60000000", "RETH_IMAGE=old@sha256:abc", "RETH_IMAGE=ostia-node:test"})

    def test_a_missing_or_doubled_line_is_an_error(self):
        with self.assertRaises(AssertionError):
            diff.pins_text("RETH_IMAGE=a\n", "b", 1)
        with self.assertRaises(AssertionError):
            diff.pins_text(self.TEXT + "GAS_CAP=1\n", "b", 1)

    def test_the_real_pins_take_it_and_the_nodes_command_has_the_gas_cap_of_the_run(self):
        out = diff.pins_text((ROOT / "PINS").read_text(), "ostia-node:test", 60_000_000)
        self.assertEqual(sum(1 for line in out.splitlines() if line.startswith("GAS_CAP=")), 1)
        self.assertIn("GAS_CAP=60000000", out.splitlines())


class RealGenesisTest(unittest.TestCase):
    def make(self, config, frames_time, prices=None):
        import argparse
        with tempfile.TemporaryDirectory() as d:
            g = Path(d) / "genesis.json"
            g.write_text(json.dumps({"config": config, "alloc": {}}))
            diff.real_genesis(argparse.Namespace(genesis=str(g), out=d, prices=prices, frames_time=frames_time))
            return [json.loads((Path(d) / n / "genesis.json").read_text())["config"] for n in ("real-before-t", "real-from-t")]

    def test_a_chain_with_ostia_mldsa_runs_under_its_own_config_and_under_one_with_the_rule_set_started(self):
        before, after = self.make({"chainId": 1, "ostiaMlDsa": {"time": 100, "base44": 1, "base65": 2, "perWord": 3}}, 150)
        self.assertNotIn("ostiaFrames", before)
        self.assertNotIn("time87", before["ostiaMlDsa"])
        self.assertEqual(after["ostiaFrames"][0]["time"], 150)
        self.assertEqual(after["ostiaMlDsa"]["time87"], 150)       # the level the rule set needs starts with it
        self.assertEqual(after["ostiaMlDsa"]["time"], 100)

    def test_the_before_config_drops_a_rule_set_and_an_earlier_level_stays(self):
        cfg = {"chainId": 1, "ostiaMlDsa": {"time": 100, "base44": 1, "base65": 2, "perWord": 3, "time87": 120, "base87": 9}, "ostiaFrames": [{"rev": 1, "time": 500, "mldsa65Gas": 1, "mldsa87Gas": 2}]}
        before, after = self.make(cfg, 150)
        self.assertNotIn("ostiaFrames", before)
        self.assertEqual(after["ostiaMlDsa"]["time87"], 120)
        self.assertEqual(after["ostiaMlDsa"]["base87"], 9)
        self.assertEqual(after["ostiaFrames"][0]["time"], 150)

    def test_a_rule_set_before_ostia_mldsa_or_a_chain_without_it_is_refused(self):
        with self.assertRaises(AssertionError):
            self.make({"chainId": 1, "ostiaMlDsa": {"time": 100}}, 50)
        with self.assertRaises(AssertionError):
            self.make({"chainId": 1}, 150)

    COPY = {"chainId": 1, "ostiaMlDsa": {"time": 100, "base44": 39_168, "base65": 65_720, "perWord": 42, "time87": 120, "base87": 112_000}}

    def test_a_release_file_gives_the_from_t_config_the_release_shape_and_keeps_the_copys_prices_before_it(self):
        before, after = self.make(self.COPY, 150, str(RELEASE_PRICES))
        self.assertEqual(before, self.COPY)       # the chain's own config is the copy's, whatever the file says
        m = after["ostiaMlDsa"]
        self.assertEqual((m["base44"], m["base65"], m["perWord"], m["base87"], m["time"]), (39_168, 65_720, 42, 112_000, 100))    # the copy's own prices stay the first entry
        self.assertEqual(m["prices"], [{"time": 150, "base44": 23_906, "base65": 37_287, "base87": 56_743, "perWord": 6}])
        self.assertEqual(m["time87"], 150)         # at the rule set's time, as the reader needs
        self.assertEqual(after["ostiaFrames"], [{"rev": 1, "time": 150, "mldsa65Gas": 37_700, "mldsa87Gas": 57_300}])
        self.assertEqual({m["prices"][0]["time"], m["time87"], after["ostiaFrames"][0]["time"]}, {150})
        self.assertEqual(reader_rules(after), [], "the verifier gas is not below the cost at the prices in force, so the reader takes the config")

    def test_the_same_chain_under_todays_file_is_as_it_was(self):
        before, after = self.make(self.COPY, 150)
        self.assertNotIn("prices", after["ostiaMlDsa"])
        self.assertEqual(after["ostiaMlDsa"]["time87"], 120)
        self.assertEqual(after["ostiaFrames"][0]["mldsa65Gas"], 66_200)
        self.assertEqual(reader_rules(after), [])

    def test_the_release_shape_without_a_rule_set_after_the_chains_start_or_over_a_list_is_refused(self):
        with self.assertRaises(AssertionError):
            self.make(self.COPY, 100, str(RELEASE_PRICES))      # the list starts after ostiaMlDsa's own time
        with self.assertRaises(AssertionError):
            self.make({**self.COPY, "ostiaMlDsa": {**self.COPY["ostiaMlDsa"], "prices": [{"time": 130, "base44": 1, "base65": 1, "base87": 1, "perWord": 1}]}}, 150, str(RELEASE_PRICES))

    def test_fetch_reads_only_from_this_machine(self):
        import argparse
        with self.assertRaises(SystemExit) as e:
            diff.fetch_real(argparse.Namespace(rpc="http://203.0.113.9:8545", start=1, end=2, out="x", phase="real"))
        self.assertIn("this machine", str(e.exception))


class InclusionTest(unittest.TestCase):
    def txs(self):
        return [{"raw": "0xAA", "included": True, "label": "a"}, {"raw": "0xbb", "included": False, "label": "b"}, {"raw": "0xcc", "included": True, "label": "c"}]

    def test_the_block_holds_exactly_the_included_ones(self):
        self.assertEqual(diff.compare_inclusion(self.txs(), {"transactions": ["0xaa", "0xcc"]}, True), [])
        self.assertEqual(diff.compare_inclusion(self.txs(), {"transactions": ["0xcc", "0xaa"]}, False), [])

    def test_order_matters_only_for_the_builders_list_call(self):
        self.assertTrue(diff.compare_inclusion(self.txs(), {"transactions": ["0xcc", "0xaa"]}, True))

    def test_a_refused_case_in_the_block_and_a_missing_one_are_named(self):
        problems = diff.compare_inclusion(self.txs(), {"transactions": ["0xaa", "0xbb"]}, True)
        self.assertEqual(len(problems), 1)
        self.assertIn("'c'", problems[0])
        self.assertIn("'b'", problems[0])


class ReportTest(unittest.TestCase):
    def test_the_report_counts_agreement_and_names_a_disagreement(self):
        rec = lambda i, cls, agree, cost: {"id": f"{cls}-{i}", "class": cls, "number": i, "agree": agree, "why": [] if agree else ["state root"], "txCount": 100, "gasUsed": 29_900_000,
                                              "gasLimit": 30_000_000, "cost": cost, "steps": cost // 4, "predictedSeconds": 40.0, "unitsPerGas": 300.0, "verdict": "ok"}
        text = diff.report([rec(1, "load65", True, 12_000_000_000), rec(2, "load65", True, 14_000_000_000), rec(3, "load87", False, 16_000_000_000)], pc.Budgets())
        self.assertIn("the engines agree with the node on 2", text)
        self.assertIn("load87-3 (block 3)", text)
        self.assertIn("28.85 G", text)
        self.assertIn("962 units of cost for each gas", text)
        self.assertIn("12.00 / 13.00 / 14.00", text)


class FeeTest(unittest.TestCase):
    def test_the_fee_moves_by_an_eighth_of_the_distance_from_the_target(self):
        self.assertAlmostEqual(diff.fee_change(60_000_000, 60_000_000), 0.125)
        self.assertAlmostEqual(diff.fee_change(30_000_000, 60_000_000), 0.0)
        self.assertAlmostEqual(diff.fee_change(0, 60_000_000), -0.125)
        # A 0x14 block cut to fit holds about 21 M of a 60 M limit: under the target of 30 M, so the fee falls by 3.75 per cent.
        self.assertAlmostEqual(diff.fee_change(21_000_000, 60_000_000), -0.0375)

    def test_a_blocks_effect_is_the_next_blocks_base_fee_over_its_own(self):
        recs = [{"number": 5, "baseFee": 1000}, {"number": 6, "baseFee": 1125}, {"number": 7, "baseFee": 1080}, {"number": 9, "baseFee": 900}]
        diff.with_fee_effect(recs)
        self.assertEqual([r.get("feeAfter") for r in recs], [12.5, -4.0, None, None])

    def test_the_report_says_the_limit_the_allowance_per_gas_the_timeout_and_the_fee(self):
        def rec(i, cls, gas, base, secs):
            return {"id": f"{cls}-{i}", "class": cls, "number": i, "agree": True, "why": [], "txCount": 10, "gasUsed": gas, "gasLimit": 60_000_000, "baseFee": base, "cost": 20_000_000_000,
                    "steps": 5_000_000, "predictedSeconds": 88.0, "unitsPerGas": 333.3, "verdict": "ok", "emuSeconds": secs}
        recs = [rec(1, "load65", 59_000_000, 1000, 35.0), rec(2, "cut65", 21_000_000, 985, 20.0), rec(3, "after", 21_000, 960, 50.0)]
        text = diff.report(recs, pc.Budgets())
        self.assertIn("At a gas limit of 60 M that is 481 units of cost for each gas", text)
        self.assertIn("1 of the 3 blocks ran longer than that", text)
        self.assertIn("base fee after the block", text)
        self.assertIn("0.70", text)      # the cut block's gas over the target

    def test_the_fee_effect_of_a_cut_block_is_stated_the_same_in_the_report_and_the_readme(self):
        rule = "a cut block lowers the base fee only when it holds less than the target (half the limit)"
        outcome = "the ML-DSA cuts stay over the target and the fee keeps rising; the 0x14 cut is under the target and the fee falls"
        text = diff.report([{"id": "load65-1", "class": "load65", "number": 1, "agree": True, "why": [], "txCount": 10, "gasUsed": 59_000_000, "gasLimit": 60_000_000, "baseFee": 1000,
                             "cost": 20_000_000_000, "steps": 5_000_000, "predictedSeconds": 88.0, "unitsPerGas": 333.3, "verdict": "ok", "emuSeconds": 35.0}], pc.Budgets())
        readme = (Path(__file__).parent / "README.md").read_text()
        for where, doc in (("report", text), ("README", readme)):
            flat = " ".join(doc.split()).lower()      # the README starts the sentence with a capital
            self.assertIn(rule.lower(), flat, where)
            self.assertIn(outcome.lower(), flat, where)
            self.assertNotIn("is under-full", flat, where)


class ScratchTest(unittest.TestCase):
    def make_copy(self, d: Path) -> Path:
        copy = d / "copy"
        (copy / "reth-data" / "db").mkdir(parents=True)
        (copy / "reth-data" / "db" / "mdbx.dat").write_text("data")
        (copy / "genesis.json").write_text('{"config": {"chainId": 1}}')
        (copy / "jwt.hex").write_text("ab" * 32 + "\n")
        (copy / "funding.key").write_text("not for the scratch node")
        return copy

    def test_the_scratch_node_gets_the_genesis_and_the_data_and_a_new_jwt_of_its_own(self):
        with tempfile.TemporaryDirectory() as t:
            d = Path(t)
            copy = self.make_copy(d)
            folder = diff.scratch_state(copy, d / "scratch")
            self.assertEqual(sorted(p.name for p in folder.iterdir()), ["genesis.json", "jwt.hex", "reth-data"])
            self.assertEqual((folder / "genesis.json").read_text(), (copy / "genesis.json").read_text())
            self.assertEqual((folder / "reth-data").resolve(), (copy / "reth-data").resolve())
            jwt = (folder / "jwt.hex").read_text().strip()
            self.assertRegex(jwt, r"^[0-9a-f]{64}$")
            self.assertNotEqual(jwt, "ab" * 32)
            self.assertFalse((folder / "jwt.hex").is_symlink())
            self.assertEqual((folder / "jwt.hex").stat().st_mode & 0o777, 0o600)
            self.assertEqual((copy / "jwt.hex").read_text(), "ab" * 32 + "\n")      # the copy's own is untouched
            # A second call makes another secret.
            again = (diff.scratch_state(copy, d / "scratch") / "jwt.hex").read_text().strip()
            self.assertNotEqual(again, jwt)

    def test_the_copy_needs_no_jwt_but_needs_a_genesis_and_data(self):
        with tempfile.TemporaryDirectory() as t:
            d = Path(t)
            copy = self.make_copy(d)
            (copy / "jwt.hex").unlink()
            diff.scratch_state(copy, d / "a")
            (copy / "genesis.json").unlink()
            with self.assertRaises(SystemExit):
                diff.scratch_state(copy, d / "b")


class TwoConfigsTest(unittest.TestCase):
    def test_a_check_copies_the_blocks_and_the_prove_folder_holds_copies(self):
        with tempfile.TemporaryDirectory() as t:
            d = Path(t)
            blocks = d / "shared" / "blocks"
            (blocks / "000000001-real").mkdir(parents=True)
            (blocks / "000000001-real" / "header.json").write_text("{}")
            first, second = d / "first", d / "second"
            diff.copy_blocks(blocks, first / "blocks")
            diff.copy_blocks(blocks, second / "blocks")
            for variant, content in ((first, b"input of the before-T config"), (second, b"input of the from-T config")):
                (variant / "blocks" / "000000001-real" / "input.bin").write_bytes(content)
            rec = {"dir": "000000001-real", "number": 1, "hash": "0x" + "00" * 32, "class": "real"}
            elf = d / "guest.elf"
            elf.write_bytes(b"elf")
            diff.pack_prove(first, [rec], str(elf))
            # The second variant's make-input rewrites its own block's input in place; the first one's proof input is as it was.
            (second / "blocks" / "000000001-real" / "input.bin").write_bytes(b"x" * 5)
            self.assertEqual((first / "prove" / "000000001-real.bin").read_bytes(), b"input of the before-T config")
            self.assertEqual((first / "blocks" / "000000001-real" / "input.bin").read_bytes(), b"input of the before-T config")
            self.assertNotEqual(os.stat(first / "blocks" / "000000001-real" / "input.bin").st_ino, os.stat(second / "blocks" / "000000001-real" / "input.bin").st_ino)
            self.assertNotEqual(os.stat(first / "prove" / "000000001-real.bin").st_ino, os.stat(first / "blocks" / "000000001-real" / "input.bin").st_ino)
            self.assertFalse((first / "blocks" / "000000001-real").is_symlink())
            # What was copied is the block as it was exported, and the source stays.
            self.assertEqual((blocks / "000000001-real" / "header.json").read_text(), "{}")
            self.assertFalse((blocks / "000000001-real" / "input.bin").exists())


if __name__ == "__main__":
    unittest.main()
