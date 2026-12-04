"""Tests for hold.py, the custody worker's hold mode: it notes a transfer with `Intake_Hold` and never accepts it. Against a fake Ledger API, a fake book, a fake leg check and a fake builder status.
Run: python3 -m unittest discover -s apps/custody/tests"""
import contextlib, io, json, os, sys, tempfile, unittest
from datetime import datetime, timedelta, timezone
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import claimable, hold, intake, memo
from test_intake import (ADDRESS, ALICE, BOOK, CC, DSO, FIELDS, GATEWAY, INTAKE_CID, ROUTER, TKB, TOKEN_CC, TOKEN_TKB, FakeOstia, IntakeCase, Server, cid, instruction, template)
b = intake.b

NOW = datetime(2026, 12, 2, 12, 0, 0, tzinfo=timezone.utc)
LOCAL = 7   # Ostia's own network number, as the book says
OSTIA_ROUTE = f"r1:{LOCAL}:0x" + "e3" * 20 + ":2000000000:17"
OTHER_ROUTE = "r1:0:0x" + "e3" * 20 + ":2000000000:17"
BOB = "bob::1220" + "77" * 32


def iso(t):
    return t.strftime("%Y-%m-%dT%H:%M:%SZ")


def waiting(n, instrument=TKB, amount="10.0", meta=None, sender=ALICE, ends=timedelta(days=1)):
    view = instruction(n, instrument, amount, meta, sender=sender)
    view["interfaceViews"][0]["viewValue"]["transfer"]["executeBefore"] = iso(NOW + ends)
    return view


class FakeBook(FakeOstia):
    """FakeOstia, with the calls that the hold mode's delivery check makes: outOpen(), assets(token), claimFee(token, network) and localNetwork()."""
    def __init__(self):
        super().__init__()
        self.local, self.out_open, self.state, self.blocks = LOCAL, True, 1, []

    def call(self, to, data):
        word = lambda n: n.to_bytes(32, "big")
        selector = data[:4]
        if self.down:
            raise RuntimeError("the router's book cannot be read on Ostia")
        if selector == claimable.LOCAL_NETWORK:
            self.calls.append((to, selector, b""))
            return word(self.local)
        if selector == claimable.OUT_OPEN:
            self.calls.append((to, selector, b""))
            return word(int(self.out_open))
        if selector == claimable.ASSETS:
            self.calls.append((to, selector, data[4:]))
            return b"".join(word(n) for n in (self.state, 0, self.fee_out, 0, 0, self.minimum, 2**256 - 1))
        if selector == claimable.CLAIM_FEE:
            self.calls.append((to, selector, data[4:]))
            if data[4 + 32:] != word(self.local):
                raise AssertionError("the claim fee of Ostia is read for Ostia's own network")
            return word(self.claim)
        return super().call(to, data)

    def selectors(self):
        return [selector for _, selector, _ in self.calls]


class HoldCase(IntakeCase):
    def setUp(self):
        super().setUp()
        self.book = FakeBook()
        self.settings.ostia = claimable.Ostia(self.book.call, BOOK, ROUTER[2:])
        self.settings.deliver_here = True
        self.settings.used = lambda deposit_id: deposit_id in self.used_final
        self.used_final, self.used_latest = set(), set()
        self.status = {"heldParties": {}, "heldInstruments": {}}
        self.status_error = None
        self.legs, self.leg_answer = [], {"ok": True}
        self.now = NOW
        self.helds, self.archived_by = [], {}
        self.config = hold.Config(used_latest=lambda deposit_id: deposit_id in self.used_latest, leg_check=self.leg_check, builder_status=self.builder_status,
                                  margin=300.0, cooldown=600.0, claim_from="0x" + "ca" * 20, gateway_address="0x" + "9c" * 20, clock=lambda: self.now)
        self.worker = self.make_worker()

    def make_worker(self):
        base = super().make_worker()
        return hold.Hold(base.ledger, self.settings, self.config) if hasattr(self, "config") else base

    def leg_check(self, call):
        self.legs.append(call)
        if isinstance(self.leg_answer, Exception):
            raise self.leg_answer
        return self.leg_answer(call) if callable(self.leg_answer) else self.leg_answer

    def builder_status(self):
        if self.status_error:
            raise RuntimeError(self.status_error)
        return self.status

    def reset_templates(self):
        super().reset_templates()
        self.templates[hold.HELD_DEPOSIT] = []

    def ledger_handler(self, method, path, body, headers):
        if path == "/v2/events/events-by-contract-id":
            offset = self.archived_by.get(body["contractId"])
            return 200, {"archived": {"archivedEvent": {"offset": offset}}} if offset is not None else {}
        if path == "/v2/updates/update-by-offset":
            choice, contract = self.archiving[body["offset"]]
            return 200, {"update": {"Transaction": {"value": {"updateId": f"u-{body['offset']}", "events": [{"ExercisedEvent": {"contractId": contract, "choice": choice, "consuming": True, "exerciseResult": {}}}]}}}}
        code, answer = super().ledger_handler(method, path, body, headers)
        if path == "/v2/commands/submit-and-wait" and code == 200:
            command = body["commands"][0]["ExerciseCommand"]
            if command["choice"] == "Intake_Hold":   # what the participant would do: the choice makes the held deposit
                a = command["choiceArgument"]
                instruction_view = next(v for v in self.views if v["contractId"] == a["instruction"])["interfaceViews"][0]["viewValue"]["transfer"]
                held = template(f"held{len(self.templates[hold.HELD_DEPOSIT])}{'0' * 60}", gatewayToken=a["gatewayToken"], instruction=a["instruction"], sender=instruction_view["sender"],
                                depositId=b.deposit_id_of(instruction_view["sender"], a["label"]), label=a["label"], recipient=a["recipient"], amount=instruction_view["amount"], builder="b::1220", **FIELDS)
                self.templates[hold.HELD_DEPOSIT].append(held)
            if command["choice"] == "HeldDeposit_Drop":
                self.templates[hold.HELD_DEPOSIT] = [t for t in self.templates[hold.HELD_DEPOSIT] if t["contractId"] != command["contractId"]]
        return code, answer

    def held_of(self, view, n=0):
        """A held deposit already on the ledger for this transfer view (as Intake_Hold made it)."""
        t = view["interfaceViews"][0]["viewValue"]["transfer"]
        label = t["meta"]["values"].get(memo.REASON_KEY) if t["meta"]["values"].get(memo.REASON_KEY, "").startswith("r1:") else view["contractId"]
        recipient = ROUTER[2:] if label.startswith("r1:") else ADDRESS[2:]
        held = template(f"held{n}{'0' * 60}", gatewayToken=TOKEN_TKB if t["instrumentId"] == TKB else TOKEN_CC, instruction=view["contractId"], sender=t["sender"],
                        depositId=b.deposit_id_of(t["sender"], label), label=label, recipient=recipient, amount=t["amount"], builder="b::1220", **FIELDS)
        self.templates[hold.HELD_DEPOSIT].append(held)
        return held

    def poll(self):
        with contextlib.redirect_stdout(io.StringIO()) as out:
            held = self.worker.poll()
        return held, [json.loads(line) for line in out.getvalue().splitlines()]

    def choices(self):
        return [s["commands"][0]["ExerciseCommand"]["choice"] for s in self.submitted]


