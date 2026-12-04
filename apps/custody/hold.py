"""The custody worker, the hold mode (`--hold`): the entry of the atomic entry design. See README.md.

It makes the same checks as the intake, then notes the transfer with `Intake_Hold` and never accepts it: the block that records the claim accepts it. It then asks the builder's leg check,
the builder's holds (its status file) and the gateway's used ids, and turns a transfer that would not settle down at once, with the reason. It is exclusive with the accept mode.
"""
import hashlib, json, sys, urllib.error
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path
from typing import Callable, Optional

sys.path.insert(0, str(Path(__file__).resolve().parent))
import intake as it
import memo as memos
import claimable
b = it.b

HELD_DEPOSIT = it.PKG + "HeldDeposit"
WITHDRAW = "TransferInstruction_Withdraw"
COOLDOWN_CAP = 86400.0   # the longest a sender is held for one take-back, as the builder's cap
EVERYTHING = {"cumulative": [{"identifierFilter": {"WildcardFilter": {"value": {"includeCreatedEventBlob": False}}}}]}
LEG_CHECK_SECONDS = 30
ENDS_SOON = "the transfer ends before a block can carry it"
TRIAL = "this account is held back: the blocks try the accounts of a refused block a few at a time"
REGISTRY_HELD = "this coin's registry is not answering now"
DEFAULT_FROM = "0x" + "00" * 19 + "01"   # the leg check only traces the call: any address will do


def stamp(t: datetime) -> str:
    return t.astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def parse_time(text) -> Optional[datetime]:
    try:
        t = datetime.fromisoformat(text.replace("Z", "+00:00"))
    except (AttributeError, ValueError):
        return None
    return t if t.tzinfo else t.replace(tzinfo=timezone.utc)


class Holds:
    """The senders the hold mode itself turns down after a take-back: for the cool-down, doubling with each one up to a day, as the builder holds a party. In memory only: a restart forgets them."""
    def __init__(self, cooldown: float, clock):
        self.cooldown, self.clock = cooldown, clock
        self.until: dict = {}
        self.strikes: dict = {}

    def add(self, party: str) -> float:
        self.strikes[party] = self.strikes.get(party, 0) + 1
        self.until[party] = self.clock() + min(self.cooldown * 2 ** min(self.strikes[party] - 1, 64), max(self.cooldown, COOLDOWN_CAP))   # the exponent is clamped: a float cannot hold 2**1024
        return self.until[party]

    def held_until(self, party: str) -> Optional[float]:
        t = self.until.get(party)
        return t if t is not None and t > self.clock() else None


@dataclass
class Config:
    """What the hold mode needs besides the settings of the intake: `used_latest` (a deposit id -> whether the gateway has used it at reth's newest block), `leg_check` (a call -> the builder's answer),
    `builder_status` (-> {"heldParties", "heldInstruments"}), the builder's settle margin and cool-down, the address the claim is traced from, the gateway's address on Ostia and the clock."""
    used_latest: Optional[Callable] = None
    leg_check: Optional[Callable] = None
    builder_status: Optional[Callable] = None
    margin: float = 300.0
    cooldown: float = 600.0
    claim_from: str = DEFAULT_FROM
    gateway_address: Optional[str] = None
    clock: Callable = field(default=lambda: datetime.now(timezone.utc))


