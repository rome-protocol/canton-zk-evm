"""The held-deposit leg (Daml 0.8.0, the atomic entry design, the builder): a transfer to the gateway that the gateway noted (`HeldDeposit`) and did not accept is
settled by a `HeldLeg`, which accepts the pending transfer inside `Advance`. A receipt is tried first, one transfer goes into one leg of a block. The sender is held
for a take-back (by the choice that archived the transfer, read from the transaction's events) and for a transfer that ends while its block is proven; Rome's own reject
and an admin's update hold nobody. An instrument is held when its admin's participant times out and when two different senders' accepts are refused, for the flat
cool-down each time. The admin is under the hosting rule (Canton Coin's excepted), held instruments are in the status file, and the leg check answers for held deposits.
Against the same fakes as test_builder.py. Run: python3 -m unittest discover -s builder/tests"""
import json, os, sys, unittest
from datetime import datetime, timedelta, timezone
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent))
import builder as b
import test_builder as tb
import test_choice_context as tcc
import test_confirmers as tc
import test_leg_check as lc
import test_path_a_legs as pa
import test_pins as tpins
import test_producer as tp
from fakes import DEPOSIT, Leg

PAYEE, WTKB, UNIT, named = tb.PAYEE, tb.WTKB, tb.UNIT, tb.named
SENDER, LABEL, INSTR = "s::1", "lbl-1", "ti-1"
RID = b.deposit_id_of(SENDER, LABEL)
HELD = ("held-1", {**named, "gateway": "gw", "gatewayToken": "tok-1", "instruction": INSTR, "sender": SENDER, "depositId": RID, "label": LABEL, "recipient": PAYEE, "amount": "10.0"})
CLAIM = Leg(DEPOSIT, RID, WTKB, PAYEE, 10 * UNIT)
WITHDRAW, REJECT, UPDATE = "TransferInstruction_Withdraw", "TransferInstruction_Reject", "TransferInstruction_Update"
ADMIN = tb.TKB["admin"]
GONE = "CONTRACT_NOT_FOUND(11,0): Contract could not be found with id {}"
# The settle choice's sentence as Canton writes it: Daml's `show` of a ContractId is "<contract-id>" on a ledger, so the text never carries the transfer's id.
NOT_DONE = ("DAML_INTERPRETATION_ERROR(9,abcd1234): Interpretation error: Error: Unhandled Daml exception: DA.Exception.GeneralError:GeneralError@deadbeef"
            '{ message = "the accept of the transfer <contract-id> did not complete the transfer" }')
INACTIVE = "LOCAL_VERDICT_INACTIVE_CONTRACTS(2,abcd1234): Rejected transaction is referring to inactive contracts [{}]"
DROP = "HeldDeposit_Drop"


def at(seconds: float) -> str:
    """The Ledger API's text of the time `seconds` from now."""
    return (datetime.now(timezone.utc) + timedelta(seconds=seconds)).strftime("%Y-%m-%dT%H:%M:%S.%fZ")


def transfer(end: str = "2999-01-01T00:00:00Z", **over) -> dict:
    """The TransferInstruction interface's view of a transfer to the gateway that waits for it."""
    leg = {"sender": SENDER, "receiver": "gw", "amount": "10.0", "instrumentId": tb.TKB, "requestedAt": "2026-01-01T00:00:00Z", "executeBefore": end,
           "inputHoldingCids": [], "meta": {"values": {}}}
    return {"originalInstructionCid": None, "transfer": {**leg, **over}, "status": {"tag": "TransferPendingReceiverAcceptance", "value": {}}, "meta": {"values": {}}}


def second(n: int = 2) -> tuple:
    """Another sender's held deposit, transfer and claim: (held, instruction, view, leg)."""
    sender, label = f"s::{n}", f"lbl-{n}"
    rid = b.deposit_id_of(sender, label)
    held = (f"held-{n}", {**HELD[1], "instruction": f"ti-{n}", "sender": sender, "depositId": rid, "label": label})
    return held, f"ti-{n}", transfer(sender=sender), Leg(DEPOSIT, rid, WTKB, PAYEE, 10 * UNIT)


class Held(tb.LegCase):
    def setup_held(self, leg=CLAIM, held=(HELD,), transfers=None, registered=(tb.TOKEN,), on=True, **k):
        s = self.setup({tb.ALICE: []}, **k)
        s.cfg.held_deposits = on
        s.ledger.held = list(held)
        s.ledger.transfers = [(INSTR, transfer())] if transfers is None else list(transfers)
        s.ledger.tokens.extend(registered)
        t = self.leg_tx(s, leg)
        s.reth.pool[tb.ALICE] = [t]
        return s, t

    def event(self, leg=CLAIM, tx="aa"):
        return b.LegEvent(leg.kind, leg.id, leg.token, leg.account, leg.amount, leg.party, tx)

    def canton(self, s, **k):
        return b.Canton(b.Ledger(s.cfg), s.ledger.chain_args(), b.utcnow(), **k)