class Holding(HoldCase):
    def test_a_pending_transfer_is_noted_with_intake_hold_and_not_accepted(self):
        self.views = [waiting(1)]
        held, lines = self.poll()
        self.assertEqual(self.choices(), ["Intake_Hold"])
        command = self.command()
        self.assertEqual((command["templateId"], command["contractId"]), (intake.INTAKE, INTAKE_CID))
        self.assertEqual(command["choiceArgument"], {"gatewayToken": TOKEN_TKB, "instruction": cid(1), "label": cid(1), "recipient": "12" * 20})
        self.assertEqual(self.asked, [])   # no choice context: nothing is accepted
        self.assertEqual([(h["held"], h["recipient"]) for h in held], [(cid(1), "12" * 20)])
        self.assertEqual(lines, held)

    def test_the_hold_mode_submits_no_accept_whatever_the_transfers_are(self):
        self.settings.router = ROUTER
        self.views = [waiting(1, CC, "12.5"), waiting(2, TKB, "3.0", {memo.REASON_KEY: OSTIA_ROUTE}), waiting(3, TKB, "3.0", {memo.REASON_KEY: OTHER_ROUTE}), waiting(4, TKB, "0.1")]
        self.poll()
        self.poll()
        self.status["heldParties"] = {ALICE: {"until": iso(NOW + timedelta(hours=1)), "strikes": 1}}
        self.poll()
        names = {c["commands"][0]["ExerciseCommand"]["choice"] for c in self.submitted}
        self.assertTrue(names)
        self.assertTrue(names <= {"Intake_Hold", "HeldDeposit_Drop", "TransferInstruction_Reject"}, names)
        for body in self.submitted:   # an accept is Intake_Accept or the standard's own TransferInstruction_Accept, on any contract
            self.assertNotIn("Accept", json.dumps(body["commands"]))

    def test_a_transfer_already_held_is_not_held_again(self):
        view = waiting(1)
        self.views = [view]
        self.held_of(view)
        self.poll()
        self.assertEqual(self.submitted, [])

    def test_a_held_deposit_of_the_same_id_stops_a_second_hold(self):
        self.views = [waiting(1, meta={memo.REASON_KEY: ADDRESS, memo.LABEL_KEY: "x"}), waiting(2, meta={memo.REASON_KEY: ADDRESS, memo.LABEL_KEY: "x"})]
        _, lines = self.poll()
        self.assertEqual(self.choices(), ["Intake_Hold"])
        self.assertEqual([(line["pending"], line["why"]) for line in lines if "pending" in line], [(cid(2), "a deposit with this id is open already")])


class Parts(unittest.TestCase):
    def test_the_hold_mode_and_the_accept_mode_are_exclusive_on_the_command_line_and_in_the_environment(self):
        base = ["--gateway-party", GATEWAY, "--ledger-user", "operator"]
        for argv, env in ((["--hold", "--intake"] + base, {}), (["--hold"] + base, {"CZE_INTAKE": "1"}), (["--intake"] + base, {"CZE_HOLD": "1"})):
            with self.subTest(argv=argv, env=env), mock.patch.dict(os.environ, env), contextlib.redirect_stderr(io.StringIO()):
                with self.assertRaises(SystemExit) as caught:
                    intake.main(argv)
                self.assertIn("beside", str(caught.exception))

    def test_the_hold_mode_needs_the_builders_leg_check_its_work_folder_and_ostias_reads(self):
        base = ["--hold", "--gateway-party", GATEWAY, "--ledger-user", "operator"]
        full = ["--leg-check-url", "http://127.0.0.1:9", "--work-dir", "/tmp", "--ostia-rpc", "http://127.0.0.1:1", "--gateway-address", ADDRESS, "--reth-rpc", "http://127.0.0.1:2"]
        for drop in ("--leg-check-url", "--work-dir", "--ostia-rpc", "--gateway-address", "--reth-rpc"):
            rest = list(full)
            i = rest.index(drop)
            del rest[i:i + 2]
            with self.subTest(drop=drop), mock.patch.dict(os.environ, {}, clear=False), contextlib.redirect_stderr(io.StringIO()):
                with self.assertRaises(SystemExit) as caught:
                    intake.main(base + rest)
                self.assertIn(drop, str(caught.exception))

    def test_ostia_is_read_at_the_finalized_block_and_only_the_claim_in_flight_at_the_latest(self):
        seen = []

        def handle(method, path, body, headers):
            seen.append((body["method"], body["params"][-1]))
            return 200, {"jsonrpc": "2.0", "id": 1, "result": "0x" + "00" * 31 + "01"}
        server = Server(handle)
        self.addCleanup(server.stop)
        args = intake.parser().parse_args(["--hold", "--gateway-party", GATEWAY, "--ledger-user", "operator", "--ostia-rpc", server.url, "--gateway-address", ADDRESS, "--router", ROUTER, "--book", "0x" + BOOK,
                                           "--reth-rpc", server.url, "--leg-check-url", "http://127.0.0.1:9", "--work-dir", "/tmp"])
        settings = hold.settings_of(args)
        self.assertTrue(settings.deliver_here)
        settings.used("aa" * 32)
        settings.verify("0x" + "11" * 20, b"\0" * 4)
        settings.ostia.local_network()
        config = hold.config_of(args)
        config.used_latest("aa" * 32)
        self.assertEqual(seen, [("eth_getStorageAt", "finalized"), ("eth_call", "finalized"), ("eth_call", "finalized"), ("eth_getStorageAt", "latest")])


