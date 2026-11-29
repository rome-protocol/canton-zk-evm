"""The instrument pin (Daml 0.7.0, `ZkChain.pins`): the builder applies the pin's checks before it includes a leg, so a leg that breaks a pin is left out and the block still
commits. A deposit-kind leg (request, receipt, claim) of a pinned instrument is for the pin's gate alone, a withdrawal-kind leg (withdrawal, payout) is burnt by the gate
alone, a venue trade of a pinned instrument is refused, and a registration that is not the pin's own pair never settles. Against the same fakes as test_builder.py."""
import sys, unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent))
import builder as b
import test_builder as tb
import test_leg_check as lc
import test_path_a_legs as pa
from fakes import DEPOSIT, WITHDRAWAL, Leg

GATE, OTHER_GATE = "9e" * 20, "9f" * 20
PIN = {"pinInstrument": tb.TKB, "pinWrapper": tb.WTKB, "pinGate": GATE, "pinAdmin": "adm"}
UNIT, PAYEE = tb.UNIT, tb.PAYEE


def to_gate(contract):
    """The same Canton contract, for the gate."""
    return contract[0], {**contract[1], "recipient": GATE}


class Pins(tb.LegCase):
    def setup_pinned(self, leg, pins=(PIN,), tokens=(tb.TOKEN,), requests=(), claims=(), trades=(), receipts=(), acceptances=(), holdings=(), payouts=False, **k):
        s = self.setup({tb.ALICE: []}, **k)
        s.ledger.chain_extra = {"pins": list(pins) if pins is not None else None}
        s.ledger.tokens.extend(tokens)
        s.ledger.requests, s.ledger.claims, s.ledger.trades = list(requests), list(claims), list(trades)
        s.ledger.receipts, s.ledger.acceptances, s.ledger.holdings = list(receipts), list(acceptances), list(holdings)
        s.cfg.receipts = bool(receipts)
        s.cfg.payout_offers = payouts
        t = self.leg_tx(s, leg)
        s.reth.pool[tb.ALICE] = [t]
        return s, t

    # ---- a deposit by request
    def test_a_request_deposit_of_a_pinned_instrument_to_another_address_is_left_out(self):
        s, t = self.setup_pinned(tb.DEP, requests=[tb.REQUEST])
        self.assert_left_out(s, t, "pinned", GATE)

    def test_a_request_deposit_of_a_pinned_instrument_to_the_gate_is_attached(self):
        dep = Leg(DEPOSIT, tb.DEP_ID, tb.WTKB, GATE, 10 * UNIT)
        s, t = self.setup_pinned(dep, requests=[to_gate(tb.REQUEST)])
        result = self.build(s)
        self.assertEqual(self.attached(s, "DepositLeg")["request"], "req-1")
        self.assertEqual((result["legs"], result["leftOut"]), (1, []))

    def test_without_a_pin_the_same_deposit_goes_in(self):
        for pins in (None, [], [{**PIN, "pinInstrument": tb.TKC, "pinWrapper": tb.WTKC}]):
            with self.subTest(pins):
                s, t = self.setup_pinned(tb.DEP, pins=pins, requests=[tb.REQUEST])
                self.assertEqual((self.build(s)["legs"], self.attached(s, "DepositLeg")["request"]), (1, "req-1"))

    # ---- a deposit by receipt, and by funded claim
    def test_a_receipt_of_a_pinned_instrument_is_for_the_gate_alone(self):
        s, t = self.setup_pinned(pa.RECEIVE, receipts=[pa.RECEIPT])
        self.assert_left_out(s, t, "pinned")
        leg = Leg(DEPOSIT, pa.RID, tb.WTKB, GATE, 10 * UNIT)
        s, t = self.setup_pinned(leg, receipts=[to_gate(pa.RECEIPT)])
        self.build(s)
        self.assertEqual(self.attached(s, "ReceiptLeg"), {"receipt": "rcpt-1"})

    def test_a_funded_claim_of_a_pinned_instrument_is_for_the_gate_alone(self):
        s, t = self.setup_pinned(tb.CLAIM_DEP, claims=[tb.CLAIM])
        self.assert_left_out(s, t, "pinned")
        leg = Leg(DEPOSIT, tb.CLAIM_ID, tb.WTKB, GATE, 10 * UNIT)
        s, t = self.setup_pinned(leg, claims=[to_gate(tb.CLAIM)])
        self.build(s)
        self.assertEqual(self.attached(s, "ClaimLeg")["claimCid"], "claim-1")

    # ---- a withdrawal, and a payout
    def test_a_withdrawal_of_a_pinned_instrument_is_burnt_by_the_gate_alone(self):
        wd = Leg(WITHDRAWAL, tb.WD_ID, tb.WTKB, GATE, 4 * UNIT, "r::1")
        s, t = self.setup_pinned(tb.WD, acceptances=[tb.ACCEPTANCE], holdings=[tb.holding("h-1", "6.0")])
        self.assert_left_out(s, t, "pinned")
        s, t = self.setup_pinned(wd, acceptances=[tb.ACCEPTANCE], holdings=[tb.holding("h-1", "6.0")])
        self.build(s)
        self.assertEqual(self.attached(s, "WithdrawalLeg")["from"], GATE)

    def test_a_payout_of_a_pinned_instrument_is_burnt_by_the_gate_alone(self):
        s, t = self.setup_pinned(pa.PAY_OUT, payouts=True)
        self.assert_left_out(s, t, "pinned")
        s, t = self.setup_pinned(Leg(WITHDRAWAL, tb.WD_ID, tb.WTKB, GATE, 4 * UNIT, pa.PARTY), payouts=True)
        self.build(s)
        self.assertEqual(self.attached(s, "PayoutLeg")["from"], GATE)

    # ---- a venue trade
    def test_a_venue_trade_of_a_pinned_instrument_is_left_out(self):
        s, t = self.setup_pinned(tb.TRADE_PAY, trades=[tb.TRADE])
        self.assert_left_out(s, t, "pinned")

    def test_a_venue_trade_of_an_unpinned_instrument_goes_in_whatever_else_is_pinned(self):
        s, t = self.setup_pinned(tb.TRADE_PAY, trades=[tb.TRADE], pins=[{**PIN, "pinInstrument": tb.TKC, "pinWrapper": tb.WTKC}])
        self.build(s)
        self.assertEqual(self.attached(s, "TradeLeg"), {"tradeCid": "trade-1"})

    # ---- a registration that is not the pin's pair
    def test_a_second_registration_of_a_pinned_instrument_never_settles(self):
        second = ("tok-3", {**tb.TOKEN[1], "evmToken": tb.WTKC})   # the pinned instrument TKB, another wrapper
        dep = Leg(DEPOSIT, tb.DEP_ID, tb.WTKC, GATE, 10 * UNIT)
        s, t = self.setup_pinned(dep, tokens=(second,), requests=[to_gate(tb.REQUEST)])
        self.assert_left_out(s, t, "pinned")

    def test_another_instrument_registered_to_a_pinned_wrapper_never_settles(self):
        other = ("tok-4", {**tb.TOKEN_C[1], "evmToken": tb.WTKB})   # the instrument TKC, the pinned wrapper
        dep = Leg(DEPOSIT, tb.DEP_ID, tb.WTKB, GATE, 10 * UNIT)
        s, t = self.setup_pinned(dep, tokens=(other,), requests=[to_gate(tb.REQUEST)])
        self.assert_left_out(s, t, "pinned")

    # ---- the pre-check of one transaction, which runs the same finders
    def test_the_leg_check_refuses_a_deposit_that_breaks_the_pin(self):
        s = self.setup({})
        s.ledger.chain_extra = {"pins": [PIN]}
        s.ledger.tokens.extend([tb.TOKEN])
        s.ledger.requests = [tb.REQUEST]
        s.reth.trace_legs[lc.TO] = [tb.DEP]
        result = b.leg_check(s.cfg, lc.CALL)
        self.assertIs(result["ok"], False)
        self.assertIn("pinned", result["reason"])


class PinTable(unittest.TestCase):
    def test_the_pins_of_a_chain_record_are_read(self):
        self.assertEqual(b.pinned_instruments({"pins": [PIN]}), {(tb.TKB["admin"], tb.TKB["id"]): (tb.WTKB, GATE)})
        self.assertEqual(b.pinned_instruments({}), {})
        self.assertEqual(b.pinned_instruments({"pins": None}), {})

    def test_a_pin_the_builder_cannot_read_is_an_error(self):
        for bad in ({"pinInstrument": tb.TKB}, {**PIN, "pinWrapper": "xyz"}, {**PIN, "pinGate": "AB" * 20}, {**PIN, "pinInstrument": {"admin": "adm"}}, "pin"):
            with self.subTest(bad):
                with self.assertRaises(b.BuilderError):
                    b.pinned_instruments({"pins": [bad]})


if __name__ == "__main__":
    unittest.main()