class Legs(Held):
    def test_a_deposit_with_a_held_deposit_is_a_held_leg_and_asks_for_no_allocation(self):
        s, t = self.setup_held()
        result = self.build(s)
        self.assertEqual(self.attached(s, "HeldLeg"), {"held": "held-1"})
        self.assertEqual((result["legs"], result["leftOut"]), (1, []))
        self.assertTrue(all("Allocation" not in q for q in map(str, s.ledger.queries)))

    def test_with_the_switch_off_nothing_of_it_is_read_and_the_deposit_is_left_out(self):
        s, t = self.setup_held(on=False)
        self.assert_left_out(s, t, "no deposit request or receipt")
        self.assertFalse(any("HeldDeposit" in str(q) or "TransferInstruction" in str(q) for q in s.ledger.queries))

    def test_the_switch_is_off_by_default_and_has_a_flag_and_a_setting(self):
        self.assertIs(b.Config.__dataclass_fields__["held_deposits"].default, False)
        off, on = b.parser().parse_args(["run"]), b.parser().parse_args(["run", "--held-deposits"])
        self.assertEqual((off.held_deposits, on.held_deposits), (False, True))
        with mock.patch.dict("os.environ", {"CZE_HELD_DEPOSITS": "1"}):
            self.assertTrue(b.parser().parse_args(["run"]).held_deposits)

    def test_a_participant_without_0_8_0_has_no_held_deposits_and_the_other_ways_go_on(self):
        s, t = self.setup_held(leg=tb.DEP, held=[])
        s.ledger.no_080 = True
        s.ledger.requests = [tb.REQUEST]
        self.build(s)
        self.assertEqual(self.attached(s, "DepositLeg")["request"], "req-1")

    def test_a_receipt_of_the_same_id_is_tried_first_and_the_held_deposit_is_used_when_it_does_not_fit(self):
        s, t = self.setup_held()
        s.cfg.receipts = True
        s.ledger.receipts = [pa.RECEIPT]
        self.build(s)
        self.assertEqual(self.attached(s, "ReceiptLeg"), {"receipt": "rcpt-1"})
        s, t = self.setup_held()
        s.cfg.receipts = True
        s.ledger.receipts = [("rcpt-1", {**pa.RECEIPT[1], "amount": "9.0"})]
        self.build(s)
        self.assertEqual(self.attached(s, "HeldLeg"), {"held": "held-1"})

    def test_a_held_deposit_is_used_before_a_request_of_the_same_id(self):
        s, t = self.setup_held()
        s.ledger.requests = [("req-9", {**tb.REQUEST[1], "depositId": RID, "label": LABEL, "depositor": SENDER})]
        self.build(s)
        self.assertEqual(self.attached(s, "HeldLeg"), {"held": "held-1"})

    def test_a_held_deposit_that_does_not_fit_leaves_the_request_way_open(self):
        s, t = self.setup_held(leg=tb.DEP, held=[("held-1", {**HELD[1], "depositId": tb.DEP_ID, "amount": "9.0"})])
        s.ledger.requests = [tb.REQUEST]
        self.build(s)
        self.assertEqual(self.attached(s, "DepositLeg")["request"], "req-1")

    def test_a_held_deposit_that_does_not_fit_leaves_the_deposit_out(self):
        for what, held_over, view, words in (
                ("token", {"gatewayToken": "tok-2"}, None, "another token"),
                ("amount", {"amount": "9.0"}, None, "amount is not the amount claimed"),
                ("recipient", {"recipient": tb.OTHER}, None, "no deposit request or receipt"),
                ("chain", {"chainId": "1"}, None, "no deposit request or receipt"),
                ("gateway", {"gateway": "other"}, None, "no deposit request or receipt"),
                ("transfer amount", {}, transfer(amount="9.0"), "another amount"),
                ("transfer sender", {}, transfer(sender="s::9"), "another sender"),
                ("transfer instrument", {}, transfer(instrumentId=tb.TKC), "another instrument"),
                ("transfer receiver", {}, transfer(receiver="other"), "not to the gateway")):
            with self.subTest(what):
                s, t = self.setup_held(held=[("held-1", {**HELD[1], **held_over})], transfers=[(INSTR, view)] if view else None, registered=[tb.TOKEN, tb.TOKEN_C])
                self.assert_left_out(s, t, words)

    def test_a_transfer_that_does_not_wait_for_its_receiver_leaves_the_deposit_out(self):
        for status in ({"tag": "TransferPendingInternalWorkflow", "value": {"pendingActions": {"map": []}}}, {"tag": "TransferPendingReceiverAcceptance", "value": {}, "x": 1}):
            pending = status["tag"] == "TransferPendingReceiverAcceptance"
            with self.subTest(status["tag"]):
                s, t = self.setup_held(transfers=[(INSTR, {**transfer(), "status": status})])
                if pending:
                    self.build(s)
                else:
                    self.assert_left_out(s, t, "not waiting for its receiver")

    def test_a_transfer_that_is_gone_or_not_visible_leaves_the_deposit_out_and_the_block_is_made(self):
        s, t = self.setup_held(transfers=[])
        result = self.assert_left_out(s, t, "the held deposit's transfer")
        self.assertIn("not active", result["leftOut"][0]["reason"])
        self.assertEqual(s.ledger.ended_reads, [])   # at the cut nothing asks why: a take-back before the block is the hold mode's to answer

    def test_a_transfer_the_participant_shows_no_view_of_leaves_the_deposit_out(self):
        s, t = self.setup_held(transfers=[(INSTR, None)])
        self.assert_left_out(s, t, "no view of the transfer")

    def test_a_list_of_transfers_that_cannot_be_read_leaves_the_deposit_out_as_unread(self):
        s, t = self.setup_held()
        s.ledger.list_failure = {"TransferInstruction": 500}
        self.assert_left_out(s, t, "cannot be read")

    def test_one_transfer_goes_into_one_leg_of_a_block(self):
        s, t = self.setup_held()
        legs, missing = b.match_legs(self.canton(s), [self.event(tx="aa"), self.event(tx="bb")])
        self.assertEqual([x["tag"] for x in legs], ["HeldLeg"])
        self.assertEqual(len(missing), 1)
        self.assertIn("same transfer", str(missing[0][1]))

    def test_two_held_deposits_on_one_transfer_settle_once(self):
        twin = ("held-2", {**HELD[1]})
        s, t = self.setup_held(held=[HELD, twin])
        legs, missing = b.match_legs(self.canton(s), [self.event()])
        self.assertEqual([x["value"]["held"] for x in legs], ["held-1"])

    def test_a_transfer_that_ends_inside_the_settle_margin_is_left_out_and_one_beyond_it_is_taken(self):
        now = datetime(2030, 1, 1, tzinfo=timezone.utc)
        for seconds, legs in ((299, 0), (301, 1)):
            with self.subTest(seconds):
                s, t = self.setup_held(transfers=[(INSTR, transfer(end=(now + timedelta(seconds=seconds)).strftime("%Y-%m-%dT%H:%M:%SZ")))])
                with mock.patch.object(b, "utcnow", lambda: now):
                    result = b.build_block(s.cfg)
                self.assertEqual(result["legs"], legs)
                if not legs:
                    self.assertIn("ends", result["leftOut"][0]["reason"])

    def test_a_transfer_end_that_cannot_be_read_leaves_the_deposit_out(self):
        s, t = self.setup_held(transfers=[(INSTR, transfer(end="tomorrow"))])
        self.assert_left_out(s, t, "end")

    def test_a_pinned_instrument_goes_only_to_its_gate(self):
        s, t = self.setup_held()
        s.ledger.chain_extra = {"pins": [tpins.PIN]}
        self.assert_left_out(s, t, "pinned", tpins.GATE)
        gate = Leg(DEPOSIT, RID, WTKB, tpins.GATE, 10 * UNIT)
        s, t = self.setup_held(leg=gate, held=[("held-1", {**HELD[1], "recipient": tpins.GATE})])
        s.ledger.chain_extra = {"pins": [tpins.PIN]}
        self.build(s)
        self.assertEqual(self.attached(s, "HeldLeg"), {"held": "held-1"})

    def test_a_canton_coin_floor_applies_as_for_a_request(self):
        s, t = self.setup_held()
        stub = SimpleNamespace(covers=lambda admin: admin == ADMIN, floor=lambda admin: 11 * UNIT)
        legs, missing = b.match_legs(self.canton(s, expiry=stub), [self.event()])
        self.assertEqual((legs, [str(r) for _, r in missing]), ([], ["Canton Coin deposits must be at least 11.0 CC."]))

    def test_the_senders_participant_must_confirm_so_the_leg_names_its_sender(self):
        s, t = self.setup_held()
        canton = self.canton(s)
        legs, missing = b.match_legs(canton, [self.event()])
        self.assertEqual(canton.leg_parties[id(legs[0])], (SENDER,))
        self.assertEqual(canton.leg_owned[id(legs[0])], ())   # the held deposit is Rome's own: a refusal that names it holds no one by the generic rule