class DeliveryTerms(HoldCase):
    def setUp(self):
        super().setUp()
        self.settings.router = ROUTER

    def test_a_route_to_ostia_is_held_for_the_router_on_the_books_delivery_terms_and_never_checkout(self):
        self.views = [waiting(1, TKB, "3.0", {memo.REASON_KEY: OSTIA_ROUTE})]
        self.poll()
        self.assertEqual(self.command()["choiceArgument"], {"gatewayToken": TOKEN_TKB, "instruction": cid(1), "label": OSTIA_ROUTE, "recipient": "7a" * 20})
        self.assertNotIn(claimable.CHECK_OUT, self.book.selectors())
        self.assertNotIn(claimable.LOCK_ROOM, self.book.selectors())
        for selector in (claimable.LOCAL_NETWORK, claimable.OUT_OPEN, claimable.ASSETS, claimable.CLAIM_FEE):
            self.assertIn(selector, self.book.selectors())

    def rejected(self, why, view=None):
        self.views = [view or waiting(1, TKB, "3.0", {memo.REASON_KEY: OSTIA_ROUTE})]
        _, lines = self.poll()
        self.assertEqual(self.choices(), ["TransferInstruction_Reject"])
        self.assertEqual([x["reason"] for x in lines if "rejected" in x], [why])

    def test_a_route_to_ostia_is_rejected_with_the_reason_the_book_gives(self):
        self.book.claim = 25 * 10**8
        self.rejected("the route's fee is now 0.25 and the memo allows 0.2")

    def test_the_amount_must_reach_the_minimum_and_pass_the_fee(self):
        self.book.minimum = 4 * 10**10
        self.rejected("the least amount for this route is now 4")

    def test_a_direction_or_a_route_that_is_closed_is_rejected(self):
        self.book.out_open = False
        self.rejected("the route is not open now")

    def test_a_route_that_is_stopped_is_rejected(self):
        self.book.state = 2
        self.rejected("the route is not open now")

    def test_a_route_to_another_network_is_still_checked_with_checkout(self):
        self.views = [waiting(1, TKB, "3.0", {memo.REASON_KEY: OTHER_ROUTE})]
        self.poll()
        self.assertEqual(self.choices(), ["Intake_Hold"])
        self.assertIn(claimable.CHECK_OUT, self.book.selectors())
        self.assertNotIn(claimable.ASSETS, self.book.selectors())

    def test_a_plain_address_memo_is_held_for_the_router_with_the_ostia_route_text_as_its_label(self):
        self.views = [waiting(1, TKB, "3.0", {memo.REASON_KEY: ADDRESS})]
        self.poll()
        arguments = self.command()["choiceArgument"]
        text, fee = arguments["label"], 15 * 10**8
        found = memo.ROUTE.fullmatch(text)
        self.assertTrue(found, text)
        self.assertEqual((int(found.group(1)), found.group(2), int(found.group(3))), (LOCAL, "12" * 20, fee))   # Ostia's network, the memo's address, the live claim fee as the most fee
        self.assertEqual(arguments["recipient"], "7a" * 20)
        self.assertLess(int(found.group(4)), 2**64)

    def test_a_plain_memo_with_a_route_shaped_label_is_not_held(self):
        """The label key must not make a plain address memo pass for a route: its route fields would never be checked, and the claim the worker traces would not be the one that settles."""
        self.views = [waiting(1, TKB, "3.0", {memo.REASON_KEY: ADDRESS, memo.LABEL_KEY: OSTIA_ROUTE})]
        held, lines = self.poll()
        self.assertEqual((held, self.submitted), ([], []))
        self.assertTrue([x for x in lines if "pending" in x])

    def test_two_plain_memo_sends_of_one_address_get_two_labels(self):
        self.views = [waiting(1, TKB, "3.0", {memo.REASON_KEY: ADDRESS}), waiting(2, TKB, "3.0", {memo.REASON_KEY: ADDRESS})]
        self.poll()
        self.assertEqual(self.choices(), ["Intake_Hold", "Intake_Hold"])
        self.assertNotEqual(self.command(0)["choiceArgument"]["label"], self.command(1)["choiceArgument"]["label"])

    def test_a_plain_memo_with_the_route_closed_is_rejected_with_the_reason(self):
        self.book.out_open = False
        self.rejected("the route is not open now", waiting(1, TKB, "3.0", {memo.REASON_KEY: ADDRESS}))

    def test_a_plain_memo_for_the_zero_address_is_rejected(self):
        self.rejected("the memo's address is zero", waiting(1, TKB, "3.0", {memo.REASON_KEY: "0x" + "00" * 20}))

    def test_a_plain_memo_with_no_router_is_held_for_its_address_as_before(self):
        self.settings.router = None
        self.views = [waiting(1, TKB, "3.0", {memo.REASON_KEY: ADDRESS})]
        self.poll()
        self.assertEqual(self.command()["choiceArgument"], {"gatewayToken": TOKEN_TKB, "instruction": cid(1), "label": cid(1), "recipient": "12" * 20})


