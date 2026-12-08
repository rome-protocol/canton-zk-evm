"""The next block's chain contract comes from the previous block's own commit. At two blocks in flight on one prover, between Canton's answer to block N
and the Advance of block N+1 the producer reads N's own transaction (its ZkChain), checks that contract is still active by its id and sends on it: no
search of the active contracts. Every case that does not fit (no commit seen by this process, a read that fails, a transaction that shows anything else,
a contract that has been replaced) takes the search as before, with its fail-closed paths. Also pinned here: the call budget of that stretch, the journal's
`head_read_s` and `head_source`, the send before the next cut at two blocks on one prover, and the stop guard of that early send."""
import json, os, sys, threading, unittest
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
SUBMIT = "/v2/commands/submit-and-wait"
ACTIVE = "/v2/state/active-contracts-page"
END = "/v2/state/ledger-end"
BY_OFFSET = "/v2/updates/update-by-offset"
BY_ID = "/v2/updates/update-by-id"
EVENTS = "/v2/events/events-by-contract-id"
COMPLETIONS = "/v2/commands/completions"


class Fast(Held):
    def start(self, **ledger):
        """A pipeline at two blocks in flight on one prover, against a participant whose commits each have an update id and an offset of their own."""
        s = self.setup({}, **ledger)
        s.ledger.distinct_commits = True
        return s, self.pipeline(s, 2, provers=1)

    def two_blocks(self, s, p, late=False, wait=2.0):
        """Block N+1 is cut while N's Advance is out. The two slots are taken, so the step waits for the answer to N, which comes `wait` seconds in.
        By then N+1 is proven (`after_commit` sends it) or, with `late`, still proving (the next step sends it)."""
        self.hold(s)
        self.cut_one(s, p, ALICE, 1)
        p.flight[0].proving.ticket.done.wait(30)
        if late:
            os.environ["FAKE_PROVER_SLEEP"] = "2"
            self.addCleanup(os.environ.pop, "FAKE_PROVER_SLEEP", None)
        s.reth.pool[BOB] = [tx(BOB, 0)]
        threading.Timer(0.5 if late else wait, s.ledger.hold.set).start()
        self.drive(p, lambda: len(self.committed()) == 2)

    def window(self, s):
        """The calls from N's Advance to N+1's, the paid-traffic reads left out (they follow the next Advance)."""
        calls = s.ledger.calls
        sends = [i for i, c in enumerate(calls) if c == SUBMIT]
        return [c for c in calls[sends[0] + 1:sends[1] + 1] if c != COMPLETIONS]

    def contracts(self, s):
        return [x["commands"][0]["ExerciseCommand"]["contractId"] for x in s.ledger.submitted]

    def head_sources(self, s, kind):
        return [x.get("head_source") for x in self.lines(s, kind)]