class CustodyPlan(unittest.TestCase):
    def test_a_held_leg_is_a_deposit_for_the_custody_check_of_an_expiring_instrument(self):
        instrument = {"admin": "adm", "id": "TKB"}

        class Canton:
            expiry = SimpleNamespace(covers=lambda admin: admin == "adm")

            def token(self, event):
                return {"instrumentId": instrument}
        events = [SimpleNamespace(amount=5), SimpleNamespace(amount=3)]
        legs = [{"tag": "HeldLeg", "value": {}}, {"tag": "WithdrawalLeg", "value": {}}]
        self.assertEqual(b.custody_plan(Canton(), events, legs), [{"instrument": instrument, "withdrawn": 3, "deposits": 5}])


class Context(Held):
    """The coin's registry gives the choice context of the accept, and the contracts it names go with the Advance."""

    def setUp(self):
        super().setUp()
        b.REGISTRY_DOWN.clear()

    def test_the_accept_gets_the_registrys_context_and_its_contracts_are_disclosed(self):
        s, t = self.setup_held()
        r = tcc.Registry(answer=tcc.ANSWER)
        self.addCleanup(r.close)
        s.cfg.registries = {ADMIN: r.url}
        self.build(s)
        self.assertEqual(self.attached(s, "HeldLeg"), {"held": "held-1", "choiceContext": tcc.VALUES})
        self.assertEqual(r.asked, [("/registry/transfer-instruction/v1/ti-1/choice-contexts/accept", {"meta": {}, "excludeDebugFields": True}, None)])
        self.assertEqual(s.ledger.submitted[0].get("disclosedContracts"), [tcc.ROUND, tcc.RULES])

    def test_a_registry_that_does_not_answer_leaves_the_deposit_out(self):
        s, t = self.setup_held()
        r = tcc.Registry(status=500)
        self.addCleanup(r.close)
        s.cfg.registries = {ADMIN: r.url}
        self.assert_left_out(s, t, "token registry")

    def test_an_instrument_with_no_registry_gets_no_context_and_no_request(self):
        s, t = self.setup_held()
        self.build(s)
        self.assertEqual(self.attached(s, "HeldLeg"), {"held": "held-1"})


class Hosting(Held):
    """The hosting rule covers the sender and the instrument's admin, except Canton Coin's."""

    def listed(self, s, hosted):
        s.cfg.hosted_on = (tc.ROME,)
        s.cfg.hosting = b.Hosting(s.cfg, s.cfg.hosted_on)
        s.ledger.hosting = tc.everyone_on_rome(*hosted)

    def test_a_sender_that_is_not_hosted_on_a_listed_participant_is_left_out(self):
        s, t = self.setup_held()
        self.listed(s, [ADMIN])
        self.assert_left_out(s, t, "not hosted", SENDER)

    def test_an_admin_that_is_not_hosted_on_a_listed_participant_is_left_out(self):
        s, t = self.setup_held()
        self.listed(s, [SENDER])
        self.assert_left_out(s, t, "not hosted", ADMIN)

    def test_a_sender_and_an_admin_that_are_hosted_go_in(self):
        s, t = self.setup_held()
        self.listed(s, [SENDER, ADMIN])
        self.build(s)
        self.assertEqual(self.attached(s, "HeldLeg"), {"held": "held-1"})

    def test_canton_coins_admin_is_not_asked(self):
        s, t = self.setup_held()
        self.listed(s, [SENDER])
        s.cfg.expiring = (ADMIN,)
        stub = SimpleNamespace(covers=lambda admin: admin == ADMIN, floor=lambda admin: 1)
        canton = self.canton(s, hosting=s.cfg.hosting, expiry=stub)
        legs, missing = b.match_legs(canton, [self.event()])
        self.assertEqual(([x["tag"] for x in legs], missing), (["HeldLeg"], []))
        self.assertNotIn((ADMIN, tc.ROME), s.ledger.hosting_asked)

    def test_a_held_back_sender_is_left_out_with_the_reason(self):
        s, t = self.setup_held()
        s.cfg.blame = b.PartyBlame(cooldown=600, clock=lambda: 1_000.0)
        s.cfg.blame.hold([SENDER])
        result = self.assert_left_out(s, t, "held back")
        self.assertIn(SENDER, result["leftOut"][0]["reason"])