class LegCheck(HoldCase):
    def setUp(self):
        super().setUp()
        self.settings.router = ROUTER

    def test_right_after_a_hold_it_asks_the_builders_leg_check_with_the_claim_the_relayer_sends(self):
        self.views = [waiting(1, TKB, "3.0", {memo.REASON_KEY: OSTIA_ROUTE})]
        self.poll()
        self.assertEqual(len(self.legs), 1)
        call = self.legs[0]
        self.assertEqual((call["from"], call["to"]), ("0x" + "ca" * 20, ROUTER))
        data = bytes.fromhex(call["data"][2:])
        self.assertEqual(data[:4], b.keccak256(b"claimAndDeliver(string,address,uint256,address,uint256,uint64)")[:4])
        self.assertEqual(data, hold.encode_call("claimAndDeliver(string,address,uint256,address,uint256,uint64)", [ALICE, "0x" + "d1" * 20, 3 * 10**10, "0x" + "e3" * 20, 2 * 10**9, 17]))
        self.assertEqual(self.choices(), ["Intake_Hold"])

    def test_the_other_networks_claim_is_claim_and_bridge(self):
        self.views = [waiting(1, TKB, "3.0", {memo.REASON_KEY: OTHER_ROUTE})]
        self.poll()
        sig = "claimAndBridge(string,address,uint256,uint32,address,uint256,uint64)"
        self.assertEqual(bytes.fromhex(self.legs[0]["data"][2:]), hold.encode_call(sig, [ALICE, "0x" + "d1" * 20, 3 * 10**10, 0, "0x" + "e3" * 20, 2 * 10**9, 17]))

    def test_a_transfer_with_no_router_is_claimed_at_the_gateway_by_its_holder(self):
        self.settings.router = None
        self.views = [waiting(1, TKB, "3.0", {memo.REASON_KEY: ADDRESS})]
        self.poll()
        call = self.legs[0]
        self.assertEqual((call["from"], call["to"]), (ADDRESS, "0x" + "9c" * 20))
        self.assertEqual(bytes.fromhex(call["data"][2:]), hold.encode_call("claim(bytes32,address,uint256)", ["0x" + b.deposit_id_of(ALICE, cid(1)), "0x" + "d1" * 20, 3 * 10**10]))

    def test_the_encoding_is_abis_for_a_string_and_static_words(self):
        data = hold.encode_call("f(string,uint32)", ["ab", 5])
        self.assertEqual(data[:4], b.keccak256(b"f(string,uint32)")[:4])
        words = [data[4 + i:4 + i + 32] for i in range(0, len(data) - 4, 32)]
        self.assertEqual(words, [(64).to_bytes(32, "big"), (5).to_bytes(32, "big"), (2).to_bytes(32, "big"), b"ab".ljust(32, b"\0")])

    def test_a_leg_with_no_canton_side_drops_the_held_deposit_and_rejects_the_transfer_with_the_builders_reason(self):
        self.leg_answer = {"ok": False, "reason": "its deposit leg has no Canton side: the transfer is gone", "legs": []}
        self.views = [waiting(1, TKB, "3.0", {memo.REASON_KEY: OSTIA_ROUTE})]
        held, lines = self.poll()
        self.assertEqual(self.choices(), ["Intake_Hold", "HeldDeposit_Drop", "TransferInstruction_Reject"])
        self.assertEqual(self.command(1)["contractId"], "held0" + "0" * 60)
        self.assertEqual(held, [])
        self.assertEqual([x["reason"] for x in lines if "rejected" in x], ["its deposit leg has no Canton side: the transfer is gone"])
        self.assertEqual(self.templates[hold.HELD_DEPOSIT], [])

    def test_a_party_that_is_not_hosted_is_rejected_with_the_reason(self):
        self.leg_answer = {"ok": False, "reason": "your wallet's validator is not one that Ostia's blocks rely on", "legs": []}
        self.views = [waiting(1)]
        _, lines = self.poll()
        self.assertEqual([x["reason"] for x in lines if "rejected" in x], ["your wallet's validator is not one that Ostia's blocks rely on"])

    def test_a_leg_check_that_cannot_answer_leaves_the_deposit_held_and_asks_again_next_poll(self):
        self.leg_answer = RuntimeError("the leg check cannot be reached")
        self.views = [waiting(1)]
        held, lines = self.poll()
        self.assertEqual(self.choices(), ["Intake_Hold"])
        self.assertEqual([x["why"] for x in lines if "pending" in x], ["the leg check cannot be reached"])
        self.leg_answer = {"ok": True}
        self.poll()
        self.assertEqual((len(self.legs), self.choices()), (2, ["Intake_Hold"]))

    def test_a_refusal_right_after_the_hold_leaves_a_claim_that_is_in_a_block_alone(self):
        """The claim may already be in a block that is being proven: a drop or a reject now would make the builder drop the proof, as the recheck knows."""
        self.views = [waiting(1, TKB, "3.0", {memo.REASON_KEY: OSTIA_ROUTE})]
        self.used_latest = {b.deposit_id_of(ALICE, OSTIA_ROUTE)}
        self.leg_answer = {"ok": False, "reason": "its deposit leg has no Canton side: x", "legs": []}
        held, _ = self.poll()
        self.assertEqual(self.choices(), ["Intake_Hold"])
        self.assertEqual(len(held), 1)
        self.assertEqual(len(self.templates[hold.HELD_DEPOSIT]), 1)
        self.used_latest = set()   # the block was dropped: the recheck turns the transfer down
        self.poll()
        self.assertEqual(self.choices(), ["Intake_Hold", "HeldDeposit_Drop", "TransferInstruction_Reject"])

    def test_an_answer_that_says_unknown_is_a_yes(self):
        self.leg_answer = {"ok": True, "unknown": "the call does not run now"}
        self.views = [waiting(1)]
        self.poll()
        self.assertEqual(self.choices(), ["Intake_Hold"])


