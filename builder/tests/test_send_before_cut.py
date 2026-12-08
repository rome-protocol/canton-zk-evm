"""A block whose proof is in goes to Canton before the next block is cut and built. The cut and the build of the next block take their own time, and
the proven block must not wait for them. Only the order changes: the checks and the unwinds are the ones the step had."""
import os, sys, threading, unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent))
import builder as b
import test_pipeline as tp
from test_submit_thread import Held
from test_pipeline_edges import FIRST
from fakes import tx

ALICE, BOB = tp.ALICE, tp.BOB


class SendBeforeCut(Held):
    def recording(self):
        order = []
        real_start, real_cut = b.Pipeline.start_send, b.Pipeline.cut
        def start(pipeline, entry):
            order.append(("send", entry.number))
            return real_start(pipeline, entry)
        def cut(pipeline, *a, **kw):
            order.append(("cut", None))
            return real_cut(pipeline, *a, **kw)
        return order, mock.patch.object(b.Pipeline, "start_send", start), mock.patch.object(b.Pipeline, "cut", cut)

    def first_proof_in(self, s, p):
        """The first block is cut and its proof has come back, with no step having collected it: it is `proving` until the next step looks."""
        self.hold(s)
        self.cut_one(s, p, ALICE, 1)
        p.flight[0].proving.ticket.done.wait(30)
        self.assertEqual(p.flight[0].state, "proving")

    def test_a_proven_block_is_sent_before_the_next_cut_when_the_pool_waits(self):
        s = self.setup({})
        p = self.pipeline(s, 3)   # a slot stays free, so the step does not wait for the Advance after the cut
        self.first_proof_in(s, p)
        s.reth.pool[BOB] = [tx(BOB, 0)]
        order, start, cut = self.recording()
        with start, cut:
            self.step(p)
        self.assertEqual(order[:2], [("send", FIRST), ("cut", None)], f"the Advance goes before the next cut: {order}")
        self.assertEqual(len(p.flight), 2, "the next block was cut in the same step")
        self.assertEqual(p.flight[0].state, "submitting")
        self.release(s)
        self.drive(p, lambda: len(self.committed()) == 2)
        self.assertEqual(self.numbers(s), [FIRST, FIRST + 1], "the Advances are in block order")
        self.assert_final_never_back(s)

    def test_without_a_proven_block_the_step_cuts_and_sends_nothing(self):
        os.environ["FAKE_PROVER_SLEEP"] = "3"   # the proof is not in when the step looks
        self.addCleanup(os.environ.pop, "FAKE_PROVER_SLEEP", None)
        s = self.setup({})
        p = self.pipeline(s, 3)
        self.hold(s)
        self.cut_one(s, p, ALICE, 1)
        self.assertEqual(p.flight[0].state, "proving")
        s.reth.pool[BOB] = [tx(BOB, 0)]
        order, start, cut = self.recording()
        with start, cut:
            self.step(p)
        self.assertEqual(order, [("cut", None)], "the next block is cut, and nothing is sent")
        self.assertIsNone(p.sending)
        self.assertEqual([e.state for e in p.flight], ["proving", "proving"])

    def test_a_send_that_fails_before_the_cut_unwinds_and_nothing_is_cut(self):
        s = self.setup({})
        p = self.pipeline(s, 3)
        self.first_proof_in(s, p)
        s.reth.pool[BOB] = [tx(BOB, 0)]
        cuts, reports = len(self.lines(s, "cut")), len(self.reports)
        order, start, cut = self.recording()
        with start, cut, mock.patch.object(b, "prepare_submit", side_effect=b.BuilderError("no record")):
            self.step(p)
        self.assertEqual(order, [("send", FIRST)], "the failed send ends the step before any cut")
        self.assertEqual(len(self.lines(s, "cut")), cuts)
        self.assertGreater(len(self.reports), reports, "the failure is reported")
        self.assertIn("no record", self.reports[-1]["error"])
        self.assertEqual(p.flight, [], "the block is unwound")
        self.assertIsNone(p.sending)
        self.assertEqual(self.numbers(s), [], "nothing reached Canton")
        self.assertIn(tx(ALICE, 0)["hash"], self.in_pool(s), "the unwound block's transaction is back in the pool")

    def test_a_head_that_is_not_the_parent_stops_the_send_before_the_cut(self):
        s = self.setup({})
        s.cfg.head_from_commit = False   # the search's check: the head it reads is not the parent
        p = self.pipeline(s, 3)
        self.hold(s)
        self.cut_one(s, p, ALICE, 1)
        self.until_sending(s, p)
        self.cut_one(s, p, BOB, 2)
        self.proven(p, 1)
        real = b.Ledger.head
        self.release(s)
        # the first commit is booked; the head read that follows lags it, so the second block is not sent from the commit
        with mock.patch.object(b.Ledger, "head", lambda l: {**real(l), "headHash": "cd" * 32, "headNumber": FIRST + 5}), \
                mock.patch.object(b.Pipeline, "refuse_foreign", lambda self_, got: None):
            self.drive(p, lambda: self.committed() == [FIRST] and p.sending is None)
            order, start, cut = self.recording()
            s.reth.pool[ALICE] = [tx(ALICE, 1)]
            with start, cut:
                self.step(p)
        self.assertEqual(order, [], "no Advance and no cut while the head is not the parent")
        self.assertIn("not block", self.reports[-1]["error"])
        self.assertEqual(self.numbers(s), [FIRST])
        self.assertEqual(p.flight[0].number, FIRST + 1)
        self.assertEqual(p.flight[0].state, "proven")

    def test_a_pool_read_that_fails_after_the_early_send_leaves_the_sent_attempt_open(self):
        s = self.setup({})
        p = self.pipeline(s, 3)
        self.first_proof_in(s, p)
        s.reth.pool[BOB] = [tx(BOB, 0)]
        def broken(cfg):
            raise b.BuilderError("pool unreadable")
        p.pending = broken
        reports = len(self.reports)
        self.step(p)
        self.assertEqual(p.flight[0].state, "submitting", "the Advance is out")
        self.assertGreater(len(self.reports), reports, "the failure is reported")
        self.assertIn("pool unreadable", self.reports[-1]["error"])
        self.assertIsNone(self.reports[-1].get("number"), "the failure names no block: it is not the sent block's")
        self.assertEqual([x for x in self.lines(s, "answered") if x["outcome"] == "failed"], [], "the sent attempt is not closed as failed")
        p.pending = lambda cfg: 0
        self.release(s)
        self.drive(p, lambda: self.committed() == [FIRST])
        self.assertEqual([(x["attempt"], x["outcome"]) for x in self.lines(s, "answered")], [(1, "committed")], "one answer for the sent block")


if __name__ == "__main__":
    unittest.main()