class Instruments(Held):
    """A held instrument is flat: 600 s each time. Its held-deposit legs wait, whoever sends."""

    def blame(self):
        now = [1_000.0]
        return b.PartyBlame(cooldown=600, clock=lambda: now[0]), now

    def test_a_held_instrument_leaves_its_held_deposits_out_until_the_hold_ends(self):
        s, t = self.setup_held()
        s.cfg.blame, now = self.blame()
        self.assertTrue(s.cfg.blame.hold_instrument((ADMIN, "TKB")))
        result = self.assert_left_out(s, t, "held back")
        self.assertIn("TKB", result["leftOut"][0]["reason"])
        self.assertIsInstance(result["leftOut"][0]["reason"], b.Waiting)
        now[0] += 601
        s, t = self.setup_held()
        s.cfg.blame = b.PartyBlame(cooldown=600, clock=lambda: now[0])
        self.build(s)

    def test_the_hold_is_the_cool_down_each_time_and_does_not_double(self):
        blame, now = self.blame()
        for _ in range(4):
            self.assertTrue(blame.hold_instrument((ADMIN, "TKB")))
            self.assertEqual(blame.instruments[(ADMIN, "TKB")], now[0] + 600)
            now[0] += 601
            self.assertEqual(blame.held_instruments(), {})

    def test_an_instrument_that_is_held_is_not_held_again_by_a_second_call(self):
        blame, now = self.blame()
        self.assertTrue(blame.hold_instrument((ADMIN, "TKB")))
        now[0] += 100
        self.assertFalse(blame.hold_instrument((ADMIN, "TKB")))
        self.assertEqual(blame.instruments[(ADMIN, "TKB")], 1_000.0 + 600)

    def test_the_object_is_keyed_by_admin_and_instrument_and_gives_the_end(self):
        blame, now = self.blame()
        blame.hold_instrument((ADMIN, "TKB"))
        self.assertEqual(blame.held_instruments(), {f"{ADMIN}/TKB": {"until": b.iso(1_600.0)}})

    def test_the_accepts_of_two_different_senders_hold_the_instrument_and_one_sender_twice_does_not(self):
        blame, now = self.blame()
        key = (ADMIN, "TKB")
        self.assertFalse(blame.accept_refused(key, "s::1"))
        self.assertFalse(blame.accept_refused(key, "s::1"))
        self.assertEqual(blame.held_instruments(), {})
        self.assertTrue(blame.accept_refused(key, "s::2"))
        self.assertEqual(blame.instruments[key], now[0] + 600)

    def test_two_refused_accepts_further_apart_than_one_cool_down_hold_no_instrument(self):
        blame, now = self.blame()
        key = (ADMIN, "TKB")
        blame.accept_refused(key, "s::1")
        now[0] += 601
        self.assertFalse(blame.accept_refused(key, "s::2"))
        self.assertEqual(blame.held_instruments(), {})

    def test_the_hold_is_per_instrument(self):
        blame, now = self.blame()
        blame.accept_refused((ADMIN, "TKB"), "s::1")
        self.assertFalse(blame.accept_refused((ADMIN, "TKC"), "s::2"))


class Check(Held):
    """The leg check answers for held deposits with the same finder as a block."""

    def setup_check(self, **k):
        s, t = self.setup_held(**k)
        s.reth.tx_legs.clear()
        s.reth.trace_legs[lc.TO] = [CLAIM]
        return s

    def test_a_claim_with_its_held_deposit_is_ok(self):
        self.assertEqual(b.leg_check(self.setup_check().cfg, lc.CALL), {"ok": True})

    def test_a_claim_whose_transfer_is_gone_is_refused_with_the_reason(self):
        s = self.setup_check(transfers=[])
        result = b.leg_check(s.cfg, lc.CALL)
        self.assertIs(result["ok"], False)
        self.assertIn("the held deposit's transfer", result["reason"])

    def test_a_claim_whose_transfer_ends_inside_the_margin_is_refused(self):
        s = self.setup_check(transfers=[(INSTR, transfer(end=at(100)))])
        result = b.leg_check(s.cfg, lc.CALL)
        self.assertIs(result["ok"], False)
        self.assertIn("ends", result["reason"])

    def test_a_sender_that_is_not_hosted_is_refused_and_a_held_one_is_not(self):
        s = self.setup_check()
        s.cfg.hosted_on = (tc.ROME,)
        s.cfg.hosting = b.Hosting(s.cfg, s.cfg.hosted_on)
        s.ledger.hosting = tc.everyone_on_rome(ADMIN)
        result = b.leg_check(s.cfg, lc.CALL)
        self.assertIs(result["ok"], False)
        self.assertIn("not hosted", result["reason"])
        s = self.setup_check()
        s.cfg.blame = b.PartyBlame(cooldown=600, clock=lambda: 1_000.0)
        s.cfg.blame.hold([SENDER])
        s.cfg.blame.hold_instrument((ADMIN, "TKB"))
        self.assertEqual(b.leg_check(s.cfg, lc.CALL), {"ok": True})   # a hold passes by itself: the hold mode reads the status file for it

    def test_a_used_id_is_not_the_leg_checks_to_say(self):
        s = self.setup_check()
        self.assertEqual(b.leg_check(s.cfg, lc.CALL), {"ok": True})