def encode_call(signature: str, args: list) -> bytes:
    """The call data of `signature` (address, bytes32, uintN and string arguments) with `args`: a hex string for an address or bytes32, an int for a uint, a str for a string."""
    types = signature[signature.index("(") + 1:-1].split(",")
    head, tail = [], b""
    for kind, value in zip(types, args):
        if kind == "string":
            raw = value.encode()
            head.append((32 * len(types) + len(tail)).to_bytes(32, "big"))
            tail += len(raw).to_bytes(32, "big") + raw.ljust((len(raw) + 31) // 32 * 32, b"\0")
        elif kind == "address":
            head.append(bytes(12) + bytes.fromhex(value[2:]))
        elif kind == "bytes32":
            head.append(bytes.fromhex(value[2:]))
        elif kind.startswith("uint"):
            head.append(int(value).to_bytes(32, "big"))
        else:
            raise ValueError(f"unsupported type {kind}")
    return b.keccak256(signature.encode())[:4] + b"".join(head) + tail


def builder_status(work_dir: str):
    """A function that reads what the builder holds back from its status file (`status.json` in the work folder): {"heldParties": {party: {"until", "strikes"}}, "heldInstruments": {"<admin>/<id>": {"until"}}}, each
    an object ({} when none). A file that cannot be read, or a field that is not an object, is a RuntimeError."""
    path = Path(work_dir) / "status.json"

    def read() -> dict:
        try:
            doc = json.loads(path.read_text())
        except (OSError, ValueError):
            raise RuntimeError("the builder's status cannot be read") from None
        if not isinstance(doc, dict):
            raise RuntimeError("the builder's status cannot be read")
        rows = []
        for field in ("heldParties", "heldInstruments"):   # each an object (none held: {} or left out); the instruments keyed "<admin>/<id>", as the parties are keyed by party
            found = doc.get(field)
            found = {} if found is None else found
            if not isinstance(found, dict):
                raise RuntimeError("the builder's status cannot be read")
            rows.append(found)
        parties, instruments = rows
        return {"heldParties": parties, "heldInstruments": instruments}
    return read


def leg_check_client(url: str):
    """A function from a call ({"from", "to", "data"}) to the builder's answer (`POST /v1/leg-check`, on this machine). Anything but an answer is a RuntimeError that does not name the URL."""
    def check(call: dict) -> dict:
        try:
            answer = b.post_json(url.rstrip("/") + "/v1/leg-check", call, {}, timeout=LEG_CHECK_SECONDS)
        except urllib.error.HTTPError as e:
            e.close()
            raise RuntimeError("the builder's leg check did not answer") from None
        except (OSError, ValueError):
            raise RuntimeError("the builder's leg check cannot be reached") from None
        if not isinstance(answer, dict) or not isinstance(answer.get("ok"), bool):
            raise RuntimeError("the builder's leg check gave an answer that is not one")
        return answer
    return check


REQUIRED = (("leg_check_url", "--leg-check-url"), ("work_dir", "--work-dir"), ("ostia_rpc", "--ostia-rpc"), ("gateway_address", "--gateway-address"), ("reth_rpc", "--reth-rpc"))


def check_args(args) -> None:
    """The hold mode refuses to start beside the accept mode, and without what it must read: the builder's leg check and status, Ostia, the gateway and reth."""
    if args.intake:
        raise SystemExit("--hold and --intake cannot run beside each other: the hold mode never accepts, and the accept mode would take a transfer outside a block")
    for name, flag in REQUIRED:
        if not getattr(args, name):
            raise SystemExit(f"--hold needs {flag}")


def settings_of(args) -> "it.Settings":
    """The intake's settings, with every read of Ostia (the book, the gate, the used ids) at the finalized block, and a route to Ostia's own network checked on the book's delivery terms."""
    settings = it.settings_of(args, "finalized")
    settings.deliver_here = True
    return settings


def config_of(args) -> Config:
    try:
        address = memos.address_of(args.gateway_address)
    except memos.Unreadable:
        raise SystemExit("--gateway-address must be an EVM address (0x and 40 hex digits)") from None
    claim_from = DEFAULT_FROM
    if args.claim_from:
        try:
            claim_from = "0x" + memos.address_of(args.claim_from)
        except memos.Unreadable:
            raise SystemExit("--claim-from must be an EVM address (0x and 40 hex digits)") from None
    if args.settle_margin_seconds < 0 or args.exclude_cooldown_seconds < 0:
        raise SystemExit("--settle-margin-seconds and --exclude-cooldown-seconds are not negative")
    return Config(used_latest=it.gateway_used(args.reth_rpc, address, "latest"), leg_check=leg_check_client(args.leg_check_url), builder_status=builder_status(args.work_dir),
                  margin=args.settle_margin_seconds, cooldown=args.exclude_cooldown_seconds, claim_from=claim_from, gateway_address="0x" + address)


class Hold(it.Intake):
    def __init__(self, ledger: "b.Ledger", settings: "it.Settings", config: Config, send=None, contexts=it.Contexts):
        super().__init__(ledger, settings, send, contexts)
        self.config = config
        self.holds = Holds(config.cooldown, lambda: config.clock().timestamp())
        self.struck: set = set()   # the transfers whose take-back has struck the sender already: one take-back is one strike, however often a drop that fails is tried again
        self.status_now = None

    # ---- reading the ledger

    def instructions(self) -> dict:
        """{instruction: (transfer, status tag)} of every transfer instruction the gateway sees."""
        found = {}
        for cid, view in self.ledger.interface_views(it.TRANSFER_INSTRUCTION):
            transfer = view.get("transfer") if isinstance(view, dict) else None
            status = view.get("status") if isinstance(view, dict) else None
            if isinstance(transfer, dict):
                found[cid] = (transfer, status.get("tag") if isinstance(status, dict) else None)
        return found

    def held_deposits(self) -> list:
        return [h for h in self.ledger.active(HELD_DEPOSIT) if h.get("gateway") == self.settings.gateway]

    def archiving_choice(self, instruction: str) -> Optional[str]:
        """The choice that archived the transfer instruction, read as the gateway sees it; None when that cannot be read yet."""
        body = {"contractId": instruction, "eventFormat": {"filtersByParty": {self.settings.gateway: EVERYTHING}, "verbose": False}}
        archived = (it.call(self.ledger, "/v2/events/events-by-contract-id", body).get("archived") or {}).get("archivedEvent")
        offset = archived.get("offset") if isinstance(archived, dict) else None
        if type(offset) is not int:
            return None
        update = {"offset": offset, "updateFormat": {"includeTransactions": {"eventFormat": {"filtersByParty": {self.settings.gateway: EVERYTHING}, "verbose": False},
                                                                             "transactionShape": "TRANSACTION_SHAPE_LEDGER_EFFECTS"}}}
        found = it.call(self.ledger, "/v2/updates/update-by-offset", update)
        tx = (found.get("update") or {}).get("Transaction", {}).get("value")
        for e in (tx or {}).get("events", []):
            ex = e.get("ExercisedEvent")
            if isinstance(ex, dict) and ex.get("contractId") == instruction and ex.get("consuming") and isinstance(ex.get("choice"), str):
                return ex["choice"]
        return None

    # ---- what would not settle

    def status(self) -> dict:
        if self.status_now is None:
            self.status_now = self.config.builder_status()
        return self.status_now

    def held_back(self, sender: str, instrument: dict) -> Optional[str]:
        """Why this sender or this instrument is turned down now (the builder's holds and the hold mode's own take-back holds), or None."""
        now, status = self.config.clock(), self.status()
        mine = self.holds.held_until(sender)
        if mine is not None:
            return f"this account is held back until {stamp(datetime.fromtimestamp(mine, timezone.utc))}"
        entry = status["heldParties"].get(sender)
        if entry is not None:
            until = parse_time((entry or {}).get("until")) if isinstance(entry, dict) else None
            if until is None:
                return TRIAL
            if until > now:
                return f"this account is held back until {stamp(until)}"
        entry = status["heldInstruments"].get(f"{instrument['admin']}/{instrument['id']}")
        if entry is not None:
            until = parse_time(entry.get("until")) if isinstance(entry, dict) else None
            if until is None or until > now:
                return REGISTRY_HELD
        return None

    def ends_soon(self, transfer: dict) -> bool:
        """Whether the transfer ends within the settle margin (or has ended): no block can carry it any more."""
        ends = parse_time(transfer.get("executeBefore"))
        return ends is not None and (ends - self.config.clock()).total_seconds() < self.config.margin

    def vet(self, transfer: dict, entry: dict, label: str, deposit_id: str) -> None:
        """Nothing when the transfer can settle as it stands, else a `claimable.Refused` that says why (it is rejected, so the coin goes back at once); a RuntimeError when a read fails."""
        why = self.held_back(transfer["sender"], transfer["instrumentId"])
        if why:
            raise claimable.Refused(why)
        self.claimable(entry, transfer, label)
        if self.ends_soon(transfer):
            raise claimable.Refused(ENDS_SOON)
        if self.settings.used is not None and self.settings.used(deposit_id):
            raise claimable.Refused("a deposit with this id was claimed already")

    def in_block(self, deposit_id: str) -> bool:
        """Whether the claim of this deposit is in a block above the finalized one: its id is used at reth's newest block and not at the finalized one."""
        if self.config.used_latest is None or not self.config.used_latest(deposit_id):
            return False
        return self.settings.used is None or not self.settings.used(deposit_id)

    def claim_call(self, entry: dict, transfer: dict, label: str, recipient: str, pin) -> dict:
        """The call the relayer would send for this deposit, as the builder's leg check takes it."""
        units, sender, wrapped = b.base_units(transfer["amount"]), transfer["sender"], "0x" + entry["evmToken"]
        route = memos.ROUTE.fullmatch(label)
        who, to = self.config.claim_from, None
        if pin is not None:
            to, data = "0x" + pin[1], encode_call("claimIn(string,string,uint256)", [sender, label, units])
        elif route is not None:
            network, dest, max_fee, nonce = int(route.group(1)), "0x" + route.group(2), int(route.group(3)), int(route.group(4))
            to = self.settings.router
            if network == self.settings.ostia.local_network():
                data = encode_call("claimAndDeliver(string,address,uint256,address,uint256,uint64)", [sender, wrapped, units, dest, max_fee, nonce])
            else:
                data = encode_call("claimAndBridge(string,address,uint256,uint32,address,uint256,uint64)", [sender, wrapped, units, network, dest, max_fee, nonce])
        else:   # no router: the holder claims at the gateway
            to, who = self.config.gateway_address, "0x" + recipient
            data = encode_call("claim(bytes32,address,uint256)", ["0x" + b.deposit_id_of(sender, label), wrapped, units])
        return {"from": who, "to": to, "data": "0x" + data.hex()}

    def leg(self, entry: dict, transfer: dict, label: str, recipient: str, pin) -> None:
        """Asks the builder's leg check with the claim the relayer would send. A Refused when it would leave the leg out; a RuntimeError when it does not answer."""
        answer = self.config.leg_check(self.claim_call(entry, transfer, label, recipient, pin))
        if answer.get("ok") is False:
            raise claimable.Refused(b.bounded_text(str(answer.get("reason") or "the builder would leave this deposit out of a block")))

    def for_router(self, cid: str, entry: dict, label: str, recipient: str, pin) -> tuple:
        """A plain address memo is held for the router, with the router's Ostia route text as its label, at the live claim fee as its most fee: it is delivered too."""
        if self.settings.router is None or pin is not None or memos.route_parts(label) is not None:
            return label, recipient
        if not int(recipient, 16):
            raise claimable.Refused("the memo's address is zero")
        ostia = self.settings.ostia
        erc20 = memos.address_of("0x" + entry["evmToken"])
        network, fee = ostia.local_network(), ostia.delivery(erc20).fee
        nonce = int.from_bytes(hashlib.sha256(cid.encode()).digest()[:8], "big")
        return f"r1:{network}:0x{recipient}:{fee}:{nonce}", memos.address_of(self.settings.router)

    # ---- one poll

    def drop(self, held: dict, why: str) -> None:
        self.send({"ExerciseCommand": {"templateId": HELD_DEPOSIT, "contractId": held["contractId"], "choice": "HeldDeposit_Drop", "choiceArgument": {}}}, [])
        it.say({"dropped": held["contractId"], "instruction": held["instruction"], "why": why})

    def pending(self, cid: str, e: Exception) -> None:
        why = str(e) if isinstance(e, (memos.Unreadable, RuntimeError)) else f"{type(e).__name__}: {e}"
        why = b.bounded_text(why)
        if (cid, why) not in self.told:
            self.told.add((cid, why))
            it.say({"pending": cid, "why": why})

    def took_back(self, held: dict) -> Optional[str]:
        """The choice that archived the held deposit's transfer, read as the gateway sees it (None while the transfer is still on the ledger). A withdraw by its sender holds the sender for the cool-down."""
        cid = held["instruction"]
        choice = self.archiving_choice(cid)
        if choice == WITHDRAW and cid not in self.struck:
            self.struck.add(cid)
            until = self.holds.add(held["sender"])
            it.say({"heldBack": held["sender"], "instruction": cid, "until": stamp(datetime.fromtimestamp(until, timezone.utc))})
        return choice

    def recheck(self, held: dict, views: dict, entries: dict, pins: dict, contexts) -> None:
        cid, deposit_id = held["instruction"], held["depositId"]
        try:
            if self.in_block(deposit_id):   # the block that carries its claim is being proven: a drop or a reject now would make the builder drop the proof
                return
            present = views.get(cid)
            if present is None or present[1] != it.WAITING or present[0].get("receiver") != self.settings.gateway:
                if present is None and self.took_back(held) is None:   # the transfer is gone: the choice that archived it says whether its sender took it back
                    raise RuntimeError("the choice that ended the transfer cannot be read yet")
                return self.drop(held, "the transfer is no longer waiting for the gateway")
            transfer = present[0]
        except Exception as e:
            return self.pending(cid, e)
        try:
            entry = entries.get(held["gatewayToken"])
            if entry is None:
                raise memos.Unreadable("the instrument is not a registered token")
            pin = pins.get((transfer["instrumentId"]["admin"], transfer["instrumentId"]["id"]))
            if pin is not None:
                found = memos.HOLDER.fullmatch(held["label"])
                if not found:
                    raise memos.Unreadable("the memo is not a holder memo: h1:0x<holder>:<nonce>")
                self.verified(pin[1], found.group(1))
            self.vet(transfer, entry, held["label"], deposit_id)
            self.leg(entry, transfer, held["label"], held["recipient"], pin)
        except (claimable.Refused, memos.Unreadable) as e:
            why = b.bounded_text(str(e))
            try:
                if self.in_block(deposit_id):   # the claim may have been sealed into a block since the first read, while the checks ran: that is no refusal, the proof is left alone
                    return
                gone = self.took_back(held)   # the views were read before this: the sender may have taken the transfer back since, and a refusal now must still hold the sender
                self.drop(held, why)
                if gone is None:
                    self.reject(cid, transfer, why, contexts)
            except Exception as failure:
                self.pending(cid, failure)
        except Exception as e:
            self.pending(cid, e)

    def take(self, cid: str, transfer: dict, intake: dict, registered: dict, pins: dict, taken: set, contexts) -> Optional[dict]:
        """Holds one waiting transfer, or rejects it with the reason, or leaves it pending. The line `say` printed when it was held."""
        try:
            instrument = transfer["instrumentId"]
            pin = pins.get((instrument["admin"], instrument["id"]))
            try:
                entry, label, recipient = self.resolve(cid, transfer, registered, pins)
                label, recipient = self.for_router(cid, entry, label, recipient, pin)
                deposit_id = b.deposit_id_of(transfer["sender"], label)
                self.vet(transfer, entry, label, deposit_id)
            except claimable.Refused as e:
                self.reject(cid, transfer, b.bounded_text(str(e)), contexts)
                return None
            except memos.Unreadable as e:   # it may still become readable (a registered instrument, a verified holder), so it waits; but never until it ends
                if not self.ends_soon(transfer):
                    raise
                self.reject(cid, transfer, b.bounded_text(str(e)), contexts)
                return None
            if deposit_id in taken:
                raise memos.Unreadable("a deposit with this id is open already")
            answer = self.send({"ExerciseCommand": {"templateId": it.INTAKE, "contractId": intake["contractId"], "choice": "Intake_Hold",
                                                    "choiceArgument": {"gatewayToken": entry["contractId"], "instruction": cid, "label": label, "recipient": recipient}}}, [])
        except Exception as e:
            self.pending(cid, e)
            return None
        taken.add(deposit_id)
        line = {"held": cid, "amount": transfer["amount"], "instrument": instrument, "label": label, "recipient": recipient, "sender": transfer["sender"], "updateId": answer.get("updateId")}
        it.say(line)
        try:   # right after the hold: what the builder's blocks would do with the leg
            held = next((h for h in self.held_deposits() if h["instruction"] == cid), None)
            if held is None:
                raise RuntimeError("the held deposit is not on the ledger yet")
            try:
                self.leg(entry, transfer, label, recipient, pin)
            except claimable.Refused as e:
                if self.in_block(deposit_id):   # as the recheck: the block that carries its claim is being proven, and a drop or a reject now would make the builder drop the proof
                    return line
                why = b.bounded_text(str(e))
                self.drop(held, why)
                self.reject(cid, transfer, why, contexts)
                return None
        except Exception as e:
            self.pending(cid, e)
        return line

    def poll(self) -> list:
        """One poll: the transfers that were held, each as what `say` printed. A held deposit that can no longer settle is dropped and its transfer rejected, with the reason; the others are left alone."""
        gateway, self.status_now = self.settings.gateway, None
        views = self.instructions()
        helds = self.held_deposits()
        live = set(views) | {h["instruction"] for h in helds}
        self.told = {k for k in self.told if k[0] in live}
        self.struck &= live
        intake, registered = self.registered()
        pins = self.pins(intake)
        contexts = self.contexts(self.settings.registries, self.settings.registry_tokens)
        entries = {t["contractId"]: t for t in registered.values()}
        for held in helds:
            self.recheck(held, views, entries, pins, contexts)
        by_instruction = {h["instruction"] for h in helds}
        taken = self.open_ids() | {h["depositId"] for h in helds}
        made = []
        for cid, (transfer, tag) in views.items():
            if tag == it.WAITING and transfer.get("receiver") == gateway and cid not in by_instruction:
                line = self.take(cid, transfer, intake, registered, pins, taken, contexts)
                if line is not None:
                    made.append(line)
        return made