class CallBudget(Fast):
    def test_the_next_advance_follows_one_read_of_the_commit_and_one_active_check(self):
        s, p = self.start()
        self.two_blocks(s, p)
        self.assertEqual(self.window(s), [BY_OFFSET, EVENTS, END, SUBMIT], "no search of the active contracts between the answer and the next Advance")
        first = next(iter(s.ledger.commits.values()))
        (path, body), = s.ledger.commit_reads[:1]
        self.assertEqual((path, body["offset"]), (BY_OFFSET, 101), "N's own transaction, at its completion offset")
        self.assertEqual(body["updateFormat"]["includeTransactions"]["transactionShape"], "TRANSACTION_SHAPE_ACS_DELTA")
        self.assertEqual(list(body["updateFormat"]["includeTransactions"]["eventFormat"]["filtersByParty"]), [tp.tb.BUILDER])
        self.assertEqual(self.contracts(s), ["chain-cid", first["cid"]], "the second Advance names the contract the first commit created")
        self.assertEqual(self.head_sources(s, "submitted"), ["search", "commit"])
        self.assertEqual(self.committed(), [FIRST, FIRST + 1])
        self.assert_final_never_back(s)

    def test_with_the_fast_path_off_it_is_the_search_as_before(self):
        s, p = self.start()
        s.cfg.head_from_commit = False
        self.two_blocks(s, p)
        self.assertEqual(self.window(s), [END, ACTIVE, END, SUBMIT])
        self.assertEqual(s.ledger.commit_reads, [], "no transaction is read")
        self.assertEqual(self.contracts(s), ["chain-cid", "chain-cid@1"])
        self.assertEqual(self.committed(), [FIRST, FIRST + 1])

    def test_a_proof_that_comes_after_the_answer_takes_the_same_path(self):
        """The live shape: N+1 is cut while N's Advance is out, N answers, and N+1's proof comes later; the next step sends it."""
        s, p = self.start()
        self.two_blocks(s, p, late=True)
        self.assertEqual(self.window(s), [BY_OFFSET, EVENTS, END, SUBMIT])
        self.assertEqual(self.head_sources(s, "submitted"), ["search", "commit"])

    def test_the_update_id_is_used_when_the_offset_is_not_known(self):
        s, p = self.start()
        real = b.Ledger.advance
        def without_offset(ledger, *a, **kw):
            return {**real(ledger, *a, **kw), "completionOffset": None}
        with mock.patch.object(b.Ledger, "advance", without_offset):
            self.two_blocks(s, p)
        self.assertEqual(self.window(s), [BY_ID, EVENTS, END, SUBMIT])
        self.assertEqual(s.ledger.commit_reads[0][1]["updateId"], "u1")
        self.assertEqual(self.head_sources(s, "submitted"), ["search", "commit"])