class Recheck(Held):
    """Just before the Advance the legs are matched again; a held deposit's transfer that is gone holds its sender only when it was taken back."""

    def setUp(self):
        patch = mock.patch.object(b, "RECHECK_AFTER", 0)
        patch.start()
        self.addCleanup(patch.stop)

    def archive_after_proof(self, s, change):
        real = b.prove

        def prove(*a, **k):
            proven = real(*a, **k)
            change(s)
            return proven
        return mock.patch.object(b, "prove", prove)

    def end_transfer(self, choice):
        def change(s):
            s.ledger.transfers = []
            s.ledger.ended[INSTR] = choice
        return change

    def held_block(self):
        s, t = self.setup_held()
        s.cfg.blame = b.PartyBlame(cooldown=600, clock=lambda: 1_000.0)
        return s, t

    def test_a_transfer_taken_back_while_the_block_is_proven_stops_the_advance_and_holds_the_sender(self):
        s, t = self.held_block()
        with self.archive_after_proof(s, self.end_transfer(WITHDRAW)), self.assertRaises(b.StaleLegs) as e:
            b.build_block(s.cfg)
        self.assertIsInstance(e.exception, b.StaleProof)
        self.assertEqual(s.ledger.submitted, [])
        self.assertIn(SENDER, s.cfg.blame.until)
        self.assertEqual(s.cfg.blame.until[SENDER], 1_600.0)
        self.assertIn(t["hash"], self.in_pool(s))

    def test_the_stop_names_the_transaction_of_a_held_deposit_that_was_taken_back_and_no_other(self):
        for choice, said in ((WITHDRAW, True), (REJECT, False), (UPDATE, False), (None, False)):
            with self.subTest(choice):
                s, t = self.held_block()
                with self.archive_after_proof(s, self.end_transfer(choice)), self.assertRaises(b.StaleLegs) as e:
                    b.build_block(s.cfg)
                self.assertEqual(e.exception.taken_back, [t["hash"]] if said else [])
        s, t = self.held_block()   # gone from the participant's view and not archived: nothing says it was taken back
        with self.archive_after_proof(s, lambda s: setattr(s.ledger, "transfers", [])), self.assertRaises(b.StaleLegs) as e:
            b.build_block(s.cfg)
        self.assertEqual(e.exception.taken_back, [])

    def test_a_request_of_the_same_id_that_does_not_fit_does_not_hide_a_take_back(self):
        s, t = self.held_block()
        s.ledger.requests = [("req-9", {**tb.REQUEST[1], "depositId": RID, "label": LABEL, "depositor": SENDER, "allocation": "alloc-missing"})]
        s.ledger.allocations = []   # no allocation is active: the request does not fit
        with self.archive_after_proof(s, self.end_transfer(WITHDRAW)), self.assertRaises(b.StaleLegs) as e:
            b.build_block(s.cfg)
        self.assertEqual(e.exception.taken_back, [t["hash"]])
        self.assertIn(SENDER, s.cfg.blame.until)

    def test_the_block_built_again_leaves_the_held_deposit_out_for_the_held_sender(self):
        s, t = self.held_block()
        with self.archive_after_proof(s, self.end_transfer(WITHDRAW)), self.assertRaises(b.StaleLegs):
            b.build_block(s.cfg)
        result = self.build(s)
        self.assertEqual((result["legs"], [x["transaction"] for x in result["leftOut"]]), (0, [t["hash"]]))

    def test_rome_s_own_reject_an_admins_update_and_an_accept_hold_nobody(self):
        for choice in (REJECT, UPDATE, "TransferInstruction_Accept", "Intake_Accept", "Something_Else"):
            with self.subTest(choice):
                s, t = self.held_block()
                with self.archive_after_proof(s, self.end_transfer(choice)), self.assertRaises(b.StaleLegs):
                    b.build_block(s.cfg)
                self.assertEqual(s.cfg.blame.until, {})
                self.assertEqual(s.ledger.submitted, [])   # the proof is dropped all the same

    def test_a_choice_that_cannot_be_read_says_nothing_and_holds_nobody(self):
        s, t = self.held_block()
        for how, change in (("no choice shown", self.end_transfer(None)),
                            ("a read that fails", lambda s: (self.end_transfer(WITHDRAW)(s), setattr(s.ledger, "ended_failure", 500)))):
            with self.subTest(how):
                s, t = self.held_block()
                with self.archive_after_proof(s, change), self.assertRaises(b.StaleLegs):
                    b.build_block(s.cfg)
                self.assertEqual(s.cfg.blame.until, {})

    def test_a_transfer_that_is_not_visible_but_not_archived_holds_nobody(self):
        s, t = self.held_block()
        with self.archive_after_proof(s, lambda s: setattr(s.ledger, "transfers", [])), self.assertRaises(b.StaleLegs):
            b.build_block(s.cfg)
        self.assertEqual(s.cfg.blame.until, {})

    def test_the_archiving_choice_is_read_from_the_gateways_view_of_the_transaction(self):
        s, t = self.held_block()
        s.ledger.ended[INSTR] = WITHDRAW
        self.assertEqual(b.Ledger(s.cfg).archiving_choice("gw", INSTR), WITHDRAW)
        self.assertEqual(s.ledger.ended_reads, [INSTR, "tx"])
        s.ledger.ended[INSTR] = REJECT
        self.assertEqual(b.Ledger(s.cfg).archiving_choice("gw", INSTR), REJECT)
        self.assertIsNone(b.Ledger(s.cfg).archiving_choice("gw", "never-archived"))
        s.ledger.ended["ti-5"] = None
        self.assertIsNone(b.Ledger(s.cfg).archiving_choice("gw", "ti-5"))

    def test_a_transfer_that_ends_while_the_block_is_proven_holds_the_sender(self):
        s, t = self.setup_held(transfers=[(INSTR, transfer(end=at(400)))])
        s.cfg.blame = b.PartyBlame(cooldown=600, clock=lambda: 1_000.0)
        offset = [0.0]
        real = b.utcnow
        with mock.patch.object(b, "utcnow", lambda: real() + timedelta(seconds=offset[0])), \
                self.archive_after_proof(s, lambda s: offset.__setitem__(0, 350.0)), self.assertRaises(b.StaleProof) as e:
            b.build_block(s.cfg)
        self.assertIn("ends", str(e.exception))
        self.assertEqual(s.ledger.submitted, [])
        self.assertIn(SENDER, s.cfg.blame.until)

    def test_a_transfer_that_ends_holds_its_sender_and_one_that_is_gone_only_when_it_was_taken_back(self):
        s, t = self.held_block()
        chain = s.ledger.chain_args()
        ending = b.held_reason("ends", "ending", HELD[1])
        gone = b.held_reason("gone", "gone", HELD[1])
        self.assertTrue(b.held_sender_blamed(b.Ledger(s.cfg), chain, ending))
        self.assertEqual(s.ledger.ended_reads, [])   # an end needs no read of the transfer's transaction
        self.assertFalse(b.held_sender_blamed(b.Ledger(s.cfg), chain, gone))   # not archived: nothing to read
        s.ledger.ended[INSTR] = WITHDRAW
        self.assertTrue(b.held_sender_blamed(b.Ledger(s.cfg), chain, gone))

    def test_a_transfer_with_time_left_is_sent_and_nobody_is_held(self):
        s, t = self.setup_held(transfers=[(INSTR, transfer(end=at(4000)))])
        s.cfg.blame = b.PartyBlame(cooldown=600, clock=lambda: 1_000.0)
        result = self.build(s)
        self.assertEqual(result["legs"], 1)
        self.assertEqual(s.cfg.blame.until, {})