class Unreadable(HoldCase):
    """A transfer whose memo (or instrument, or minimum) cannot be read waits while it could still change, and is turned down once it ends within the settle margin: it is never left to end."""
    def setUp(self):
        super().setUp()
        self.settings.router = ROUTER

    def test_an_unreadable_memo_waits_while_the_transfer_has_time(self):
        self.views = [waiting(1, TKB, "3.0", {})]
        held, lines = self.poll()
        self.assertEqual((held, self.submitted), ([], []))
        self.assertEqual([x["why"] for x in lines if "pending" in x], ["the transfer has no memo"])

    def test_an_unreadable_memo_is_rejected_once_the_transfer_ends_within_the_margin(self):
        for what, meta, why in (("no memo", {}, "the transfer has no memo"), ("not an address", {memo.REASON_KEY: "hello"}, "the memo is not one EVM address (0x and 40 hex digits)"),
                                ("label", {memo.REASON_KEY: ADDRESS, memo.LABEL_KEY: "h1:x"}, memo.HOLDER_LABEL_REFUSED)):
            with self.subTest(what):
                self.setUp()
                self.views = [waiting(1, TKB, "3.0", meta, ends=timedelta(seconds=299))]
                _, lines = self.poll()
                self.assertEqual(self.choices(), ["TransferInstruction_Reject"])
                self.assertEqual([x["reason"] for x in lines if "rejected" in x], [why])
                self.views = [waiting(2, TKB, "3.0", meta, ends=timedelta(seconds=301))]
                self.submitted.clear()
                self.poll()
                self.assertEqual(self.submitted, [])

    def test_an_unregistered_instrument_is_rejected_at_the_end_too(self):
        other = {"admin": DSO, "id": "Other"}
        self.views = [waiting(1, other, "3.0", {memo.REASON_KEY: ADDRESS}, ends=timedelta(seconds=10))]
        _, lines = self.poll()
        self.assertEqual([x["reason"] for x in lines if "rejected" in x], ["the instrument is not a registered token"])

    def test_a_read_that_fails_is_never_a_reason_to_reject(self):
        self.book.down = True
        self.views = [waiting(1, TKB, "3.0", {memo.REASON_KEY: ADDRESS}, ends=timedelta(seconds=10))]
        self.poll()
        self.assertEqual(self.submitted, [])

    def test_a_rejection_that_fails_leaves_the_transfer_pending(self):
        self.views = [waiting(1, TKB, "3.0", {}, ends=timedelta(seconds=10))]
        with mock.patch.object(self.worker, "reject", side_effect=RuntimeError("the ledger did not answer")):
            _, lines = self.poll()
        self.assertEqual([x["why"] for x in lines if "pending" in x], ["the ledger did not answer"])


class Holds(HoldCase):
    """What the builder holds back (its status file) and what the hold mode holds itself, turned down at once with the reason."""
    def test_a_sender_the_builder_holds_back_is_turned_down_before_any_hold(self):
        until = NOW + timedelta(minutes=10)
        self.status["heldParties"] = {ALICE: {"until": iso(until), "strikes": 1}}
        self.views = [waiting(1), waiting(2, sender=BOB)]
        self.poll()
        self.assertEqual(self.choices(), ["TransferInstruction_Reject", "Intake_Hold"])
        self.assertEqual(self.command(0)["choiceArgument"]["extraArgs"]["meta"]["values"][intake.REJECT_KEY], f"this account is held back until {iso(until)}")

    def test_a_party_that_waits_for_a_trial_is_held_back_too_and_an_end_time_in_the_past_is_not(self):
        self.status["heldParties"] = {ALICE: {"waiting": True}, BOB: {"until": iso(NOW - timedelta(seconds=1)), "strikes": 1}}
        self.views = [waiting(1), waiting(2, sender=BOB)]
        _, lines = self.poll()
        self.assertEqual(self.choices(), ["TransferInstruction_Reject", "Intake_Hold"])
        self.assertEqual([x["reason"] for x in lines if "rejected" in x], ["this account is held back: the blocks try the accounts of a refused block a few at a time"])

    def test_an_instrument_the_builder_holds_back_is_turned_down_with_the_reason(self):
        self.status["heldInstruments"] = {f"{DSO}/Amulet": {"until": iso(NOW + timedelta(minutes=10))}}
        self.views = [waiting(1, CC, "12.5"), waiting(2, TKB)]
        _, lines = self.poll()
        self.assertEqual(self.choices(), ["TransferInstruction_Reject", "Intake_Hold"])
        self.assertEqual([x["reason"] for x in lines if "rejected" in x], ["this coin's registry is not answering now"])

    def test_a_status_that_cannot_be_read_holds_nothing_and_turns_nothing_down(self):
        self.status_error = "the builder's status cannot be read"
        self.views = [waiting(1)]
        _, lines = self.poll()
        self.assertEqual(self.submitted, [])
        self.assertEqual([x["why"] for x in lines if "pending" in x], ["the builder's status cannot be read"])

    def test_an_id_the_gateway_has_used_at_the_finalized_block_is_rejected(self):
        view = waiting(1)
        self.used_final = {b.deposit_id_of(ALICE, cid(1))}
        self.views = [view]
        _, lines = self.poll()
        self.assertEqual(self.choices(), ["TransferInstruction_Reject"])
        self.assertEqual([x["reason"] for x in lines if "rejected" in x], ["a deposit with this id was claimed already"])

    def test_the_status_file_is_the_builders_status_json(self):
        with tempfile.TemporaryDirectory() as d:
            read = hold.builder_status(d)
            with self.assertRaises(RuntimeError):
                read()
            Path(d, "status.json").write_text(json.dumps({"state": "running", "heldParties": {ALICE: {"waiting": True}}}))
            self.assertEqual(read(), {"heldParties": {ALICE: {"waiting": True}}, "heldInstruments": {}})
            Path(d, "status.json").write_text("{")
            with self.assertRaises(RuntimeError):
                read()

    def test_the_held_instruments_are_read_as_an_object_keyed_by_admin_and_id(self):
        held = {f"{DSO}/Amulet": {"until": "2026-12-02T12:10:00Z"}}
        with tempfile.TemporaryDirectory() as d:
            read = hold.builder_status(d)
            Path(d, "status.json").write_text(json.dumps({"heldParties": {}, "heldInstruments": held}))
            self.assertEqual(read(), {"heldParties": {}, "heldInstruments": held})
            Path(d, "status.json").write_text(json.dumps({"heldParties": {}, "heldInstruments": {}}))
            self.assertEqual(read()["heldInstruments"], {})
            Path(d, "status.json").write_text(json.dumps({"heldParties": {}, "heldInstruments": None}))
            self.assertEqual(read()["heldInstruments"], {})

    def test_a_held_instruments_that_is_not_an_object_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            read = hold.builder_status(d)
            for bad in ([f"{DSO}/Amulet"], [], [{"admin": DSO, "id": "Amulet", "until": "2026-12-02T12:10:00Z"}], "x", 1, True):
                with self.subTest(bad=bad):
                    Path(d, "status.json").write_text(json.dumps({"heldParties": {}, "heldInstruments": bad}))
                    with self.assertRaises(RuntimeError):
                        read()
            for bad in ([ALICE], [], "x"):
                with self.subTest(parties=bad):
                    Path(d, "status.json").write_text(json.dumps({"heldParties": bad, "heldInstruments": {}}))
                    with self.assertRaises(RuntimeError):
                        read()

    def test_an_instrument_held_under_the_admin_alone_is_not_a_hold(self):
        self.status["heldInstruments"] = {DSO: {"until": iso(NOW + timedelta(minutes=10))}}
        self.views = [waiting(1, CC, "12.5")]
        self.poll()
        self.assertEqual(self.choices(), ["Intake_Hold"])

    def test_an_instrument_held_with_no_readable_end_is_held_back(self):
        self.status["heldInstruments"] = {f"{DSO}/Amulet": {}}
        self.views = [waiting(1, CC, "12.5")]
        _, lines = self.poll()
        self.assertEqual([x["reason"] for x in lines if "rejected" in x], ["this coin's registry is not answering now"])