class Fallbacks(Fast):
    """Each case takes today's search, and sends or stops as today."""

    def searched(self, s, p):
        self.two_blocks(s, p)
        self.assertIn(ACTIVE, self.window(s), "the active contracts are searched")
        self.assertEqual(self.contracts(s)[1], "chain-cid@1", "the Advance names the contract the search found")
        self.assertEqual(self.committed(), [FIRST, FIRST + 1])
        self.assertEqual(self.head_sources(s, "submitted"), ["search", "search"])
        self.assert_final_never_back(s)

    def test_no_commit_seen_by_this_process(self):
        s, p = self.start()
        with mock.patch.object(b.Pipeline, "note_commit", lambda *a, **k: None):
            self.searched(s, p)
        self.assertEqual(s.ledger.commit_reads, [])

    def test_the_fast_path_is_off(self):
        s, p = self.start()
        s.cfg.head_from_commit = False
        self.searched(s, p)

    def test_a_read_that_fails(self):
        s, p = self.start()
        s.ledger.commit_read_failure = 500
        self.searched(s, p)
        self.assertTrue(s.ledger.commit_reads, "it was tried")

    def test_a_read_that_times_out(self):
        s, p = self.start()
        def slow(url, body, headers, timeout=120):
            if "/v2/updates/" in url:
                raise TimeoutError("timed out")
            return real(url, body, headers, timeout)
        real = b.post_json
        with mock.patch.object(b, "post_json", slow):
            self.searched(s, p)

    def test_a_read_that_is_not_what_was_expected(self):
        s, p = self.start()
        real = b.post_json
        def odd(url, body, headers, timeout=120):
            if "/v2/updates/" in url:
                return {"update": {"OffsetCheckpoint": {}}}
            return real(url, body, headers, timeout)
        with mock.patch.object(b, "post_json", odd):
            self.searched(s, p)

    def test_a_chain_whose_builder_is_another_party(self):
        s, p = self.start()
        s.ledger.commit_tamper = {"builder": "someone-else"}
        self.searched(s, p)

    def test_a_chain_at_another_height(self):
        s, p = self.start()
        s.ledger.commit_tamper = {"headNumber": str(FIRST + 5)}
        self.searched(s, p)

    def test_a_chain_whose_head_is_not_the_parent(self):
        s, p = self.start()
        s.ledger.commit_tamper = {"headHash": "cd" * 32}
        self.searched(s, p)

    def test_two_chains_created(self):
        s, p = self.start()
        s.ledger.commit_twice = True
        self.searched(s, p)

    def test_a_contract_that_an_admin_choice_has_replaced(self):
        s, p = self.start()
        s.ledger.replace_on_commit_read = True
        self.two_blocks(s, p)
        self.assertIn(ACTIVE, self.window(s))
        self.assertEqual(self.contracts(s)[1], "admin-chain-cid@1", "the Advance names the contract that is active, not the one the commit created")
        self.assertEqual(self.committed(), [FIRST, FIRST + 1])
        self.assertEqual(self.head_sources(s, "submitted"), ["search", "search"])

    def lying_head(self, s, **more):
        """Once block N has committed at Canton, the search shows a head that is not the parent of N+1."""
        real = b.Ledger.head
        lie = lambda l: {**real(l), "headHash": "cd" * 32, "headNumber": FIRST + 5} if s.ledger.commit_count else real(l)
        return mock.patch.object(b.Ledger, "head", lie)

    def until_told(self, p, text):
        self.drive(p, lambda: any(text in str(r.get("error", "")) for r in self.reports), limit=30)

    def test_a_head_that_is_not_the_parent_still_stops_the_send(self):
        """The read of the commit fails and the search shows a head that is not the parent: nothing is sent and the failure is told, as before."""
        s, p = self.start()
        s.ledger.commit_read_failure = 500
        with self.lying_head(s), mock.patch.object(b.Pipeline, "refuse_foreign", lambda self_, got: None):
            self.two_blocks_stopped(s, p, "not block")
        self.assertEqual(self.numbers(s), [FIRST])
        self.assertEqual((p.flight[0].number, p.flight[0].state), (FIRST + 1, "proven"))
        self.assertFalse(p.stop.is_set())

    def test_a_head_that_reth_does_not_have_still_ends_the_producer(self):
        s, p = self.start()
        s.ledger.commit_read_failure = 500
        with self.lying_head(s):
            self.two_blocks_stopped(s, p, "a block reth does not have")
        self.assertTrue(p.stop.is_set())
        self.assertIn("a block reth does not have", p.fatal)
        self.assertEqual(self.numbers(s), [FIRST])

    def two_blocks_stopped(self, s, p, text):
        """The two blocks of `two_blocks`, with a head check that fails for the second: the step that tells it ends the drive."""
        self.hold(s)
        self.cut_one(s, p, ALICE, 1)
        p.flight[0].proving.ticket.done.wait(30)
        s.reth.pool[BOB] = [tx(BOB, 0)]
        threading.Timer(2.0, s.ledger.hold.set).start()
        self.until_told(p, text)