class Refusals(tp.Loop):
    """Canton refuses the Advance: the reason names the instruction or the held deposit. The report says what became of each held leg, and the producer holds."""

    def held_block(self, text=None, **k):
        s = self.setup({tb.ALICE: []}, refuse=text, **k)
        s.cfg.held_deposits = True
        s.ledger.held, s.ledger.transfers = [HELD], [(INSTR, transfer(end=at(4000)))]
        s.ledger.tokens.append(tb.TOKEN)
        t = tb.tx(tb.ALICE, 0)
        s.reth.tx_legs[t["hash"]] = [CLAIM]
        s.reth.pool[tb.ALICE] = [t]
        return s, t, self.producer(s, cooldown=600)

    def kinds(self):
        return [(r["kind"], r["sender"]) for r in self.reports[0]["heldRefusals"]]

    def test_a_transfer_taken_back_holds_the_sender_and_never_the_transaction(self):
        s, t, p = self.held_block(GONE.format(INSTR))
        s.ledger.ended[INSTR] = WITHDRAW
        p.step()
        self.assertEqual(self.kinds(), [("withdrawn", SENDER)])
        self.assertEqual(self.reports[0]["heldRefusals"][0]["instruction"], INSTR)
        self.assertIn(SENDER, p.blame.until)
        p.step()
        self.assertEqual((p.excluded, self.status()["excluded"]), ({}, []))
        self.assertEqual(self.status()["heldParties"][SENDER]["strikes"], 1)

    def test_a_reject_and_an_update_hold_nobody_and_no_transaction(self):
        for choice in (REJECT, UPDATE, None):
            with self.subTest(choice):
                s, t, p = self.held_block(GONE.format(INSTR))
                s.ledger.ended[INSTR] = choice
                p.step(); p.step()
                self.assertEqual(self.kinds(), [("closed", SENDER)])
                self.assertEqual((p.blame.until, p.excluded), ({}, {}))

    def test_a_held_deposit_that_is_gone_is_the_gateways_own_and_holds_nobody(self):
        s, t, p = self.held_block(GONE.format("held-1"))
        s.ledger.ended["held-1"] = DROP
        p.step(); p.step()
        self.assertEqual(self.kinds(), [("dropped", SENDER)])
        self.assertEqual((p.blame.until, p.excluded), ({}, {}))

    def test_a_refused_accept_holds_the_sender_first_and_not_the_instrument(self):
        s, t, p = self.held_block(NOT_DONE)
        p.step()
        self.assertEqual(self.kinds(), [("accept", SENDER)])
        self.assertIn(SENDER, p.blame.until)
        self.assertEqual(p.blame.held_instruments(), {})
        self.assertEqual(p.excluded, {})
        self.assertEqual(self.status()["heldInstruments"], {})

    def test_the_refused_accepts_of_two_different_senders_hold_the_instrument(self):
        held2, instr2, view2, leg2 = second()
        s, t, p = self.held_block(NOT_DONE)
        p.step()   # the first sender's leg is alone in the block
        self.assertEqual(p.blame.held_instruments(), {})
        s.ledger.held.append(held2)
        s.ledger.transfers.append((instr2, view2))
        t2 = tb.tx(tb.BOB, 0)
        s.reth.tx_legs[t2["hash"]] = [leg2]
        s.reth.pool[tb.BOB] = [t2]
        self.now[0] += 5
        p.step()
        self.assertEqual(sorted(p.blame.until), [SENDER, "s::2"])
        held = p.blame.held_instruments()
        self.assertEqual(list(held), [f"{ADMIN}/TKB"])
        self.assertEqual(self.status()["heldInstruments"], {f"{ADMIN}/TKB": {"until": b.iso(self.now[0] + 600)}})
        self.assertEqual(p.excluded, {})

    def test_a_transfer_that_ended_at_the_accept_holds_the_sender_and_counts_for_no_instrument(self):
        s, t, p = self.held_block(NOT_DONE)
        offset = [0.0]
        real, advance = b.utcnow, b.Ledger.advance

        def late(*a, **k):
            offset[0] = 4100.0   # the transfer's end passes while the Advance is on its way
            return advance(*a, **k)
        with mock.patch.object(b, "utcnow", lambda: real() + timedelta(seconds=offset[0])), mock.patch.object(b.Ledger, "advance", late):
            p.step()
        self.assertEqual(self.kinds(), [("end", SENDER)])
        self.assertIn(SENDER, p.blame.until)
        self.assertFalse(p.blame.accept_refused((ADMIN, "TKB"), "s::9"))   # nothing was counted for the instrument: a second sender's refusal is the first to count

    def test_a_refusal_that_names_none_of_the_held_legs_contracts_is_as_before(self):
        s, t, p = self.held_block(GONE.format("some-other-contract"))
        p.step(); p.step()
        self.assertNotIn("heldRefusals", self.reports[0])
        self.assertEqual(list(p.excluded), [t["hash"]])

    def two_held_block(self, text, **k):
        """The block carries two held legs of two senders: (s, first tx, second tx, producer, second transfer)."""
        held2, instr2, view2, leg2 = second()
        s, t, p = self.held_block(text, **k)
        s.ledger.held.append(held2)
        s.ledger.transfers.append((instr2, view2))
        t2 = tb.tx(tb.BOB, 0)
        s.reth.tx_legs[t2["hash"]] = [leg2]
        s.reth.pool[tb.BOB] = [t2]
        return s, t, t2, p, instr2

    def during_advance(self, change):
        """Canton's state changes while the Advance is on its way."""
        advance = b.Ledger.advance

        def late(*a, **k):
            change()
            return advance(*a, **k)
        return mock.patch.object(b.Ledger, "advance", late)

    def nothing_held(self, p):
        self.assertNotIn("heldRefusals", self.reports[-1])
        self.assertEqual((p.blame.until, p.blame.held_instruments()), ({}, {}))

    def test_the_settle_sentence_names_no_transfer_so_two_held_legs_in_the_block_blame_neither(self):
        s, t, t2, p, instr2 = self.two_held_block(NOT_DONE)
        p.step()
        self.assertEqual(len(self.reports[0]["heldLegs"]), 2)
        self.nothing_held(p)
        p.step()
        self.nothing_held(p)   # the transactions are tried one block each, as for any refusal that blames nobody
        self.assertIsNotNone(p.probe)
        p.step()
        self.assertEqual((len(p.blame.until), p.blame.held_instruments()), (1, {}))   # the lone leg of the block that tried one of them is the one

    def test_the_settle_sentence_blames_the_one_leg_whose_transfer_is_still_active(self):
        s, t, t2, p, instr2 = self.two_held_block(NOT_DONE)
        s.ledger.ended[INSTR] = WITHDRAW
        p.step()
        self.assertEqual([(r["kind"], r["sender"]) for r in self.reports[0]["heldRefusals"]], [("accept", "s::2")])
        self.assertEqual(sorted(p.blame.until), ["s::2"])

    def test_a_leg_whose_transfer_cannot_be_told_active_blames_no_leg_by_the_settle_sentence(self):
        s, t, t2, p, instr2 = self.two_held_block(NOT_DONE)
        with self.during_advance(lambda: s.ledger.transfers.pop(0)):   # the participant shows no events for the first
            p.step()
        self.nothing_held(p)

    def test_a_settle_sentence_that_a_participant_wrote_or_a_local_verdict_carries_blames_no_leg(self):
        keys = {"reported_by_participant_id": "PAR::bad::1220aa", "confirming_parties": "s::1"}
        for name, text, context in (("keys", NOT_DONE, keys), ("code", INACTIVE.format("x") + " " + NOT_DONE, {}), ("undecodable", NOT_DONE, {})):
            with self.subTest(name):
                s, t, p = self.held_block(text)
                s.ledger.refuse_context = context
                if name == "undecodable":   # the JSON API could not decode a participant's status: its code is the whole description
                    s.ledger.refuse_code = NOT_DONE
                p.step()
                self.nothing_held(p)

    def test_two_withdraws_that_race_the_advance_hold_their_senders_and_never_the_instrument(self):
        s, t, t2, p, instr2 = self.two_held_block(INACTIVE.format(INSTR))
        s.ledger.ended[INSTR] = WITHDRAW
        p.step()
        self.assertEqual([(r["kind"], r["sender"]) for r in self.reports[0]["heldRefusals"]], [("withdrawn", SENDER)])
        s.ledger.ended[instr2] = WITHDRAW
        s.ledger.refuse = INACTIVE.format(instr2)
        self.now[0] += 5
        p.step()
        self.assertEqual([(r["kind"], r["sender"]) for r in self.reports[-1]["heldRefusals"]], [("withdrawn", "s::2")])
        self.assertEqual((sorted(p.blame.until), p.blame.held_instruments()), ([SENDER, "s::2"], {}))

    def test_a_rejection_that_names_a_transfer_closed_by_another_choice_holds_nobody(self):
        for choice in (REJECT, UPDATE):
            with self.subTest(choice):
                s, t, p = self.held_block(INACTIVE.format(INSTR))
                s.ledger.ended[INSTR] = choice
                p.step()
                self.assertEqual([r["kind"] for r in self.reports[0]["heldRefusals"]], ["closed"])
                self.assertEqual((p.blame.until, p.blame.held_instruments(), p.excluded), ({}, {}, {}))

    def test_words_that_name_the_transfers_of_two_honest_senders_hold_nobody_while_both_transfers_are_active(self):
        s, t, t2, p, instr2 = self.two_held_block(INACTIVE.format(f"{INSTR}, ti-2"))
        p.step()
        self.nothing_held(p)
        s.ledger.refuse = "a participant's own rejection of {} and {}".format(INSTR, instr2)
        self.now[0] += 5
        p.step()
        self.nothing_held(p)

    def test_a_not_found_naming_a_transfer_that_is_still_active_is_not_proven_again_and_again(self):
        s, t, p = self.held_block(GONE.format(INSTR))   # a participant's words: the transfer was never archived
        p.step()
        self.nothing_held(p)
        p.step()
        self.assertEqual(list(p.excluded), [t["hash"]])   # as before this leg: the transaction is a suspect, and held when it is alone in two refused blocks

    def test_a_not_found_naming_a_held_deposit_that_is_still_active_is_not_the_gateways_drop(self):
        s, t, p = self.held_block(GONE.format("held-1"))
        p.step(); p.step()
        self.nothing_held(p)
        self.assertEqual(list(p.excluded), [t["hash"]])

    def test_a_not_found_naming_a_transfer_whose_state_cannot_be_read_holds_nobody(self):
        s, t, p = self.held_block(GONE.format(INSTR))
        with self.during_advance(lambda: s.ledger.transfers.clear()):   # the participant shows no events for it
            p.step()
        self.nothing_held(p)


