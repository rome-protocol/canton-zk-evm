"""What the pre-check reads as a verdict that a block is over the budget, and what it reads as a failure of the service. A verdict is the input tool's own refusal of the
block (its exit code 1) and the node's answer that the execution witness is too big for a reply. Every other failure (the tool's exit codes but 1, any other error of
the node, a block the node answers with nothing) is the service's: the block fails, no transaction is blamed, and the block is tried again.
Run: python3 -m unittest discover -s builder/tests"""
import os, sys, unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent))
import builder as b
import test_builder as tb
import test_precheck_wiring as tw
from fakes import RpcError
from test_producer import Loop

OVERSIZED = -32008   # the node's code for a reply over its limit; its message is "Response is too big"


class Node:
    """A mixin: what the node answers to a call is set by the test."""

    def node_answers(self, s, method, answer):
        """The node answers `method` with `answer(params)`: a value, or an exception to raise; every other call is the stand-in's."""
        real = s.reth._rpc
        def rpc(name, params):
            if name != method:
                return real(name, params)
            got = answer(params)
            if isinstance(got, Exception):
                raise got
            return got
        s.reth._rpc = rpc

    def block_holds(self, s, params, tx_hash):
        return tx_hash in s.reth.block_txs.get(s.reth.by_number.get(int(params[0], 16)), [])



class Verdicts(Node, tw.Checked, tb.Case):
    def three_checked(self):
        ts, plan = self.three()
        return ts, self.checked(self.setup({t["from"]: [t] for t in ts}), plan)

    def assert_service_failure(self, s, ts, raised, *words):
        self.assertIsInstance(raised.exception, b.InputToolUnavailable)
        self.assertEqual(b.failure_kind(raised.exception), "input_tool")
        for w in words:
            self.assertIn(w, str(raised.exception))
        self.assertEqual(self.lines(s, "precheck_cut"), [])
        self.assertEqual(self.lines(s, "precheck"), [])   # no verdict: the check did not run
        self.assertEqual(len(self.lines(s, "precheck_failed")), 1)
        self.assertEqual(self.in_pool(s), {t["hash"] for t in ts})   # nobody was left out or held: the transactions are back in the pool

    # the tool's own refusal: a verdict

    def test_the_tools_own_refusal_of_a_block_is_over_budget(self):
        ts, s = self.three_checked()
        os.environ["FAKE_INPUT_FAILS_FOR"] = ts[0]["hash"]
        self.addCleanup(os.environ.pop, "FAKE_INPUT_FAILS_FOR", None)
        result = self.block(s)
        self.assertEqual([x["transaction"] for x in result["leftOut"]], [ts[0]["hash"]])
        self.assertTrue(result["leftOut"][0]["overBudget"])
        self.assertEqual(self.lines(s, "precheck_failed"), [])

    # the node's specific answer that the witness is too big: a verdict

    def test_the_nodes_answer_that_the_witness_is_too_big_is_over_budget(self):
        ts, s = self.three_checked()
        self.node_answers(s, "debug_executionWitness", lambda p: RpcError("Response is too big", OVERSIZED) if self.block_holds(s, p, ts[0]["hash"]) else {"state": [], "codes": [], "keys": [], "headers": []})
        result = self.block(s)
        self.assertEqual([x["transaction"] for x in result["leftOut"]], [ts[0]["hash"]])
        self.assertTrue(result["leftOut"][0]["overBudget"])
        self.assertEqual(result["transactions"], [t["hash"] for t in ts[1:]])
        self.assertEqual(self.lines(s, "precheck_failed"), [])

    # everything else is a failure of the service

    def test_a_tool_that_ends_with_a_code_but_1_is_a_failure_of_the_service(self):
        for code in ("74", "70", "2", "101"):
            with self.subTest(code=code):
                ts, s = self.three_checked()
                self.broken_tool(s, code)
                with self.assertRaises(b.InputToolError) as raised:
                    self.block(s)
                self.assert_service_failure(s, ts, raised)

    def test_any_other_error_of_the_node_on_the_witness_is_a_failure_of_the_service(self):
        for error in (RpcError("the state of the block is not available"), RpcError("Response is too big but not the code", -32000), RpcError("internal error", -32603), RpcError("busy", OVERSIZED + 1)):
            with self.subTest(error=str(error)):
                ts, s = self.three_checked()
                self.node_answers(s, "debug_executionWitness", lambda p, error=error: error)
                with self.assertRaises(b.InputToolUnavailable) as raised:
                    self.block(s)
                self.assert_service_failure(s, ts, raised, "debug_executionWitness")

    def test_an_error_of_the_node_on_the_raw_block_is_a_failure_of_the_service(self):
        ts, s = self.three_checked()
        self.node_answers(s, "debug_getRawBlock", lambda p: RpcError("Response is too big", OVERSIZED))
        with self.assertRaises(b.InputToolUnavailable) as raised:
            self.block(s)
        self.assert_service_failure(s, ts, raised, "debug_getRawBlock")

    def test_a_raw_block_the_node_answers_with_nothing_is_a_failure_of_the_service(self):
        ts, s = self.three_checked()
        self.node_answers(s, "debug_getRawBlock", lambda p: None)
        with self.assertRaises(b.InputToolUnavailable) as raised:
            self.block(s)
        self.assert_service_failure(s, ts, raised, "no raw block")

    def test_a_witness_the_node_answers_with_nothing_is_a_failure_of_the_service(self):
        ts, s = self.three_checked()
        self.node_answers(s, "debug_executionWitness", lambda p: None)
        with self.assertRaises(b.InputToolUnavailable) as raised:
            self.block(s)
        self.assert_service_failure(s, ts, raised, "no execution witness")


class Producer(Node, tw.Checked, Loop):
    """The producer over several tries: a service that fails holds nobody for the cool-down, and the block is made when it works again."""
    def test_a_node_that_fails_on_the_witness_holds_nobody_and_the_block_is_made_when_it_answers(self):
        ts, plan = self.three()
        s = self.checked(self.setup({t["from"]: [t] for t in ts}), plan, max_steps=1000)
        failing = [True]
        self.node_answers(s, "debug_executionWitness", lambda p: RpcError("the state of the block is not available") if failing[0] else {"state": [], "codes": [], "keys": [], "headers": []})
        p = self.producer(s)
        for _ in range(3):
            p.step()
            self.assertEqual((p.excluded, p.convictions), ({}, {}))
        self.assertEqual(self.status()["lastError"]["kind"], "input_tool")
        self.assertEqual(self.status().get("excluded", []), [])
        self.assertEqual(self.lines(s, "excluded"), [])
        self.assertEqual(len(self.lines(s, "precheck_failed")), 3)
        failing[0] = False
        p.step()
        self.assertEqual(p.excluded, {})
        self.assertEqual(self.in_pool(s), set())
        self.assertEqual([x["verdict"] for x in self.lines(s, "precheck")], ["ok"])


if __name__ == "__main__":
    unittest.main()
