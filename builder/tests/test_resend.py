"""CZE_RESEND_AFTER_TIMEOUT: the producer that keeps several blocks in flight sends the oldest block once more, as it is, when Canton did not answer it (a timeout, or no
answer for the whole window) and nothing says it was refused. Built directly at two and three blocks, against the same fakes as test_pipeline_edges.py. With the setting
off, nothing here changes: the existing pipeline tests and the golden files are the proof of that, and the first class below pins the rest."""
import dataclasses, io, json, sys, unittest, urllib.error
from datetime import timedelta
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent))
import builder as b
import test_builder as tb
import test_pipeline as tp
import test_held_legs as th
import test_pipeline_edges as te
from fakes import HEAD_HASH, HEAD_NUMBER, tx

ALICE, BOB, CAROL = tb.ALICE, tb.BOB, tb.CAROL
FIRST = HEAD_NUMBER + 1
FAR_FUTURE = te.FAR_FUTURE
TIMED_OUT = "MEDIATOR_SAYS_TX_TIMED_OUT"


class Resend(te.Edges):
    def on(self, s):
        s.cfg.resend_after_timeout = True
        return s

    def ids(self, s):
        return [x["commandId"] for x in s.ledger.submitted]

    def arguments(self, s):
        return [x["commands"][0]["ExerciseCommand"]["choiceArgument"] for x in s.ledger.submitted]

    def moves(self, s):
        """The head of every move of reth's head, in order."""
        return [p[0]["headBlockHash"] for m, p in s.reth.engine_calls if m == "engine_forkchoiceUpdatedV3"]

    def counted(self):
        """Counts of the calls that give transactions back to reth's pool, from now on."""
        calls = {"put_back": 0, "resend": 0}
        for name in calls:
            real = getattr(b, name)
            def wrapped(*a, _real=real, _name=name, **kw):
                calls[_name] += 1
                return _real(*a, **kw)
            patch = mock.patch.object(b, name, wrapped)
            patch.start()
            self.addCleanup(patch.stop)
        return calls

    def lines_of(self, s, kind, attempt=None):
        return [x for x in self.lines(s, kind) if attempt is None or x.get("attempt") == attempt]

    # -- a timeout that Canton answers (its failed completion comes with the reply), or that is found by the next step
    def answered_timeout(self, k, fill=True, **ledger):
        """`k` blocks; the first block's Advance gets a 408 and a failed completion that says the confirmations did not come in time: the first Advance only."""
        s = self.on(self.setup({}, **ledger))
        s.ledger.confirm_timeout, s.ledger.first_only = "completion", True
        self.script(tp.A, "sleep 1")
        p = self.pipeline(s, k)
        if fill:
            self.fill(s, p, k)
        return s, p

    def until_decided(self, s, p):
        """Steps until the producer has decided to send the block again, and not one step more: nothing of the second send has started."""
        self.drive(p, lambda: self.lines(s, "resent"))
        return self.lines(s, "resent")[0]

    def found_timeout(self, k):
        """`k` blocks; the oldest one's Advance times out with no answer, and then its failed completion says the confirmations did not come: found by the next step."""
        s, p = self.in_doubt(k, self.on(self.setup({})))
        s.ledger.land(ok=False, status=s.ledger.timeout_status())
        s.ledger.late = False   # the second send is taken as it should be
        return s, p

    def finish(self, s, p, k):
        self.drive(p, lambda: not p.flight and p.unresolved is None and len(self.committed()) >= k)
        self.assertEqual(self.committed(), list(range(FIRST, FIRST + k)))

    def check_resent(self, s, p, k, via):
        """What every re-send leaves behind, whichever way the timeout was found."""
        self.finish(s, p, k)
        ids = self.ids(s)
        self.assertEqual(self.numbers(s), [FIRST, FIRST, *range(FIRST + 1, FIRST + k)], "block N is sent twice, and N+1 after it commits")
        self.assertTrue(ids[0].endswith("-1") and ids[1] == ids[0] + "-r1", ids[:2])
        self.assertEqual(ids[0].split("-")[3], ids[1].split("-")[3], "the same block hash")
        self.assertEqual(self.arguments(s)[0], self.arguments(s)[1], "the same proof and the same Advance arguments")
        self.assertEqual(len(set(self.blocks_built(s))), len(self.blocks_built(s)), "no block is built twice")
        self.assertEqual(self.in_pool(s), set(), "no transaction went back to the pool")
        self.assertEqual(self.lines(s, "cancelled"), [], "no block above it was cancelled")
        self.assertNotIn(HEAD_HASH, self.moves(s)[1:], "reth never went back to the block's parent")
        self.assert_final_never_back(s)
        (line,) = self.lines(s, "resent")
        self.assertEqual((line["attempt"], line["number"], line["command_id"], line["via"]), (1, FIRST, ids[0], via))
        self.assertEqual([x["command_id"] for x in self.lines_of(s, "submitted", 1)], ids[:2])
        self.assertEqual([x["outcome"] for x in self.lines_of(s, "answered", 1)][-1], "committed")
        self.assertEqual(self.lines(s, "resolved"), [], "a block that was sent again was not 'resolved' as not committed")
        self.assertEqual((s.reth.head, self.finals(s)[-1]), (self.canton_head(s),) * 2)
        self.assertFalse(b.unresolved_path(s.cfg).exists())

    def test_a_timeout_in_the_completion_is_sent_again_at_two(self):
        s, p = self.answered_timeout(2)
        calls = self.counted()
        self.check_resent(s, p, 2, "completion")
        self.assertEqual(calls, {"put_back": 0, "resend": 0})

    def test_a_timeout_in_the_completion_is_sent_again_at_three(self):
        s, p = self.answered_timeout(3)
        self.check_resent(s, p, 3, "completion")

    def test_a_definite_rejection_that_names_the_timeout_is_sent_again(self):
        s = self.on(self.setup({}))
        s.ledger.refuse_timeout, s.ledger.first_only = True, True
        self.script(tp.A, "sleep 1")
        p = self.pipeline(s, 2)
        self.fill(s, p, 2)
        self.check_resent(s, p, 2, "answer")

    def test_a_timeout_found_by_the_next_step_is_sent_again_at_two(self):
        s, p = self.found_timeout(2)
        self.step(p)
        self.assertIsNone(p.unresolved)
        self.assertEqual((len(p.flight), p.flight[0].state), (2, b.PROVEN), "the block is back at the head of the flight, with the block above it")
        self.assertEqual(self.numbers(s), [FIRST], "it is sent in the step after")
        self.check_resent(s, p, 2, "completion")

    def test_a_timeout_found_by_the_next_step_is_sent_again_at_three(self):
        s, p = self.found_timeout(3)
        calls = self.counted()
        self.check_resent(s, p, 3, "completion")
        self.assertEqual(calls, {"put_back": 0, "resend": 0})

    def check_window(self, k):
        s = self.on(self.setup({}, drop_but_commit=True))
        s.ledger.no_completion, s.ledger.commit, s.ledger.first_only = True, False, True
        self.script(tp.A, "sleep 1")
        p = self.pipeline(s, k)
        self.fill(s, p, k)
        self.assertIsNone(self.reports[0]["committed"])
        s.ledger.record_time = FAR_FUTURE   # Canton's checkpoints are past the window
        with mock.patch.object(b, "builder_now", lambda: 4102444800.0):   # and the builder's clock agrees
            self.check_resent(s, p, k, "window")

    def test_a_command_with_no_completion_for_the_whole_window_is_sent_again_at_two(self):
        self.check_window(2)

    def test_a_command_with_no_completion_for_the_whole_window_is_sent_again_at_three(self):
        self.check_window(3)

    def test_the_blocks_above_stay_in_flight_while_the_block_is_sent_again(self):
        s, p = self.found_timeout(3)
        self.step(p)
        self.assertEqual([e.number for e in p.flight], [FIRST, FIRST + 1, FIRST + 2])
        self.assertEqual(self.lines(s, "cancelled"), [])
        self.assertEqual(self.numbers(s), [FIRST], "nothing above is sent before the block commits")
        self.step(p)
        self.assertEqual(self.numbers(s)[:2], [FIRST, FIRST], "the block goes again first")

    def test_a_timeout_that_names_only_a_party_with_no_leg_in_the_block_is_sent_again(self):
        s, pay, plain = self.legs(2)
        s.ledger.confirm_names = ["operator::1"]   # the chain's own party: a timeout on the operator's own participant
        p = self.pipeline(s, 2)
        self.cut_legs(s, p, plain)
        self.drive(p, lambda: len(self.committed()) >= 2)
        self.assertEqual(self.numbers(s)[:2], [FIRST, FIRST])
        self.assertEqual(p.blame.until, {})

    # -- the setting is off
    def test_the_setting_is_off_by_default(self):
        self.assertFalse(b.Config.__dataclass_fields__["resend_after_timeout"].default)

    def test_the_setting_is_read_from_the_environment(self):
        state = Path(self.setup({}).dir) / "state"
        state.mkdir()
        (state / "jwt.hex").write_text("ab" * 32)
        env = {"CZE_STATE_DIR": str(state), "CZE_LEDGER_USER": "u", "CZE_BUILDER_PARTY": "p", "CZE_FEE_RECIPIENT": "0x" + "fe" * 20}
        for value, want in ((None, False), ("0", False), ("1", True)):
            with mock.patch.dict("os.environ", {**env, **({"CZE_RESEND_AFTER_TIMEOUT": value} if value else {})}, clear=True):
                self.assertIs(b.Config.from_env().resend_after_timeout, want, value)

    def check_off(self, k):
        s = self.setup({})
        s.ledger.confirm_timeout, s.ledger.first_only = "completion", True
        self.script(tp.A, "sleep 1")
        p = self.pipeline(s, k)
        self.fill(s, p, k)
        self.drive(p, lambda: self.lines(s, "cancelled") or len(self.committed()) >= k)
        self.assertEqual(self.lines(s, "resent"), [])
        self.assertTrue(self.lines(s, "cancelled"), "as today: the blocks above are cancelled")
        self.assertNotIn("-r1", "".join(self.ids(s)))
        self.assertIn(HEAD_HASH, self.moves(s)[1:], "reth went back to the parent")

    def test_with_the_setting_off_a_timeout_is_undone_as_before_at_two(self):
        self.check_off(2)

    def test_with_the_setting_off_a_timeout_is_undone_as_before_at_three(self):
        self.check_off(3)

    def test_with_the_setting_off_a_timeout_found_later_is_undone_as_before(self):
        s, p = self.in_doubt(2)
        s.ledger.land(ok=False, status=s.ledger.timeout_status())
        s.ledger.late = False
        self.step(p)
        self.assertEqual([(x["resolved"], x["number"]) for x in self.reports if x.get("resolved")], [("not committed", FIRST)])
        self.assertEqual(p.flight, [])
        self.assertEqual(self.lines(s, "resent"), [])
        self.assertTrue(self.hashes(2) <= self.in_pool(s))
        self.assertEqual((s.reth.head, self.finals(s)[-1]), (HEAD_HASH, HEAD_HASH))

    # -- what is still undone
    def check_undone(self, s, p, k, resolved=True):
        """Everything is undone as without the setting: reth back on Canton's head, the transactions in the pool, the blocks above cancelled, one Advance sent."""
        self.assertEqual(self.lines(s, "resent"), [])
        self.assertEqual(self.numbers(s), [FIRST])
        self.assertEqual(p.flight, [])
        self.assertEqual((s.reth.head, self.finals(s)[-1]), (HEAD_HASH, HEAD_HASH))
        self.assertTrue(self.hashes(k) <= self.in_pool(s))
        self.assertEqual([(x["attempt"], x["depends_on"]) for x in self.lines(s, "cancelled")], [(i, 1) for i in range(2, k + 1)])

    def test_nothing_is_sent_again_while_the_outcome_is_not_known(self):
        s, p = self.in_doubt(2, self.on(self.setup({})))
        self.idle_in_doubt(s, p)
        self.assertEqual((self.numbers(s), self.lines(s, "resent")), ([FIRST], []))
        s.ledger.land(ok=True)   # and it commits after all: it is booked as a commit, not sent again
        s.ledger.late = False
        self.step(p)
        self.assertNotIn("error", self.reports[-1])
        self.assertEqual([(x["resolved"], x["number"]) for x in self.reports if x.get("resolved")], [("committed", FIRST)])
        self.assertEqual(self.lines(s, "resent"), [])
        self.drive(p, lambda: not p.flight and int(s.ledger.head["headNumber"]) >= FIRST + 1)
        self.assertEqual(self.numbers(s)[:2], [FIRST, FIRST + 1])

    def check_content_refusal_found_later(self, k):
        s, p = self.in_doubt(k, self.on(self.setup({})))
        s.ledger.land(ok=False, message="UNKNOWN_CONTRACT_SYNCHRONIZERS")
        s.ledger.late = False
        self.step(p)
        self.assertEqual([(x["resolved"], x["number"]) for x in self.reports if x.get("resolved")], [("not committed", FIRST)])
        self.check_undone(s, p, k)

    def test_a_refusal_of_content_found_later_is_undone_at_two(self):
        self.check_content_refusal_found_later(2)

    def test_a_refusal_of_content_found_later_is_undone_at_three(self):
        self.check_content_refusal_found_later(3)

    def check_refused_at_once(self, k):
        s = self.on(self.setup({}, refuse="the sidecar refused the proof"))
        self.script(tp.A, "sleep 1")
        p = self.pipeline(s, k)
        self.fill(s, p, k)
        self.drive(p, lambda: self.lines(s, "cancelled") or not p.flight)
        self.assertEqual(self.lines(s, "resent"), [])
        self.assertEqual(self.numbers(s), [FIRST])
        self.assertEqual((s.reth.head, self.finals(s)[-1]), (HEAD_HASH, HEAD_HASH))

    def test_a_refusal_of_content_at_once_is_undone_at_two(self):
        self.check_refused_at_once(2)

    def test_a_refusal_of_content_at_once_is_undone_at_three(self):
        self.check_refused_at_once(3)

    def test_a_command_that_was_never_taken_is_undone(self):
        s = self.on(self.setup({}))
        s.ledger.reply_status, s.ledger.first_only = 429, True
        self.script(tp.A, "sleep 1")
        p = self.pipeline(s, 2)
        self.fill(s, p, 2)
        self.drive(p, lambda: self.lines(s, "cancelled"))
        self.assertEqual(self.lines(s, "resent"), [])
        self.assertEqual(self.numbers(s), [FIRST])

    def legs(self, k, **ledger):
        """The first block carries a payment leg whose parties are u::1 and v::1; the others carry plain transactions."""
        s = self.on(self.setup({ALICE: []}, terms=[tb.TERMS], **ledger))
        s.ledger.requests, s.ledger.tokens = list((tb.REQUEST,)), list((tb.TOKEN,))
        pay, plain = tx(ALICE, 0, price=9), tx(BOB, 0, price=5)
        s.reth.tx_legs[pay["hash"]] = [tb.PAY]
        s.reth.pool[ALICE] = [pay]
        s.ledger.confirm_timeout, s.ledger.first_only = "completion", True
        self.script(tp.A, "sleep 1")
        self.plain = plain
        return s, pay, plain

    def cut_legs(self, s, p, plain):
        """The first block (with the leg) is cut, and then a block with a plain transaction on top of it."""
        self.drive(p, lambda: len(self.lines(s, "cut")) == 1)
        s.reth.pool[BOB] = [plain]
        self.drive(p, lambda: len(self.lines(s, "cut")) == 2)

    def test_a_timeout_that_names_a_party_with_a_leg_in_the_block_holds_the_party_and_is_undone(self):
        s, pay, plain = self.legs(2)
        s.ledger.confirm_names = ["v::1"]
        p = self.pipeline(s, 2)
        self.cut_legs(s, p, plain)
        self.drive(p, lambda: self.lines(s, "cancelled") or self.lines(s, "resent") or len(self.committed()) >= 1)
        self.assertEqual(self.lines(s, "resent"), [])
        self.assertEqual(set(p.blame.until), {"v::1"})
        self.assertEqual(self.numbers(s), [FIRST])

    def test_a_timeout_that_names_nobody_in_a_block_with_a_leg_is_undone(self):
        s, pay, plain = self.legs(2)
        p = self.pipeline(s, 2)
        self.cut_legs(s, p, plain)
        self.drive(p, lambda: self.lines(s, "cancelled") or self.lines(s, "resent") or len(self.committed()) >= 1)
        self.assertEqual(self.lines(s, "resent"), [])
        self.assertEqual(self.numbers(s), [FIRST])

    def test_a_timeout_that_a_participant_wrote_is_undone(self):
        s = self.on(self.setup({}))
        s.ledger.confirm_timeout, s.ledger.confirm_reported, s.ledger.first_only = "completion", True, True
        self.script(tp.A, "sleep 1")
        p = self.pipeline(s, 2)
        self.fill(s, p, 2)
        self.drive(p, lambda: self.lines(s, "cancelled"))
        self.assertEqual(self.lines(s, "resent"), [])
        self.assertEqual(self.numbers(s), [FIRST])

    def held(self, names, k=2, later=False):
        """The first block carries a held deposit's leg (its sender is the only party of the leg); the mediator's timeout names `names`. `later`: the Advance
        gets no reply, and the failed completion is found by the next step (`land_timeout`)."""
        s = self.on(self.setup({ALICE: []}))
        s.cfg.held_deposits = True
        s.ledger.held, s.ledger.transfers = [th.HELD], [(th.INSTR, th.transfer(end=th.at(40000)))]
        s.ledger.tokens.append(tb.TOKEN)
        s.ledger.confirm_timeout, s.ledger.confirm_names, s.ledger.first_only = None if later else "completion", names, True
        s.ledger.late = later
        t = tx(ALICE, 0)
        s.reth.tx_legs[t["hash"]] = [th.CLAIM]
        s.reth.pool[ALICE] = [t]
        self.script(tp.A, "sleep 1")
        self.plain = tx(BOB, 0, price=5)
        self.held_tx = t
        return s, self.pipeline(s, k)

    def check_held_admin_undone(self, k):
        s, p = self.held([th.ADMIN], k)
        self.cut_legs(s, p, self.plain)
        self.drive(p, lambda: self.lines(s, "cancelled") or self.lines(s, "resent") or len(self.committed()) >= 1)
        self.assertEqual(self.lines(s, "resent"), [], "a timeout that names the admin of a held deposit's instrument holds the instrument: it is undone")
        self.assertEqual(self.numbers(s), [FIRST])
        self.assertEqual(p.blame.held_instruments(), {f"{th.ADMIN}/TKB": {"until": mock.ANY}})
        self.assertEqual(len(self.lines(s, "instrument_held")), 1)
        self.assertEqual((s.reth.head, self.finals(s)[-1]), (HEAD_HASH, HEAD_HASH))
        self.assertIn(self.held_tx["hash"], self.in_pool(s))

    def test_a_timeout_that_names_only_the_admin_of_a_held_deposits_instrument_holds_the_instrument_and_is_undone_at_two(self):
        self.check_held_admin_undone(2)

    def test_a_timeout_that_names_only_the_admin_of_a_held_deposits_instrument_holds_the_instrument_and_is_undone_at_three(self):
        self.check_held_admin_undone(3)

    def land_timeout(self, s, p):
        self.cut_legs(s, p, self.plain)
        self.drive(p, lambda: p.unresolved is not None)
        s.ledger.land(ok=False, status=s.ledger.timeout_status())
        s.ledger.late = False

    def test_a_timeout_that_names_only_the_admin_of_a_held_deposits_instrument_is_undone_when_found_later(self):
        s, p = self.held([th.ADMIN], later=True)
        self.land_timeout(s, p)
        self.step(p)
        self.assertEqual(self.lines(s, "resent"), [])
        self.assertEqual(len(self.lines(s, "instrument_held")), 1)
        self.assertEqual(self.numbers(s), [FIRST])
        self.assertEqual((s.reth.head, self.finals(s)[-1]), (HEAD_HASH, HEAD_HASH))

    def test_a_timeout_that_names_a_party_with_no_leg_and_not_the_admin_of_a_held_deposit_is_sent_again(self):
        s, p = self.held(["operator::1"])
        self.cut_legs(s, p, self.plain)
        self.drive(p, lambda: len(self.committed()) >= 2)
        self.assertEqual(self.numbers(s)[:2], [FIRST, FIRST])
        self.assertEqual(p.blame.held_instruments(), {})

    def test_a_block_with_legs_is_undone_when_the_second_look_is_off(self):
        s, pay, plain = self.legs(2)
        s.cfg.recheck_legs = False
        s.ledger.confirm_names = ["operator::1"]   # the chain's own party: sent again, but for the second look that is off
        p = self.pipeline(s, 2)
        self.cut_legs(s, p, plain)
        self.drive(p, lambda: self.lines(s, "cancelled") or self.lines(s, "resent") or len(self.committed()) >= 1)
        self.assertEqual(self.lines(s, "resent"), [])
        self.assertEqual(self.numbers(s), [FIRST])
        self.assertFalse(any(i.endswith("-r1") for i in self.ids(s)))
        self.assertEqual((s.reth.head, self.finals(s)[-1]), (HEAD_HASH, HEAD_HASH))
        self.assertIn(pay["hash"], self.in_pool(s))

    def test_a_block_with_no_leg_is_sent_again_when_the_second_look_is_off(self):
        s, p = self.answered_timeout(2)
        s.cfg.recheck_legs = False
        self.check_resent(s, p, 2, "completion")

    def test_a_second_send_with_no_reply_and_a_failed_completion_is_booked_as_committed_when_the_head_is_the_block(self):
        s, p = self.found_timeout(2)
        s.ledger.late = True
        self.step(p)
        self.drive(p, lambda: len(s.ledger.submitted) == 2)
        self.drive(p, lambda: p.unresolved is not None)
        # the first command committed after all (Canton's head is the block); the second one gets no reply, and then its failed completion
        s.ledger.advance(bytes.fromhex(self.arguments(s)[1]["headerHex"]), b.Ledger(s.cfg).head()["contractId"])
        s.ledger.land(ok=False, status=s.ledger.timeout_status())
        s.ledger.late = False
        self.step(p)
        self.assertNotIn("error", self.reports[-1])
        self.assertEqual([(x["resolved"], x["number"]) for x in self.reports if x.get("resolved")], [("committed", FIRST)])
        self.assertIsNone(p.unresolved)
        self.assertEqual(self.in_pool(s), set())
        self.assertNotIn(HEAD_HASH, self.moves(s)[1:], "reth is never moved below a block that committed")
        self.assertEqual(self.lines(s, "cancelled"), [])
        self.drive(p, lambda: not p.flight and p.unresolved is None and int(s.ledger.head["headNumber"]) >= FIRST + 1)   # block N+1 goes on top of it
        self.assertEqual(self.numbers(s), [FIRST, FIRST, FIRST + 1])
        self.assertEqual((s.reth.head, self.finals(s)[-1]), (self.canton_head(s),) * 2)

    def test_resolve_unknown_books_a_failed_completion_whose_head_is_the_block_without_an_update_id(self):
        s, p = self.found_timeout(2)
        s.ledger.advance(bytes.fromhex(self.arguments(s)[0]["headerHex"]), b.Ledger(s.cfg).head()["contractId"])
        self.step(p)
        self.assertNotIn("error", self.reports[-1])
        self.assertEqual([(x["resolved"], x["number"]) for x in self.reports if x.get("resolved")], [("committed", FIRST)])

    def check_held_transfer_ends(self, later, k):
        s, p = self.held(["operator::1"], k, later=later)   # a timeout that names the chain's own party: sent again
        if later:
            self.land_timeout(s, p)
            self.step(p)
        else:
            self.cut_legs(s, p, self.plain)
            self.until_decided(s, p)
        self.assertEqual(self.numbers(s), [FIRST])
        entry = p.flight[0]
        self.assertEqual(entry.state, b.PROVEN)
        self.assertTrue(entry.built.held_legs)
        entry.built = dataclasses.replace(entry.built, held_legs=[dataclasses.replace(h, end=b.utcnow() + timedelta(seconds=10)) for h in entry.built.held_legs])   # its transfer ends less than a minute from now
        self.step(p)
        self.assertIn("ends less than", self.reports[-1]["error"])
        self.assertEqual(self.numbers(s), [FIRST], "nothing was sent the second time")
        self.assertEqual(p.flight, [])
        self.assertEqual((s.reth.head, self.finals(s)[-1]), (HEAD_HASH, HEAD_HASH))
        self.assertIn(self.held_tx["hash"], self.in_pool(s))
        self.assertEqual(set(p.blame.until), {th.SENDER}, "the sender picks the end of its transfer: it is held, as for a first send")
        self.assertFalse(b.unresolved_path(s.cfg).exists())

    def test_a_held_deposits_transfer_that_ends_within_a_minute_is_undone_at_the_second_look_at_two(self):
        self.check_held_transfer_ends(False, 2)

    def test_a_held_deposits_transfer_that_ends_within_a_minute_is_undone_at_the_second_look_at_three(self):
        self.check_held_transfer_ends(False, 3)

    def test_a_held_deposits_transfer_that_ends_within_a_minute_is_undone_at_the_second_look_after_a_timeout_found_later(self):
        self.check_held_transfer_ends(True, 2)

    def head_moved(self, s, how):
        """Canton's head as read after the first Advance: another block, or the same block on another chain contract."""
        real = b.Ledger.head
        def head(ledger):
            found = real(ledger)
            if not s.ledger.submitted:
                return found
            return {**found, "headHash": "cd" * 32, "headNumber": str(FIRST + 5)} if how == "block" else {**found, "contractId": "another-chain-contract"}
        patch = mock.patch.object(b.Ledger, "head", head)
        patch.start()
        self.addCleanup(patch.stop)

    def test_a_head_that_is_not_the_parent_is_undone_when_the_timeout_comes_with_the_reply(self):
        s, p = self.answered_timeout(2, fill=False)
        self.head_moved(s, "block")
        s.reth.pool[ALICE] = [tx(ALICE, 0)]
        self.drive(p, lambda: self.reports and self.reports[0].get("committed") is False)
        self.assertEqual(self.lines(s, "resent"), [])
        self.assertEqual(self.numbers(s), [FIRST])
        self.assertEqual((s.reth.head, self.finals(s)[-1]), (HEAD_HASH, HEAD_HASH))
        self.assertIn(tx(ALICE, 0)["hash"], self.in_pool(s))

    def test_a_chain_contract_that_was_replaced_is_undone_when_the_timeout_comes_with_the_reply(self):
        s, p = self.answered_timeout(2, fill=False)
        self.head_moved(s, "contract")
        self.fill(s, p, 2)
        self.drive(p, lambda: self.lines(s, "cancelled"))
        self.assertEqual(self.lines(s, "resent"), [])
        self.assertEqual(self.numbers(s), [FIRST])
        self.assertEqual((s.reth.head, self.finals(s)[-1]), (HEAD_HASH, HEAD_HASH))

    def test_a_chain_contract_that_was_replaced_is_undone_when_the_timeout_is_found_later(self):
        s, p = self.found_timeout(2)
        self.head_moved(s, "contract")
        self.step(p)
        self.assertEqual([(x["resolved"], x["number"]) for x in self.reports if x.get("resolved")], [("not committed", FIRST)])
        self.check_undone(s, p, 2)

    def test_a_head_that_is_not_the_parent_moves_nothing_when_the_timeout_is_found_later(self):
        s, p = self.found_timeout(2)
        known = p.flight[0].hash
        real = b.Ledger.head
        before = len(s.reth.engine_calls)
        with mock.patch.object(b.Ledger, "head", lambda l: {**real(l), "headHash": known[2:], "headNumber": FIRST + 3}):
            self.step(p)
        self.assertEqual(len(s.reth.engine_calls), before, "reth does not move")
        self.assertIsNotNone(p.unresolved)
        self.assertEqual(self.lines(s, "resent"), [])

    def decided(self, k, how):
        """The producer has decided to send the block again and has not sent it."""
        if how == "answer":
            s, p = self.answered_timeout(k)
            self.until_decided(s, p)
        else:
            s, p = self.found_timeout(k)
            self.step(p)
        self.assertEqual(self.numbers(s), [FIRST])
        self.assertEqual(p.flight[0].state, b.PROVEN)
        return s, p

    def check_second_look_fails(self, how, k):
        s, p = self.decided(k, how)
        entry = p.flight[0]
        entry.built = dataclasses.replace(entry.built, deposit_deadline=b.utcnow() + timedelta(seconds=10))   # a deposit that ends less than a minute from now
        self.step(p)
        self.assertIn("can be settled until", self.reports[-1]["error"])
        self.assertEqual(self.numbers(s), [FIRST], "nothing was sent the second time")
        self.assertEqual(p.flight, [])
        self.assertEqual((s.reth.head, self.finals(s)[-1]), (HEAD_HASH, HEAD_HASH))
        self.assertTrue(self.hashes(k) <= self.in_pool(s))
        self.assertEqual([(x["attempt"], x["depends_on"]) for x in self.lines(s, "cancelled")], [(i, 1) for i in range(2, k + 1)])
        closed = [x for x in self.lines_in_order(s) if x.get("attempt") == 1 and x["event"] in ("answered", "resolved")]
        self.assertTrue(closed[-1].get("outcome") in ("failed", "not committed"), closed)   # the explorer puts the transactions back
        self.assertFalse(b.unresolved_path(s.cfg).exists())

    def test_a_deposit_that_ends_within_a_minute_is_undone_at_the_second_look_at_two(self):
        self.check_second_look_fails("answer", 2)

    def test_a_deposit_that_ends_within_a_minute_is_undone_at_the_second_look_at_three(self):
        self.check_second_look_fails("answer", 3)

    def test_a_deposit_that_ends_within_a_minute_is_undone_at_the_second_look_after_a_timeout_found_later(self):
        self.check_second_look_fails("completion", 2)

    def test_a_leg_that_is_gone_is_undone_at_the_second_look(self):
        s, pay, plain = self.legs(2)
        s.ledger.confirm_names = ["operator::1"]
        p = self.pipeline(s, 2)
        self.cut_legs(s, p, plain)
        self.until_decided(s, p)
        s.ledger.requests, s.ledger.terms = [], []   # the leg's contracts are archived
        entry = p.flight[0]
        entry.built = dataclasses.replace(entry.built, matched_at=-1000.0)   # more than the second look's interval has passed
        self.assertTrue(entry.built.events)
        self.step(p)
        self.assertIn("has no Canton side now", self.reports[-1]["error"])
        self.assertEqual(self.numbers(s), [FIRST])
        self.assertEqual(p.flight, [])
        self.assertIn(pay["hash"], self.in_pool(s))

    def check_failed_resend(self, how, k):
        if how == "answer":
            s, p = self.answered_timeout(k)
            s.ledger.first_only = False   # the second send times out too
            self.drive(p, lambda: self.lines(s, "cancelled"))
        else:
            s, p = self.found_timeout(k)
            s.ledger.late = True
            self.step(p)
            self.drive(p, lambda: len(s.ledger.submitted) == 2)
            self.assertIsNotNone(self.status().get("submitting") or p.unresolved or p.sending)
            self.drive(p, lambda: p.unresolved is not None)
            s.ledger.land(ok=False, status=s.ledger.timeout_status())
            s.ledger.late = False
            self.step(p)
        ids = self.ids(s)
        self.assertEqual(self.numbers(s), [FIRST, FIRST], "never a third send")
        self.assertTrue(ids[1].endswith("-r1") and not any(x.endswith("-r2") for x in ids))
        self.assertEqual(len(self.lines(s, "resent")), 1)
        self.assertEqual((s.reth.head, self.finals(s)[-1]), (HEAD_HASH, HEAD_HASH))
        self.assertTrue(self.hashes(k) <= self.in_pool(s))
        self.assertEqual([(x["attempt"], x["depends_on"]) for x in self.lines(s, "cancelled")], [(i, 1) for i in range(2, k + 1)])
        self.assertEqual(p.flight, [])
        self.assertFalse(b.unresolved_path(s.cfg).exists())
        s.ledger.confirm_timeout = None
        self.drive(p, lambda: int(s.ledger.head["headNumber"]) >= FIRST)   # the transactions go in a new block at the same height
        self.assertEqual(len(self.lines(s, "resent")), 1, "and that one is sent once")

    def test_a_second_timeout_is_undone_with_no_third_send_when_it_comes_with_the_reply_at_two(self):
        self.check_failed_resend("answer", 2)

    def test_a_second_timeout_is_undone_with_no_third_send_when_it_comes_with_the_reply_at_three(self):
        self.check_failed_resend("answer", 3)

    def test_a_second_timeout_is_undone_with_no_third_send_when_it_is_found_later(self):
        self.check_failed_resend("completion", 2)

    def test_a_second_timeout_is_undone_with_no_third_send_when_it_is_found_later_at_three(self):
        self.check_failed_resend("completion", 3)

    def check_crash(self, how, k):
        s, p = self.decided(k, how)
        later = self.producer(s, max_in_flight=k)   # the new process: nothing is known but the files
        s.ledger.confirm_timeout = None
        before = len(self.moves(s))
        self.step(later)
        self.assertEqual(self.moves(s)[before], HEAD_HASH, "reth goes to Canton's head first")
        self.assertEqual(sorted(x["attempt"] for x in self.lines(s, "resolved") if x["outcome"] == "restarted"), list(range(1, k + 1)))
        self.assertFalse(b.unresolved_path(s.cfg).exists())
        self.drive(later, lambda: len(self.committed()) >= 1)   # the transactions are cut again, on Canton's head
        self.assertEqual(self.committed()[0], FIRST)
        self.assertFalse(any(i.endswith("-r1") for i in self.ids(s)), "the block is not sent again by the new process")

    def test_a_crash_between_the_decision_and_the_second_send_is_undone_at_the_restart_at_two(self):
        self.check_crash("answer", 2)

    def test_a_crash_between_the_decision_and_the_second_send_is_undone_at_the_restart_at_three(self):
        self.check_crash("answer", 3)

    def test_a_crash_after_a_timeout_found_later_is_undone_at_the_restart(self):
        self.check_crash("completion", 2)

    def test_a_second_send_that_is_refused_with_the_contract_gone_while_the_head_is_the_block_is_booked_as_committed(self):
        s, p = self.answered_timeout(2)
        real = b.Ledger.advance
        def advance(ledger, chain, argument, command_id=None, disclosed=None):
            if not (command_id or "").endswith("-r1"):
                return real(ledger, chain, argument, command_id, disclosed)
            # the first command committed after all (its head is the block); the new command finds the contract gone
            s.ledger.advance(bytes.fromhex(argument["headerHex"]), chain["contractId"])
            body = json.dumps({"code": "CONTRACT_NOT_FOUND", "cause": f"Contract could not be found: {chain['contractId']}"}).encode()
            raise urllib.error.HTTPError("http://ledger", 404, "not found", {}, io.BytesIO(body))
        with mock.patch.object(b.Ledger, "advance", advance):
            self.finish(s, p, 2)
        self.assertEqual(self.lines(s, "cancelled"), [])
        self.assertEqual(self.in_pool(s), set())
        self.assertNotIn(HEAD_HASH, self.moves(s)[1:], "reth is never moved below a block that committed")
        self.assertEqual([x["outcome"] for x in self.lines_of(s, "answered", 1)][-1], "committed")
        self.assertEqual((s.reth.head, self.finals(s)[-1]), (self.canton_head(s),) * 2)

    def test_a_second_send_that_is_refused_for_its_content_is_undone(self):
        s, p = self.answered_timeout(2)
        real = b.Ledger.advance
        def advance(ledger, chain, argument, command_id=None, disclosed=None):
            if not (command_id or "").endswith("-r1"):
                return real(ledger, chain, argument, command_id, disclosed)
            body = json.dumps({"code": "INTERPRETATION_ERROR", "cause": "the block's parent is not the chain's head"}).encode()
            raise urllib.error.HTTPError("http://ledger", 409, "conflict", {}, io.BytesIO(body))
        with mock.patch.object(b.Ledger, "advance", advance):
            self.drive(p, lambda: self.lines(s, "cancelled"))
        self.assertEqual(self.numbers(s), [FIRST])
        self.assertEqual(len(self.lines(s, "resent")), 1)
        self.assertEqual((s.reth.head, self.finals(s)[-1]), (HEAD_HASH, HEAD_HASH))
        self.assertTrue(self.hashes(2) <= self.in_pool(s))


class Documented(unittest.TestCase):
    def test_the_readme_names_the_setting_and_the_line(self):
        readme = (HERE.parent / "README.md").read_text()
        row = next((x for x in readme.splitlines() if x.startswith("| `CZE_RESEND_AFTER_TIMEOUT`")), "")
        self.assertIn("off by default", row.lower())
        line = next((x for x in readme.splitlines() if x.startswith("| `resent`")), "")
        for field in ("number", "command_id", "via"):
            self.assertIn(field, line)


if __name__ == "__main__":
    unittest.main()
