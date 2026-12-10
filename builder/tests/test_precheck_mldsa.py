"""The pre-check is what bounds proving for ML-DSA calls: gas alone does not (README.md, "Pre-check"). A block, and a single transaction, full of ML-DSA calls is run in the
stand-in emulator with the cost that its calls would have, and a block over the default budget (a predicted proof time of 120 s) is cut back, a transaction that is over it
on its own is left out, and the chain keeps producing blocks.

The costs are the test's model, not a measurement: a call to the ML-DSA-65 precompile costs CALL_UNITS cost units, so a transaction of N calls costs N * CALL_UNITS.
Run: python3 -m unittest discover -s builder/tests"""
import sys, unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent))
import precheck as pc
import test_builder as tb
from test_producer import Loop
from test_precheck_wiring import Checked
from fakes import tx

ALICE, BOB, CAROL = tb.ALICE, tb.BOB, tb.CAROL
CALL_UNITS = 175_000_000                 # the model's cost of one ML-DSA-65 call
BUDGET_UNITS = (pc.DEFAULT_BUDGET_SECONDS - pc.DEFAULT_COST_INTERCEPT) * pc.DEFAULT_COST_PER_SECOND   # about 28.8 billion
LOTS = 10**9                             # the emulator's step cap is not what binds here


def units(calls):
    return calls * CALL_UNITS


class Mldsa(Checked):
    def full(self, calls, prices=(30, 20, 10)):
        """One transaction of `calls` ML-DSA calls from each of three senders, best price first, and the pool that holds them."""
        ts = [tx(x, 0, price=p) for x, p in zip((ALICE, BOB, CAROL), prices)]
        plan = {t["hash"]: {"cost": units(n)} for t, n in zip(ts, calls)}
        s = self.checked(self.setup({t["from"]: [t] for t in ts}), plan, max_steps=LOTS, timeout=30)
        return s, ts

    def test_the_model_is_what_it_says(self):
        self.assertLess(units(100), BUDGET_UNITS)          # a transaction of 100 calls fits alone
        self.assertGreater(2 * units(100), BUDGET_UNITS)   # two of them do not fit together
        self.assertGreater(units(255), BUDGET_UNITS)       # the most calls a transaction of the per-transaction gas cap holds, over the budget on its own


class Blocks(Mldsa, tb.Case):
    def test_a_block_full_of_mldsa_calls_is_cut_to_what_fits_and_the_rest_go_in_the_next_blocks(self):
        s, ts = self.full((100, 100, 100))
        first = self.block(s)
        self.assertTrue(first["committed"], first)
        self.assertEqual(first["transactions"], [ts[0]["hash"]])   # each fits alone; two together are over
        self.assertEqual(first["leftOut"], [])
        (cut,) = self.lines(s, "precheck_cut")
        self.assertEqual((cut["kept"], cut["convicted"], cut["waiting"]), (1, [], [ts[1]["hash"], ts[2]["hash"]]))
        self.assertEqual(self.lines(s, "precheck")[0]["verdict"], "cost")
        self.assertEqual(self.in_pool(s), {ts[1]["hash"], ts[2]["hash"]})   # nobody is lost or held: they wait for their turn
        # the chain keeps going: the next blocks take them one at a time
        second, third = self.block(s), self.block(s)
        self.assertEqual((second["transactions"], third["transactions"]), ([ts[1]["hash"]], [ts[2]["hash"]]))
        self.assertTrue(second["committed"] and third["committed"])
        self.assertEqual(self.in_pool(s), set())

    def test_a_transaction_over_the_budget_on_its_own_is_left_out_and_the_block_goes_on_without_it(self):
        s, ts = self.full((255, 20, 20))
        result = self.block(s)
        self.assertTrue(result["committed"], result)
        self.assertEqual(result["transactions"], [t["hash"] for t in ts[1:]])   # the two small ones fit together (40 calls)
        (left,) = result["leftOut"]
        self.assertEqual(left["transaction"], ts[0]["hash"])
        self.assertTrue(left["overBudget"])
        self.assertIn("predicted proof time is over the proving budget", left["reason"])
        (cut,) = self.lines(s, "precheck_cut")
        self.assertEqual(cut["convicted"], [ts[0]["hash"]])

    def test_a_block_that_fits_is_not_touched(self):
        s, ts = self.full((20, 20, 20))
        result = self.block(s)
        self.assertEqual(result["transactions"], [t["hash"] for t in ts])
        self.assertEqual(self.lines(s, "precheck_cut"), [])
        self.assertEqual([x["verdict"] for x in self.lines(s, "precheck")], ["ok"])


class Producing(Mldsa, Loop):
    def test_the_producer_holds_the_offender_and_keeps_making_blocks(self):
        s, ts = self.full((255, 100, 100))
        p = self.producer(s)
        p.step()
        self.assertEqual(list(p.excluded), [ts[0]["hash"]])
        (held,) = self.status()["excluded"]
        self.assertIn("over the proving budget", held["reason"])
        p.step()
        p.step()
        done = [r["transactions"] for r in self.reports if r.get("committed")]
        self.assertEqual(done, [[ts[1]["hash"]], [ts[2]["hash"]]])   # the chain is not stuck behind the transaction that is over budget
        self.assertEqual(self.in_pool(s), {ts[0]["hash"]})   # only the held one is left, for the cool-down


if __name__ == "__main__":
    unittest.main()