class Recheck(HoldCase):
    def setUp(self):
        super().setUp()
        self.settings.router = ROUTER
        self.view = waiting(1, TKB, "3.0", {memo.REASON_KEY: OSTIA_ROUTE})
        self.views = [self.view]
        self.held_of(self.view)

    def test_a_held_deposit_that_can_still_be_claimed_is_left_alone_and_the_leg_is_asked_again(self):
        held, _ = self.poll()
        self.assertEqual((self.submitted, held, len(self.legs)), ([], [], 1))

    def test_a_deposit_whose_book_changed_is_dropped_and_its_transfer_rejected(self):
        self.book.claim = 25 * 10**8
        _, lines = self.poll()
        self.assertEqual(self.choices(), ["HeldDeposit_Drop", "TransferInstruction_Reject"])
        self.assertEqual([x["reason"] for x in lines if "rejected" in x], ["the route's fee is now 0.25 and the memo allows 0.2"])

    def test_a_leg_the_builder_would_leave_out_is_dropped_and_rejected(self):
        self.leg_answer = {"ok": False, "reason": "its deposit leg has no Canton side: x", "legs": []}
        self.poll()
        self.assertEqual(self.choices(), ["HeldDeposit_Drop", "TransferInstruction_Reject"])

    def test_a_sender_held_since_it_was_held_is_dropped_and_rejected(self):
        self.status["heldParties"] = {ALICE: {"until": iso(NOW + timedelta(minutes=5)), "strikes": 1}}
        self.poll()
        self.assertEqual(self.choices(), ["HeldDeposit_Drop", "TransferInstruction_Reject"])

    def test_a_holder_who_is_no_longer_verified_is_dropped_and_rejected(self):
        # a pinned instrument: the holder memo's holder must be verified by the gate's token on each check
        from test_intake import GATE, HOLDER_MEMO, PIN, FakeChain
        self.templates[hold.HELD_DEPOSIT] = []
        chain = FakeChain(verified=())
        self.templates[intake.CHAIN] = [template("00" + "c1" * 34, pins=[PIN], **FIELDS)]
        self.settings.verify = chain.call
        view = waiting(2, TKB, "10.0", {memo.REASON_KEY: HOLDER_MEMO})
        self.views = [view]
        held = self.held_of(view)
        held["createArgument"]["label"], held["createArgument"]["recipient"] = HOLDER_MEMO, GATE
        _, lines = self.poll()
        self.assertEqual(self.choices(), ["HeldDeposit_Drop", "TransferInstruction_Reject"])
        self.assertEqual([x["reason"] for x in lines if "rejected" in x], ["the holder is not verified for the gate's token"])

    def test_a_deposit_whose_claim_is_in_a_block_above_the_finalized_one_is_left_alone_whatever_changed(self):
        deposit_id = b.deposit_id_of(ALICE, OSTIA_ROUTE)
        self.used_latest = {deposit_id}   # the claim is in reth's newest block, which is not final yet
        self.book.claim, self.book.out_open = 25 * 10**8, False
        self.status["heldParties"] = {ALICE: {"until": iso(NOW + timedelta(minutes=5)), "strikes": 1}}
        self.view["interfaceViews"][0]["viewValue"]["transfer"]["executeBefore"] = iso(NOW + timedelta(seconds=10))
        self.leg_answer = {"ok": False, "reason": "no", "legs": []}
        self.poll()
        self.assertEqual((self.submitted, self.legs, self.book.calls), ([], [], []))
        self.views = []   # even a transfer that is gone (a withdraw while the block is proven) is the builder's to handle
        self.poll()
        self.assertEqual(self.submitted, [])

    def test_a_claim_that_lands_in_a_block_while_the_deposit_is_checked_is_left_alone(self):
        """The relayer's claim is sealed between the first in_block read and the builder's answer ("id used" from the gateway, a refusal of the leg): the proof is not dropped."""
        from test_intake import GATE, HOLDER_MEMO, PIN, FakeChain
        self.templates[intake.CHAIN] = [template("00" + "c1" * 34, pins=[PIN], **FIELDS)]
        self.settings.verify = FakeChain().call   # the holder is verified
        view = waiting(2, TKB, "10.0", {memo.REASON_KEY: HOLDER_MEMO})
        self.views = [view]
        held = self.held_of(view)["createArgument"]
        held["label"], held["recipient"], held["depositId"] = HOLDER_MEMO, GATE, b.deposit_id_of(ALICE, HOLDER_MEMO)
        refusal = {"ok": False, "reason": "the gate refuses this claim now: execution reverted (id used)", "legs": []}

        def sealed(call):
            self.used_latest = {held["depositId"]}   # the builder sealed the block with the claim just now
            return refusal
        self.leg_answer = sealed
        self.poll()
        self.assertEqual(self.choices(), [])
        self.assertEqual(len(self.legs), 1)
        self.leg_answer = refusal   # the block is refused, the claim is gone from reth's newest block: now the refusal stands
        self.used_latest = set()
        self.poll()
        self.assertEqual(self.choices(), ["HeldDeposit_Drop", "TransferInstruction_Reject"])

    def test_a_refusal_whose_block_state_cannot_be_read_stays_pending(self):
        deposit_id = b.deposit_id_of(ALICE, OSTIA_ROUTE)
        reads = iter([False, RuntimeError("reth is down")])

        def latest(_):
            read = next(reads, RuntimeError("reth is down"))
            if isinstance(read, Exception):
                raise read
            return read
        self.config.used_latest = latest
        self.book.claim = 25 * 10**8
        self.poll()   # the first read says: not in a block; the refusal's second read fails
        self.assertEqual(self.choices(), [])

    def test_once_the_claim_is_final_the_deposit_is_checked_again(self):
        deposit_id = b.deposit_id_of(ALICE, OSTIA_ROUTE)
        self.used_latest = {deposit_id}
        self.book.claim = 25 * 10**8
        self.poll()
        self.assertEqual(self.submitted, [])
        self.used_latest = set()   # the block was refused: the claim is gone from reth's newest block
        self.poll()
        self.assertEqual(self.choices(), ["HeldDeposit_Drop", "TransferInstruction_Reject"])

    def test_a_deposit_whose_id_is_used_at_the_finalized_block_and_so_at_the_latest_is_dropped_and_rejected(self):
        deposit_id = b.deposit_id_of(ALICE, OSTIA_ROUTE)
        self.used_latest = self.used_final = {deposit_id}   # another settlement of the same id is final: this claim is not the one in a block
        _, lines = self.poll()
        self.assertEqual(self.choices(), ["HeldDeposit_Drop", "TransferInstruction_Reject"])
        self.assertEqual([x["reason"] for x in lines if "rejected" in x], ["a deposit with this id was claimed already"])

    def test_the_end_time_is_bounded_by_the_builders_margin_and_never_a_wider_one(self):
        self.view["interfaceViews"][0]["viewValue"]["transfer"]["executeBefore"] = iso(NOW + timedelta(seconds=301))
        self.poll()
        self.assertEqual(self.submitted, [])
        self.view["interfaceViews"][0]["viewValue"]["transfer"]["executeBefore"] = iso(NOW + timedelta(seconds=299))
        _, lines = self.poll()
        self.assertEqual(self.choices(), ["HeldDeposit_Drop", "TransferInstruction_Reject"])
        self.assertEqual([x["reason"] for x in lines if "rejected" in x], ["the transfer ends before a block can carry it"])

    def test_a_new_transfer_inside_the_margin_is_rejected_without_a_hold(self):
        self.templates[hold.HELD_DEPOSIT], self.submitted[:] = [], []
        self.views = [waiting(2, ends=timedelta(seconds=200))]
        self.poll()
        self.assertEqual(self.choices(), ["TransferInstruction_Reject"])

    def test_ostia_is_read_for_the_recheck_through_the_finalized_readers_only(self):
        used_calls = []
        self.settings.used = lambda i: used_calls.append(i) or False
        self.poll()
        self.assertEqual(used_calls, [b.deposit_id_of(ALICE, OSTIA_ROUTE)])