class TakenBackInJournal(tp.Loop):
    """The last line of a block that was dropped, or refused, because a held deposit in it was taken back says so (`held_taken_back`); no other last line does."""
    held_block = Refusals.held_block

    def lines(self, s, event):
        folder = os.path.join(s.cfg.work_dir, "journal")
        every = [json.loads(l) for f in sorted(os.listdir(folder)) if f.endswith(".jsonl") for l in open(os.path.join(folder, f)).read().splitlines()]
        return [x for x in every if x.get("event") == event]

    def until_answered(self, s, p):
        """Steps until the first block has its last line."""
        for _ in range(12):
            p.step()
            if self.lines(s, "answered"):
                return
        self.fail("the block was never answered")

    def dropped_after_proof(self, s, choice):
        real = b.prove

        def prove(*a, **k):
            proven = real(*a, **k)
            s.ledger.transfers = []
            s.ledger.ended[INSTR] = choice
            return proven
        return mock.patch.multiple(b, prove=prove, RECHECK_AFTER=0)

    def test_a_block_dropped_before_the_advance_for_a_take_back_says_which_transaction(self):
        s, t, p = self.held_block()
        with self.dropped_after_proof(s, WITHDRAW):
            self.until_answered(s, p)
        (line,) = self.lines(s, "answered")
        self.assertEqual((line["outcome"], line["stage"], line["held_taken_back"]), ("failed", "proof_ended", [t["hash"]]))

    def test_a_block_dropped_for_another_reason_says_nothing_of_a_take_back(self):
        for choice in (REJECT, UPDATE, None):
            with self.subTest(choice):
                s, t, p = self.held_block()
                with self.dropped_after_proof(s, choice):
                    self.until_answered(s, p)
                (line,) = self.lines(s, "answered")
                self.assertEqual(line["outcome"], "failed")
                self.assertNotIn("held_taken_back", line)

    def test_a_block_canton_refuses_for_a_take_back_says_which_transaction(self):
        s, t, p = self.held_block(GONE.format(INSTR))
        s.ledger.ended[INSTR] = WITHDRAW
        self.until_answered(s, p)
        (line,) = self.lines(s, "answered")
        self.assertEqual((line["outcome"], line["held_taken_back"]), ("refused", [t["hash"]]))

    def test_a_refusal_for_a_reject_or_an_ended_transfer_says_nothing_of_a_take_back(self):
        for text, choice in ((GONE.format(INSTR), REJECT), (GONE.format("some-other-contract"), None), (NOT_DONE, None)):
            with self.subTest(text[:30], choice=choice):
                s, t, p = self.held_block(text)
                s.ledger.ended[INSTR] = choice
                self.until_answered(s, p)
                for line in self.lines(s, "answered"):
                    self.assertNotIn("held_taken_back", line)