class Journal(Fast):
    def test_the_cut_and_submitted_lines_say_how_the_head_was_read(self):
        s, p = self.start()
        self.two_blocks(s, p)
        cuts, sent = self.lines(s, "cut"), self.lines(s, "submitted")
        self.assertEqual([x["head_source"] for x in cuts[:1]], ["search"], "the first block is cut alone: no commit seen, so the search")
        self.assertIsInstance(cuts[0]["head_read_s"], float)
        self.assertNotIn("head_source", cuts[1], "a block cut on a block in flight reads no head")
        self.assertEqual([x["head_source"] for x in sent], ["search", "commit"])
        self.assertTrue(all(isinstance(x["head_read_s"], float) and x["head_read_s"] >= 0 for x in sent))

    def test_a_block_cut_with_nothing_in_flight_takes_its_chain_from_the_last_commit(self):
        s, p = self.start()
        s.reth.pool[ALICE] = [tx(ALICE, 0)]
        self.drive(p, lambda: self.committed() == [FIRST])
        s.reth.pool[BOB] = [tx(BOB, 0)]
        mark = len(s.ledger.calls)
        self.drive(p, lambda: self.committed() == [FIRST, FIRST + 1])
        self.assertEqual([x["head_source"] for x in self.lines(s, "cut")], ["search", "commit"])
        self.assertEqual([x["head_source"] for x in self.lines(s, "submitted")], ["search", "commit"])
        self.assertNotIn(ACTIVE, s.ledger.calls[mark:], "no search for the second block")
        self.assertEqual(self.contracts(s), ["chain-cid", "chain-cid@1"])

    def test_a_block_cut_with_nothing_in_flight_searches_when_the_chain_was_replaced(self):
        s, p = self.start()
        s.reth.pool[ALICE] = [tx(ALICE, 0)]
        self.drive(p, lambda: self.committed() == [FIRST])
        s.ledger.replace_on_commit_read = True
        s.reth.pool[BOB] = [tx(BOB, 0)]
        self.drive(p, lambda: self.committed() == [FIRST, FIRST + 1])
        self.assertEqual([x["head_source"] for x in self.lines(s, "cut")], ["search", "search"])
        self.assertEqual(self.contracts(s), ["chain-cid", "admin-chain-cid@1"])

    def test_with_the_fast_path_off_every_head_is_read_by_the_search(self):
        s, p = self.start()
        s.cfg.head_from_commit = False
        self.two_blocks(s, p)
        self.assertEqual(self.head_sources(s, "submitted"), ["search", "search"])
        self.assertEqual([x["head_source"] for x in self.lines(s, "cut")[:1]], ["search"])


class SendBeforeCutAtTwo(Fast):
    """At two blocks in flight on one prover: a block whose proof is in goes to Canton before the next block is cut."""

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
        self.hold(s)
        self.cut_one(s, p, ALICE, 1)
        p.flight[0].proving.ticket.done.wait(30)
        self.assertEqual(p.flight[0].state, "proving")

    def test_the_send_comes_before_the_cut_and_the_step_waits_for_the_answer(self):
        s, p = self.start()
        self.first_proof_in(s, p)
        s.reth.pool[BOB] = [tx(BOB, 0)]
        threading.Timer(0.5, s.ledger.hold.set).start()   # the two slots are taken: the step waits for the answer to the first block
        order, start, cut = self.recording()
        with start, cut:
            self.step(p)
        self.assertEqual(order[:2], [("send", FIRST), ("cut", None)], f"the Advance goes before the next cut: {order}")
        self.assertEqual(len(self.lines(s, "cut")), 2, "the next block was cut in the same step")
        self.drive(p, lambda: len(self.committed()) == 2)
        self.assertEqual(self.numbers(s), [FIRST, FIRST + 1], "the Advances are in block order")
        self.assertEqual(self.head_sources(s, "submitted"), ["search", "commit"])
        self.assert_final_never_back(s)


class StopGuard(Fast):
    def test_a_proven_block_is_not_sent_when_the_producer_is_stopping(self):
        """The early send is guarded by the stop signal: a proof that is in when the signal comes starts no Advance and no cut."""
        s, p = self.start()
        self.hold(s)
        self.cut_one(s, p, ALICE, 1)
        p.flight[0].proving.ticket.done.wait(30)
        self.assertEqual(p.flight[0].state, "proving")
        s.reth.pool[BOB] = [tx(BOB, 0)]
        p.stop.set()
        self.step(p)
        self.assertIsNone(p.sending, "no Advance was started")
        self.assertEqual(s.ledger.submitted, [], "nothing reached Canton")
        self.assertEqual(len(self.lines(s, "cut")), 1, "no block was cut")
        self.assertEqual(len(p.flight), 1)
        self.assertFalse(b.unresolved_path(s.cfg).exists(), "no record of a command was written")


if __name__ == "__main__":
    unittest.main()