class TakeBack(HoldCase):
    def setUp(self):
        super().setUp()
        self.view = waiting(1)
        self.held_of(self.view)
        self.views = []   # the transfer is gone
        self.archiving = {11: ("TransferInstruction_Withdraw", cid(1))}
        self.archived_by = {cid(1): 11}

    def test_a_withdrawn_transfer_drops_the_held_deposit_and_holds_the_sender_for_the_cool_down(self):
        _, lines = self.poll()
        self.assertEqual(self.choices(), ["HeldDeposit_Drop"])
        self.assertTrue([x for x in lines if x.get("heldBack") == ALICE])
        self.views = [waiting(2), waiting(3, sender=BOB)]
        self.submitted.clear()
        self.now = NOW + timedelta(seconds=599)
        self.poll()
        self.assertEqual(self.choices(), ["TransferInstruction_Reject", "Intake_Hold"])
        self.assertIn("held back until", self.command(0)["choiceArgument"]["extraArgs"]["meta"]["values"][intake.REJECT_KEY])

    def test_the_strike_record_is_forgotten_once_the_held_deposit_is_off_the_ledger(self):
        with mock.patch.object(self.worker, "drop", side_effect=RuntimeError("the ledger did not answer")):
            self.poll()
        self.assertEqual(self.worker.struck, {cid(1)})
        self.templates[hold.HELD_DEPOSIT] = []   # the drop went through (or the deposit ended some other way)
        self.poll()
        self.assertEqual(self.worker.struck, set())

    def test_a_take_back_is_one_strike_however_often_a_drop_that_fails_is_tried(self):
        with mock.patch.object(self.worker, "drop", side_effect=RuntimeError("the ledger did not answer")):
            for _ in range(5):
                _, lines = self.poll()
        self.assertEqual(self.worker.holds.strikes, {ALICE: 1})
        self.assertEqual(self.worker.holds.until[ALICE], NOW.timestamp() + 600)
        self.assertEqual(len([x for x in lines if "heldBack" in x]), 0)   # told once, at the first poll
        self.poll()   # the drop works now: still the one strike
        self.assertEqual((self.choices(), self.worker.holds.strikes), (["HeldDeposit_Drop"], {ALICE: 1}))

    def test_the_cool_down_cannot_overflow(self):
        holds = hold.Holds(600.0, lambda: 0.0)
        for _ in range(2000):
            holds.add(ALICE)
        self.assertEqual(holds.until[ALICE], 86400.0)

    def test_the_hold_ends_after_the_cool_down_and_doubles_on_the_next_take_back(self):
        self.poll()
        self.now = NOW + timedelta(seconds=601)
        self.views = [waiting(2)]
        self.submitted.clear()
        self.poll()
        self.assertEqual(self.choices(), ["Intake_Hold"])
        # a second take-back: held for twice as long
        self.views = []
        self.archived_by[cid(2)] = 12
        self.archiving[12] = ("TransferInstruction_Withdraw", cid(2))
        self.submitted.clear()
        self.poll()
        self.assertEqual(self.choices(), ["HeldDeposit_Drop"])
        self.views = [waiting(3)]
        self.submitted.clear()
        self.now += timedelta(seconds=1199)
        self.poll()
        self.assertEqual(self.choices(), ["TransferInstruction_Reject"])
        self.submitted.clear()
        self.now += timedelta(seconds=2)
        self.poll()
        self.assertEqual(self.choices(), ["Intake_Hold"])

    def test_the_hold_is_never_longer_than_a_day(self):
        holds = hold.Holds(600.0, lambda: 0.0)
        for _ in range(12):
            holds.add(ALICE)
        self.assertEqual(holds.until[ALICE], 86400.0)

    def test_a_reject_and_an_admins_update_hold_nobody(self):
        for choice in ("TransferInstruction_Reject", "TransferInstruction_Update"):
            with self.subTest(choice=choice):
                self.archiving[11] = (choice, cid(1))
                self.submitted.clear()
                self.templates[hold.HELD_DEPOSIT] = []
                self.held_of(self.view)
                self.poll()
                self.assertEqual(self.choices(), ["HeldDeposit_Drop"])
                self.views = [waiting(5)]
                self.submitted.clear()
                self.poll()
                self.assertEqual(self.choices(), ["Intake_Hold"])
                self.views = []

    def test_a_transfer_whose_ending_choice_cannot_be_read_yet_keeps_its_held_deposit(self):
        self.archived_by = {}
        _, lines = self.poll()
        self.assertEqual(self.submitted, [])
        self.assertTrue([x for x in lines if "pending" in x])

    def stale_views(self):
        """The poll read the transfer, then the sender withdrew it: the views still show it waiting, the ledger says it was archived by the withdraw."""
        self.views = [self.view]

    def test_a_take_back_after_the_views_were_read_holds_the_sender_whatever_refuses_the_deposit(self):
        for why in ("leg", "ends", "sender"):
            with self.subTest(why=why):
                self.setUp()
                self.stale_views()
                if why == "leg":
                    self.leg_answer = {"ok": False, "reason": "its deposit leg has no Canton side: x", "legs": []}
                elif why == "ends":
                    self.config.margin = 10 * 86400.0
                else:
                    self.status["heldParties"] = {ALICE: {"until": iso(NOW + timedelta(minutes=5)), "strikes": 1}}
                _, lines = self.poll()
                self.assertEqual(self.choices(), ["HeldDeposit_Drop"])   # the transfer is gone: nothing to reject
                self.assertTrue([x for x in lines if x.get("heldBack") == ALICE])
                self.leg_answer, self.config.margin, self.status["heldParties"] = {"ok": True}, 300.0, {}
                self.views = [waiting(2), waiting(3, sender=BOB)]
                self.submitted.clear()
                self.now = NOW + timedelta(seconds=599)
                self.poll()
                self.assertEqual(self.choices(), ["TransferInstruction_Reject", "Intake_Hold"])
                self.assertIn("held back until", self.command(0)["choiceArgument"]["extraArgs"]["meta"]["values"][intake.REJECT_KEY])

    def test_a_refused_deposit_whose_transfer_ended_by_another_choice_is_dropped_and_holds_nobody(self):
        self.stale_views()
        self.leg_answer = {"ok": False, "reason": "its deposit leg has no Canton side: x", "legs": []}
        self.archiving[11] = ("TransferInstruction_Reject", cid(1))
        _, lines = self.poll()
        self.assertEqual(self.choices(), ["HeldDeposit_Drop"])
        self.assertFalse([x for x in lines if "heldBack" in x])
        self.views = [waiting(2)]
        self.submitted.clear()
        self.leg_answer = {"ok": True}
        self.poll()
        self.assertEqual(self.choices(), ["Intake_Hold"])

    def test_a_refused_deposit_whose_transfer_is_still_there_is_dropped_and_rejected_as_before(self):
        self.stale_views()
        self.archived_by = {}
        self.leg_answer = {"ok": False, "reason": "its deposit leg has no Canton side: x", "legs": []}
        _, lines = self.poll()
        self.assertEqual(self.choices(), ["HeldDeposit_Drop", "TransferInstruction_Reject"])
        self.assertFalse([x for x in lines if "heldBack" in x])

    def test_a_refused_deposit_whose_ending_cannot_be_read_keeps_its_held_deposit(self):
        self.stale_views()
        self.leg_answer = {"ok": False, "reason": "its deposit leg has no Canton side: x", "legs": []}
        self.archiving = {}   # the read of the archiving update fails
        with mock.patch.object(self.worker, "archiving_choice", side_effect=RuntimeError("the ledger did not answer")):
            _, lines = self.poll()
        self.assertEqual(self.submitted, [])
        self.assertTrue([x for x in lines if "pending" in x])

    def test_the_hold_is_forgotten_on_a_restart(self):
        self.poll()
        self.worker = self.make_worker()
        self.views = [waiting(2)]
        self.submitted.clear()
        self.poll()
        self.assertEqual(self.choices(), ["Intake_Hold"])


class LegCheckClient(unittest.TestCase):
    def test_it_posts_the_call_to_the_builders_leg_check_and_returns_the_answer(self):
        seen = []

        def handle(method, path, body, headers):
            seen.append((method, path, body))
            return 200, {"ok": False, "reason": "nope", "legs": []}
        server = Server(handle)
        self.addCleanup(server.stop)
        call = {"from": "0x" + "ca" * 20, "to": ROUTER, "data": "0x01"}
        self.assertEqual(hold.leg_check_client(server.url)(call), {"ok": False, "reason": "nope", "legs": []})
        self.assertEqual(seen, [("POST", "/v1/leg-check", call)])

    def test_a_check_that_does_not_answer_is_a_runtime_error_that_names_no_url(self):
        server = Server(lambda *a: (503, {}))
        self.addCleanup(server.stop)
        with self.assertRaises(RuntimeError) as caught:
            hold.leg_check_client(server.url)({"from": "0x" + "ca" * 20})
        self.assertNotIn(server.url, str(caught.exception))


if __name__ == "__main__":
    unittest.main()