class Timeouts(tp.Loop):
    """The mediator's timeout names the admin of the instrument: the instrument is held, and no user is tried for it."""
    journal_lines = tc.NamedTimeout.journal_lines

    def held_block(self, names, **k):
        s = self.setup({tb.ALICE: []}, **k)
        s.cfg.held_deposits = True
        s.ledger.held, s.ledger.transfers = [HELD], [(INSTR, transfer(end=at(40000)))]
        s.ledger.tokens.append(tb.TOKEN)
        s.ledger.confirm_timeout, s.ledger.confirm_names = "completion", names
        t = tb.tx(tb.ALICE, 0)
        s.reth.tx_legs[t["hash"]] = [CLAIM]
        s.reth.pool[tb.ALICE] = [t]
        return s, t, self.producer(s, cooldown=600)

    def test_a_timeout_that_names_the_admin_holds_the_instrument_for_the_cool_down_and_no_user(self):
        s, t, p = self.held_block([ADMIN])
        p.step()
        self.assertEqual(p.blame.until, {})
        self.assertEqual((p.blame.suspects, p.blame.live), (set(), set()))
        self.assertEqual(p.blame.held_instruments(), {f"{ADMIN}/TKB": {"until": b.iso(self.now[0] + 600)}})
        self.assertEqual(self.status()["heldInstruments"], {f"{ADMIN}/TKB": {"until": b.iso(self.now[0] + 600)}})
        self.assertEqual(self.status()["heldParties"], {})
        self.assertEqual((p.excluded, p.blame.silent), ({}, 0))
        (line,) = self.journal_lines(s, "instrument_held")
        self.assertEqual((line["admin"], line["instrument"]), (ADMIN, "TKB"))

    def test_the_hold_is_flat_across_repeated_timeouts_and_the_leg_goes_in_again_after_it(self):
        s, t, p = self.held_block([ADMIN])
        for round_ in range(3):
            p.step()
            self.assertEqual(p.blame.instruments[(ADMIN, "TKB")], self.now[0] + 600, round_)
            self.now[0] += 601
        s.ledger.confirm_timeout = None
        p.step()
        self.assertEqual((self.reports[-1]["committed"], self.reports[-1]["legs"]), (True, 1))

    def test_while_the_instrument_is_held_the_block_carries_no_leg_of_it(self):
        s, t, p = self.held_block([ADMIN])
        p.step()
        self.now[0] += 2.0
        s.ledger.confirm_timeout = None
        p.step()
        self.assertTrue(self.reports[-1]["skipped"])   # the block would carry nothing but the left-out deposit
        self.assertIn("held back", self.reports[-1]["leftOut"][0]["reason"])

    def test_a_timeout_that_names_the_admin_and_the_sender_holds_both(self):
        s, t, p = self.held_block([ADMIN, SENDER])
        p.step()
        self.assertEqual(set(p.blame.until), {SENDER})
        self.assertEqual(list(p.blame.held_instruments()), [f"{ADMIN}/TKB"])

    def test_a_timeout_that_names_a_party_that_is_not_the_instruments_admin_is_as_before(self):
        s, t, p = self.held_block(["dso::1220" + "ab" * 32])
        p.step()
        self.assertEqual(p.blame.held_instruments(), {})
        self.assertEqual(len(self.journal_lines(s, "timeout_no_blame")), 1)

    def test_a_timeout_that_names_nobody_puts_the_parties_on_trial_as_before(self):
        s, t, p = self.held_block(None)
        p.step()
        self.assertEqual(p.blame.held_instruments(), {})
        self.assertEqual(set(p.blame.until), {SENDER})   # the lone party of the block is the one that is tried



if __name__ == "__main__":
    unittest.main()
