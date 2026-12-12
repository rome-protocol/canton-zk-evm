#!/usr/bin/env python3
"""The builder: makes one block, gets it proven and submits it to Canton. See README.md.

  builder.py once [--exclude <tx hash>]... [--read-as <party>]... [--venue <party>]... [--disclosed <file>] [--package-id <id>]
  builder.py run [--read-as <party>]... [--venue <party>]... [--disclosed <file>] [--package-id <id>] [--idle-ms 500] [--strategy on_demand] [--gather-ms 0]
                 [--heartbeat-seconds 0] [--test] [--status-file <path>] [--exclude-cooldown-seconds 600] [--timeout-no-blame-limit 3]
                 [--stark-from N] [--archive-put-cmd CMD] [--proof-push-url URL]... [--proof-push-token-file FILE] [--proof-check-cmd CMD] [--pause-at N] [--no-head-from-commit]
                 [--receipts] [--held-deposits] [--payout-offers] [--expiring-instrument <admin>]... [--custody-floor-days 30] [--custody-due-days 7] [--custody-alert-days 3] [--max-transfer-inputs 50]
  builder.py custody-clear dry-run|run

It builds a block, reads the Canton legs the block's transactions asked the gateway contract for, finds each leg's Canton
side, and builds the block again without any transaction whose leg has none. Only then does it prove the block and
submit it, with exactly the legs the block recorded.

Exit status: 0 if Canton committed the block, 2 if Canton refused it or did not take it (reth is moved back to Canton's head) or if it is
not known whether it committed ("committed": null; reth is left where it is: an Advance with no answer is settled by its own command id,
README.md), 1 on any other failure (reth is moved
back too, where it had moved). One JSON line on stdout says which, whatever the failure.
"""
import argparse, base64, contextlib, fcntl, functools, hashlib, hmac, http.client, http.server, importlib.util, ipaddress, itertools, json, math, os, re, shutil, signal, socket, subprocess, sys, threading, time, urllib.error, urllib.parse, urllib.request, uuid
from dataclasses import dataclass, field
from typing import NamedTuple
from datetime import datetime, timedelta, timezone
from fractions import Fraction
from pathlib import Path

from websockets.sync.client import connect
from websockets.exceptions import ConnectionClosed

from provers import COOLDOWN_MAX, COOLDOWN_START, DEFAULT_TIMEOUT, NO_WORKER_RETRY_MAX, SHA256_HEX, Job, JobError, Pool, Prover, ProverLock, Stark, parse_pool_specs, parse_provers, run_command
from archive import Archive
from shadow import Shadow
from journal import Attempt, Journal, STRATEGIES, check_settings, completions_paused, iso, pause_completions, paid_traffic_cost, parse_traffic, read_traffic as journal_read_traffic, traffic_used
from keccak import keccak256
import frames
import precheck as pc
import dataclasses
from pipeline import FAILED, PROVEN, PROVING, SUBMITTING, InFlight, why_not_cut

ROOT = Path(__file__).resolve().parent.parent
ZERO32 = "0x" + "00" * 32
UNIT = 10**10   # a Canton token has 10 decimals, and so has its wrapped form: one wrapped unit is 0.0000000001 on Canton
LEG_TOPIC = "0x" + keccak256(b"Leg(uint8,bytes32,address,address,uint256,string)").hex()   # the gateway contract's Leg event
DEPOSIT, WITHDRAWAL, PAYMENT = 1, 2, 3   # the kinds of leg, as the gateway contract numbers them
KINDS = {DEPOSIT: "deposit", WITHDRAWAL: "withdrawal", PAYMENT: "payment"}
EMPTY_LIST = b"\xc0"   # the RLP of a list with nothing in it; the transactions of an empty block
CHAIN = "#canton-zk-evm:Zk.Chain:ZkChain"
TERMS = "#canton-zk-evm:Zk.Chain:DvpTerms"
TRADE = "#canton-zk-evm:Zk.Chain:VenueTrade"
CLAIM = "#canton-zk-evm:Zk.Chain:FundedClaim"
RECEIPT = "#canton-zk-evm:Zk.Chain:Receipt"
PAYOUT = "#canton-zk-evm:Zk.Chain:Payout"
HELD_DEPOSIT = "#canton-zk-evm:Zk.Chain:HeldDeposit"
TRANSFER_INSTRUCTION = "#splice-api-token-transfer-instruction-v1:Splice.Api.Token.TransferInstructionV1:TransferInstruction"
WITHDRAW_CHOICE = "TransferInstruction_Withdraw"   # the choice by which a sender takes a pending transfer back
REDEEM = "#canton-zk-evm:Zk.Chain:RedeemRequest"
TWIN_RULES = "#ostia-twin:Twin.Twin:TwinRules"
COMMIT_READ_TIMEOUT = 5   # seconds the read of a block's own commit may take: a slower one is the search's to replace
ACCEPTANCE_TIMEOUT = 10   # seconds the one read of a lock's TwinAcceptance may take
LIST_PAGE = 200        # contracts in one page of a list read from Canton (the JSON API refuses a list longer than its limit, 200 by default, with HTTP 413)
LIST_MAX_PAGES = 500   # pages one list read follows at most (100,000 contracts): a longer list leaves out the legs that need it
LIST_TIMEOUT = 20      # seconds each request of a list read may take
LIST_TOTAL = 20        # seconds all the pages of one list read may take together: a slower list is unreadable
NO_TEMPLATE_CODES = ("NO_TEMPLATES_FOR_PACKAGE_NAME_AND_QUALIFIED_NAME", "PACKAGE_NAMES_NOT_FOUND")   # what a participant says of a template that no package it holds defines
DEPOSIT_REQUEST = "#canton-zk-evm:Zk.Chain:DepositRequest"
GATEWAY_TOKEN = "#canton-zk-evm:Zk.Chain:GatewayToken"
ACCEPTANCE = "#canton-zk-evm:Zk.Chain:WithdrawalAcceptance"
ALLOCATION = "#splice-api-token-allocation-v1:Splice.Api.Token.AllocationV1:Allocation"
HOLDING = "#splice-api-token-holding-v1:Splice.Api.Token.HoldingV1:Holding"


class BuilderError(Exception):
    pass


class HeadMismatch(BuilderError):
    """Canton's head is not the parent of the block that is next to be submitted: nothing is submitted and reth does not move. `got`: the head's hash."""

    def __init__(self, message: str, got: str | None = None):
        super().__init__(message)
        self.got = got


class ForeignHead(HeadMismatch):
    """Canton's head is a block reth does not have: nobody here can say what to build on, so the producer stops."""


class StaleProof(BuilderError):
    """A deposit of the block can no longer be settled by the time the Advance would reach Canton (its allocation's settle-before time is within PROOF_MARGIN): the proof is dropped and the block is built again, without that deposit."""


class StaleLegs(StaleProof):
    """A leg of the block has no Canton side any more (a contract it uses was archived while the block was proven), checked again just before the Advance would be sent: the proof is dropped and the block is built again, which leaves that leg out.
    `taken_back` is the hashes of the transactions of held deposits in the block whose transfer its sender took back: the journal says it on the attempt's last line."""

    def __init__(self, message: str, taken_back: list | tuple = ()):
        super().__init__(message)
        self.taken_back = list(taken_back)


class ReaderMissing(BuilderError):
    """--twin-registry-url is set but --read-as does not give the chain's gateway: no acceptance can be read, so a producer stops."""


class InputToolError(BuilderError):
    """The input tool (make-input) ran and failed. Its message holds the tool's own output, which is for the private log and the journal on this machine only:
    the status file's `kind` says what failed, and that is all a public page may show."""


class InputToolUnavailable(InputToolError):
    """The input of a block could not be made, and that says nothing about the block: the input tool is missing or cannot start, its toolchain is missing
    (`cargo: command not found`), it was killed, it stopped with any code but 1 (its own setup, reading or writing a file, usage), or the node failed to give it the
    block or the witness (any error of the node but the answer that the witness is too big, or no block at all). No transaction is blamed for it: the block fails and
    is tried again. Only the tool's own refusal of a block (exit code 1, `InputToolError`) and the node's answer that the witness is too big are verdicts on the block."""


class RethError(BuilderError):
    """reth answered a call with an error. `code` and `reason` are the answer's own."""
    def __init__(self, message: str, code=None, reason=""):
        super().__init__(message)
        self.code, self.reason = code, reason

    def reply_too_big(self) -> bool:
        """reth's answer that a reply is over its size limit (code -32008, `Response is too big`): for the execution witness, the block is too big to prove."""
        return self.code == OVERSIZED_REPLY_CODE and "too big" in str(self.reason).lower()


class ProvingError(BuilderError):
    """The input tool or the prover failed, or gave back a proof that is not this block's. `kept` is the hashes of the block's
    transactions: the loop uses them to find a transaction that cannot be proven."""
    def __init__(self, message: str, kept: list):
        super().__init__(message)
        self.kept = kept


@dataclass
class Config:
    ws_url: str            # reth's builder-only WebSocket port: testing, debug, txpool and eth
    engine_url: str        # reth's Engine API port
    jwt_secret: bytes      # the per-run Engine secret
    ledger_url: str        # Canton's JSON Ledger API
    ledger_user: str
    ledger_token: str      # bearer token for the Ledger API; empty if the participant needs none
    party: str             # the builder party
    fee_recipient: str
    genesis: str
    work_dir: str
    make_input_cmd: str    # <block.json: the reply of debug_getRawBlock> <witness.json> <genesis.json> <out.bin>
    prove_cmd: str         # <input.bin> <out-folder>; leaves <out-folder>/wrapped-proof.hex
    read_as: tuple = ()    # more parties whose contracts the builder may read (--read-as); the builder never acts as them
    venues: tuple = ()     # the venue parties whose trades may name an allocation the builder cannot see, only a disclosed one (--venue)
    disclosed: list = field(default_factory=list)   # contracts passed with Advance as they are (--disclosed)
    unlabelled_deposits: bool = False   # --unlabelled-deposits: for a builder pinned to a package before 0.5.0, whose deposit requests have no label: a request whose id is not derived from its depositor and a label is then settled, not turned down
    settle_margin_seconds: float = 300.0   # --settle-margin-seconds: a deposit whose allocation expires within this long is left out (proving and committing take time after the check)
    package_id: str = ""   # the Daml package version Advance runs under (--package-id): sent as packageIdSelectionPreference; empty: Canton picks by package name
    resolve_seconds: float = 300.0   # how long an Advance with no answer may still commit: after it, with no completion seen, Canton's head decides
    ledger_token_file: str = ""   # a file holding the bearer token, read again on every Ledger call; it replaces ledger_token
    traffic_url: str = ""         # where the builder's participant reports its traffic (CZE_TRAFFIC_URL); empty: the traffic is not read
    max_block_tx_bytes: int = 65536   # the most raw transaction bytes a block is offered (--max-block-tx-bytes): our participant's Daml work grows with the Advance argument, about 23 ms per KB in each of two passes
    prover_input_dir: Path | None = None   # --prover-input-dir: a folder the provers' machines also see; the input is copied there and its path is given to the prover (default: the input's own path)
    pool: object = None               # the prover pool (provers.Pool), made by main(); None: one local prover, the prove command alone, made for each block
    stop: object = None               # the producer's stop event (threading.Event), set by produce(): a stop ends the wait that follows a prover's refusal
    twin_registry_url: str = ""       # --twin-registry-url (CZE_TWIN_REGISTRY_URL): the twin registry service that gives the parts of a lock's id; empty: no lock is attached
    registries: dict = field(default_factory=dict)   # --registry ADMIN=URL (CZE_TOKEN_REGISTRIES): the token registry of each instrument admin whose legs get a choice context
    registry_tokens: dict = field(default_factory=dict)   # --registry-token-file ADMIN=FILE (CZE_TOKEN_REGISTRY_TOKEN_FILES): the file with the bearer token that registry wants, read again for each request
    precheck: object = None           # --precheck: a precheck.Precheck (the emulator and the budgets); None: blocks are not run in the emulator before they are proven
    hosted_on: tuple = ()             # --hosted-on (CZE_HOSTED_ON): the participant ids the operator lists; a leg whose party is not hosted with confirmation rights on one of them is left out. Empty: no hosting check
    hosting: object = None            # the Hosting check made from hosted_on by main(); None: no check
    hosting_auth_file: str = ""       # --hosting-token-file (CZE_HOSTING_TOKEN_FILE): a file with the bearer token the hosting lookup is made with, read again for each lookup; empty: the ledger token
    blame: object = None              # the producer's PartyBlame (the parties held back after a confirmation timeout); None outside a producer
    target_gas_limit: int = 0         # the block gas limit to move toward (--target-gas-limit); 0: none is asked, and reth moves the limit toward --builder.gaslimit (the genesis cap). The chain's gasCap, read from Canton for each block, is the most that is ever sent
    expiring: tuple = ()              # --expiring-instrument ADMIN (repeatable): the admins whose instruments run out (Canton Coin): the floor, the inputs and the custody check apply to them. Empty: none, and the builder is as it was
    custody_floor_days: float = 30    # --custody-floor-days: days of holding life a deposit must have, and what a withdrawal leaves is zero or at least this
    custody_due_days: float = 7       # --custody-due-days: a holding with less life left shows "due" in the status
    custody_alert_days: float = 3     # --custody-alert-days: ... and "alert" with less than this
    max_transfer_inputs: int = 50     # --max-transfer-inputs: the most inputs one transfer takes (the open round's maxNumInputs is the other limit)
    held_deposits: bool = False       # --held-deposits: a deposit may be settled by a HeldLeg, which accepts the transfer to the gateway that the gateway noted (`HeldDeposit`: package 0.8.0) inside the Advance. Off: the builder never reads a HeldDeposit or a transfer
    receipts: bool = False            # --receipts: a deposit may be settled by a Receipt (a transfer to the gateway that it accepted: package 0.6.0), and the status file counts the open receipts and payouts. Off: the builder never reads a Receipt
    head_from_commit: bool = True     # --head-from-commit / --no-head-from-commit, CZE_HEAD_FROM_COMMIT=0 turns it off: the next block's chain contract is read from the previous block's own commit (`Ledger.chain_of_commit`), not by a search of the active contracts
    recheck_legs: bool = True         # CZE_RECHECK_LEGS=0 turns it off: the block's legs are matched against Canton again just before the Advance is sent (`recheck_legs`). The demo's run 4 turns it off to show Canton's own refusal
    resend_after_timeout: bool = False   # CZE_RESEND_AFTER_TIMEOUT=1 (only above --max-in-flight 1): the oldest block is sent once more, as it is, when Canton did not answer it in time and nothing says it was refused (`Pipeline.may_resend`). Off: it is undone, as always
    payout_offers: bool = False       # --payout-offers: a withdrawal is a PayoutLeg (Rome pays it after the block, as a transfer offer): it needs no acceptance, no holdings and no choice context. Off: the WithdrawalLeg of 0.5.0
    stark_from: int | None = None     # --stark-from N: a block numbered N or above is proven as a STARK (the proof's SHA-256 goes to Canton, the proof to the archive); also any block once the chain record has `hashChain`. None: PLONK until the record says otherwise
    pause_at: int | None = None       # --pause-at N: no block numbered N or above is cut or sent until the release file `pause-at-<N>.release` is in the work folder; None: no pause
    archive_put_cmd: str = ""         # --archive-put-cmd: `<command> <file> <class> <sha256>`, exits 0 only when the object is durably stored; run before the Advance of a STARK block
    proof_push_urls: tuple = ()       # --proof-push-url (repeatable): the base URL of a sidecar's proof put listener; a STARK proof is pushed to each before the Advance
    proof_push_token_file: str = ""   # --proof-push-token-file: the bearer token of those pushes, read again for each push
    proof_check_cmd: str = "zk-sidecar proof-facts"   # --proof-check-cmd: `<command> <proof file>` prints `ok <programVK> <rootC> <blockHash>` or `no <reason>`; the command carries its own `--key` arguments
    archive: object = None            # the Archive made from the settings above by main() (archive.Archive); made from them on first use when None
    stark_pool: object = None         # --stark-prover: the prover pool of STARK blocks (provers.Pool), while `pool` is the PLONK pool; None: both kinds use `pool`, as before
    shadow: object = None             # --shadow-prover: the shadow job (shadow.Shadow); None: no shadow
    prover_lock: object = None        # --prover-lock: the provers.ProverLock a prove command holds (and a fold of checkpoint.py waits for); None: no lock

    @classmethod
    def from_env(cls) -> "Config":
        e = os.environ
        state = Path(e.get("CZE_STATE_DIR", ROOT / "state"))
        def need(k):
            if not e.get(k):
                raise BuilderError(f"set {k}")
            return e[k]
        try:
            jwt_secret = bytes.fromhex((state / "jwt.hex").read_text().strip())
        except (OSError, ValueError) as err:
            raise BuilderError(f"cannot read the Engine secret {state / 'jwt.hex'} (hex, as launch.sh makes it): {err}") from err
        try:
            resolve_seconds = float(e.get("CZE_RESOLVE_SECONDS", 300))
        except ValueError as err:
            raise BuilderError(f"CZE_RESOLVE_SECONDS is not a number: {err}") from err
        if not resolve_seconds >= MIN_RESOLVE_SECONDS:   # the window is judged on Canton's time and the builder's clock: a short one is a few seconds of skew away from a wrong answer
            raise BuilderError(f"CZE_RESOLVE_SECONDS must be at least {MIN_RESOLVE_SECONDS:g} (the window starts on the builder's clock and Canton's time decides it), not {resolve_seconds:g}")
        return cls(
            ws_url=f"ws://127.0.0.1:{e.get('RETH_WS_PORT', 8546)}",
            engine_url=f"http://127.0.0.1:{e.get('RETH_ENGINE_PORT', 8551)}",
            jwt_secret=jwt_secret,
            ledger_url=e.get("CZE_LEDGER_URL", "http://127.0.0.1:7575"),
            traffic_url=e.get("CZE_TRAFFIC_URL", ""), twin_registry_url=e.get("CZE_TWIN_REGISTRY_URL", ""),
            ledger_user=need("CZE_LEDGER_USER"), ledger_token=e.get("CZE_LEDGER_TOKEN", ""), ledger_token_file=e.get("CZE_LEDGER_TOKEN_FILE", ""),
            party=need("CZE_BUILDER_PARTY"), fee_recipient=need("CZE_FEE_RECIPIENT"), recheck_legs=e.get("CZE_RECHECK_LEGS", "1") != "0",
            head_from_commit=e.get("CZE_HEAD_FROM_COMMIT", "1") != "0", resend_after_timeout=e.get("CZE_RESEND_AFTER_TIMEOUT", "0") == "1",
            genesis=e.get("CZE_GENESIS", str(ROOT / "network" / "genesis.json")),
            work_dir=e.get("CZE_WORK_DIR", str(state / "builder")),
            make_input_cmd=e.get("CZE_MAKE_INPUT_CMD", str(ROOT / "prover" / "make-input.sh")),
            prove_cmd=e.get("CZE_PROVE_CMD", str(ROOT / "prover" / "prove-one.sh")),
            resolve_seconds=resolve_seconds)


# ---- reth ------------------------------------------------------------------------------------------------------

def jwt_token(secret: bytes, now: int | None = None) -> str:
    """The Engine API's token: HS256 over {"iat": now}, signed with the shared secret."""
    enc = lambda raw: base64.urlsafe_b64encode(raw).rstrip(b"=")
    signing = enc(b'{"alg":"HS256","typ":"JWT"}') + b"." + enc(json.dumps({"iat": int(now or time.time())}).encode())
    return (signing + b"." + enc(hmac.new(secret, signing, hashlib.sha256).digest())).decode()


def post_json(url: str, body: dict, headers: dict, timeout: float = 120) -> object:
    request = urllib.request.Request(url, json.dumps(body).encode(), {"content-type": "application/json", **headers})
    with urllib.request.urlopen(request, timeout=timeout) as r:
        return json.load(r)


PARTY_TEXT = re.compile(r"[A-Za-z0-9_\-]+::1220[0-9a-f]{64}")


def canton_party_text(text) -> bool:
    """Whether `text` fits Daml's party grammar as the twin lock's receiver: at most 255 characters, `name::1220` and 64 lowercase hex digits,
    the name in [A-Za-z0-9_-] (a name that Daml would refuse makes Canton refuse the whole Advance)."""
    return isinstance(text, str) and len(text) <= 255 and PARTY_TEXT.fullmatch(text) is not None


REGISTRY_MAX_BODY = 64 * 1024   # the most the builder reads of the registry's answer
REGISTRY_MAX_FIELD = 256        # the most bytes of a receiver or a ref (the registry's own limit)
REGISTRY_BACKOFF = 30.0         # seconds a registry that could not be reached is not asked again, so that a hanging one costs one wait, not one per lock
REGISTRY_DOWN: dict = {}        # registry URL -> (time.monotonic() until which it is not asked, why)


class _RegistryStatus(Exception):
    """The registry answered with this HTTP status instead of 200."""


def is_loopback_address(address: str) -> bool:
    """Whether an IP address (a zone after % is ignored) is loopback, an IPv4 loopback in its IPv6-mapped form included."""
    ip = ipaddress.ip_address(address.split("%")[0])
    return ip.is_loopback or (ip.version == 6 and ip.ipv4_mapped is not None and ip.ipv4_mapped.is_loopback)


def bounded_fetch(base_url: str, method: str, path: str, limit: float, timeout: float = 10, max_body: int = REGISTRY_MAX_BODY, body: bytes | None = None,
                  headers: dict | None = None) -> bytes:
    """One request to a service that is trusted for nothing: bounded as a whole by `limit` seconds, by a timer (see twin_registry_reader), its answer
    read to at most `max_body` bytes, a redirect not followed (any status but 200 raises _RegistryStatus). Returns the body. A request that carries an
    Authorization header goes over plain http only if the connection reaches this machine: this is checked on the connected peer, not on the name, and
    nothing is sent otherwise."""
    url = urllib.parse.urlsplit(base_url)
    connection = (http.client.HTTPSConnection if url.scheme == "https" else http.client.HTTPConnection)(url.hostname, url.port, timeout=min(timeout, limit))
    token = any(k.lower() == "authorization" for k in (headers or {}))
    out: dict = {}
    over = threading.Event()

    def run():
        r = None
        try:
            connection.connect()
            if over.is_set():
                return
            if token and url.scheme != "https" and not is_loopback_address(connection.sock.getpeername()[0]):
                raise ConnectionRefusedError("the token registry is not on this machine")
            connection.request(method, f"{url.path.rstrip('/')}{path}", body=body, headers={"accept": "application/json", **(headers or {})})
            r = connection.getresponse()
            if r.status != 200:
                raise _RegistryStatus(r.status)
            chunks, size = [], 0
            while True:
                chunk = r.read1(8192)
                if not chunk:
                    break
                size += len(chunk)
                if size > max_body:
                    raise ValueError("the answer is too long")
                chunks.append(chunk)
            out["body"] = b"".join(chunks)
        except BaseException as e:   # handed to the caller's thread
            out["error"] = e
        finally:   # the response too: a stored error holds this frame, and the frame the response's file, which would keep the socket open
            if r is not None:
                r.close()
            connection.close()

    worker = threading.Thread(target=run, daemon=True)
    worker.start()
    worker.join(limit)
    if worker.is_alive():   # still connecting, or waiting for a byte: close the socket under it, which ends its read
        over.set()
        sock = connection.sock
        if sock is not None:
            with contextlib.suppress(OSError):
                sock.shutdown(socket.SHUT_RDWR)
            with contextlib.suppress(OSError):
                sock.close()
        raise TimeoutError(f"no answer within {limit:g} s")
    if "error" in out:
        raise out["error"]
    return out["body"]


REASON_MAX = 200   # the most of an outside party's text that goes into a leg's reason (leftOut, the journal, the reports)


def bounded_text(value) -> str:
    """Text from outside, made safe to keep: printable ASCII (anything else escaped), at most REASON_MAX characters, never an exception (a value whose
    own str() raises gives its type's name)."""
    try:
        text = value if isinstance(value, str) else str(value)
    except Exception:
        return type(value).__name__
    return ascii(text[:REASON_MAX])[1:-1][:REASON_MAX]


def registry_guard(who: str):
    """A decorator for every entry point that handles a registry's answer: whatever the answer does (an exception of any kind, text of any size), it
    comes out as NoCantonSide with a bounded reason (the exception's type and at most REASON_MAX characters of its text), so the leg is left out and the
    build never fails. Not caught: what the builder must still raise (a closed WebSocket, KeyboardInterrupt and SystemExit, which are not Exceptions)."""
    def decorate(fn):
        @functools.wraps(fn)
        def guarded(*args, **kwargs):
            try:
                return fn(*args, **kwargs)
            except (NoCantonSide, ConnectionClosed):
                raise
            except Exception as e:
                raise Unreadable(f"the {who} gave an answer that cannot be used ({type(e).__name__}: {bounded_text(e)})") from None
        return guarded
    return decorate


def twin_registry_reader(base_url: str, timeout: float = 10, deadline: float = 10, backoff: float = REGISTRY_BACKOFF, budget: float | None = None):
    """A function that asks the twin registry service (`GET <url>/twin/v1/lock-parts/<lock id>`) for the parts of a lock's id: {"receiver", "ref",
    "acceptance"} (the contract id of the receiver's TwinAcceptance, or None when the answer names none), or None when the service has none (HTTP 404). The service is trusted for nothing: a request is bounded as a whole (connecting, the status line,
    the headers and the body) by `deadline` seconds, by a timer and not by the socket's timeout, which a server that sends a byte now and then
    defeats; when it runs out the connection is closed under the request. The answer is read to at most REGISTRY_MAX_BODY bytes, a redirect is
    not followed, and the receiver must be a party id and the ref text of at most REGISTRY_MAX_FIELD bytes. All the requests of one reader (the
    builder makes one for each block) share `budget` seconds (the deadline by default), so that a slow service costs the block one wait, not one for
    every lock. A service that cannot be reached, is too slow or answers anything else (an answer that cannot be parsed or decoded, nested
    too deep, a status other than 200 and 404) leaves the lock's leg out with that reason, and never fails the build; one that cannot be reached or
    is too slow is not asked again for `backoff` seconds (REGISTRY_DOWN). The answers are asked once per id."""
    seen: dict = {}
    spent = [0.0]
    budget = deadline if budget is None else budget

    def fetch(lock_id: str, limit: float) -> bytes:
        return bounded_fetch(base_url, "GET", f"/twin/v1/lock-parts/{lock_id}", limit, timeout)

    def parse(raw: bytes):
        body = json.loads(raw)
        if not isinstance(body, dict) or not canton_party_text(body.get("receiver")) or not isinstance(body.get("ref"), str):
            raise ValueError("not {receiver, ref}")
        if not 0 < len(body["ref"].encode("utf-8")) <= REGISTRY_MAX_FIELD:   # a lone surrogate cannot be encoded: a ValueError
            raise ValueError("the ref is empty or too long")
        accepted = body.get("acceptance")
        if accepted is not None and (not isinstance(accepted, str) or not 0 < len(accepted.encode("utf-8")) <= REGISTRY_MAX_FIELD):
            raise ValueError("the acceptance is not a contract id")
        return {"receiver": body["receiver"], "ref": body["ref"], "acceptance": accepted}

    @registry_guard("twin registry service")
    def read(lock_id: str):
        if lock_id in seen:
            return seen[lock_id]
        down = REGISTRY_DOWN.get(base_url)
        if down and time.monotonic() < down[0]:
            raise Unreadable(down[1])
        limit = min(deadline, budget - spent[0])
        if limit <= 0:
            why = f"the twin registry service cannot be read: the block's {budget:g} s for it are used"
            REGISTRY_DOWN[base_url] = (time.monotonic() + backoff, why)
            raise Unreadable(why)
        started = time.monotonic()
        try:
            seen[lock_id] = parse(fetch(lock_id, limit))
        except _RegistryStatus as e:
            if e.args[0] != 404:
                raise Unreadable(f"the twin registry service answered HTTP {e.args[0]}") from e
            seen[lock_id] = None
        except (ValueError, TypeError, RecursionError) as e:   # also a UnicodeError; the text is not the answer's, which may hold what cannot be written
            raise Unreadable("the twin registry service gave an answer that is not the parts of a lock's id") from e
        except (OSError, http.client.HTTPException) as e:
            why = f"the twin registry service cannot be read: {bounded_text(e)}"
            REGISTRY_DOWN[base_url] = (time.monotonic() + backoff, why)
            raise Unreadable(why) from e
        finally:
            spent[0] += time.monotonic() - started
        return seen[lock_id]
    return read


CONTEXT_MAX_BODY = 256 * 1024   # the most the builder reads of a token registry's choice context (its disclosed contracts carry blobs)
CONTEXT_MAX_VALUES = 64         # the most entries in a choice context's values
CONTEXT_MAX_DISCLOSED_BYTES = 512 * 1024   # the most bytes of the disclosed contracts that a block's registries name (those not given otherwise): the participant refuses a request over its size limit
CONTEXT_MAX_DISCLOSED = 16      # the most disclosed contracts one registry answer names
CONTEXT_KEY = re.compile(r"[ -~]{1,128}")


def check_port(parts, what: str) -> None:
    """A URL's port must be a number from 0 to 65535: a bad one fails the run at start, not every request to the service later."""
    try:
        parts.port
    except ValueError:
        raise BuilderError(f"the port of {what!r} is not a port (a number from 0 to 65535)") from None


def parse_push_urls(items) -> tuple:
    """The base URLs of --proof-push-url: http or https, a host, no user name or password in it, a good port; each once."""
    return tuple(dict.fromkeys(parse_url_setting("--proof-push-url", item) for item in items))


def parse_url_setting(flag: str, item: str) -> str:
    """One URL of a setting: http or https, a host, no user name or password in it, a good port."""
    item = item.strip()
    parts = urllib.parse.urlsplit(item)
    if parts.scheme not in ("http", "https") or not parts.hostname or parts.username is not None or parts.password is not None or parts.query or parts.fragment:
        raise BuilderError(f"bad arguments: {flag} must be an http or https URL with a host and no credentials, query or fragment, not {item[:80]!r}")
    check_port(parts, item[:80])
    return item


def parse_registries(items) -> dict:
    """`ADMIN=URL` (a token registry for the instruments of the party ADMIN) for each item, as {admin: URL}. The URL is the root of the registry's
    CIP-0056 off-ledger API, so that `<URL>/registry/allocations/v1/...` and `<URL>/registry/transfer-instruction/v1/...` are its endpoints; for Canton
    Coin that is the validator's scan proxy (`https://<validator>/api/validator/v0/scan-proxy`)."""
    found = {}
    for item in items:
        admin, _, url = item.partition("=")
        parts = urllib.parse.urlsplit(url)
        check_port(parts, item)
        if not canton_party_text(admin) or parts.scheme not in ("http", "https") or not parts.hostname or parts.query or parts.fragment or parts.username is not None or parts.password is not None:
            raise BuilderError(f"a token registry must be ADMIN=URL (an http or https URL with no query and no user or password), not {item!r}")
        if admin in found:
            raise BuilderError(f"two token registries for {admin}")
        found[admin] = url
    return found


CONTEXT_MAX_DEPTH = 16          # the deepest an AnyValue may nest (a list in a list ...): the Advance's argument nests it 3 deeper, and Python's JSON writer has a limit
CONTEXT_MAX_NODES = 1024        # the most AnyValues (a list's and a map's too) in one choice context
CONTEXT_MAX_CONTEXT_BYTES = 16 * 1024      # the most bytes of one choice context (a Canton Coin one is a few hundred): the participant charges traffic for every byte of the Advance
CONTEXT_MAX_BLOCK_BYTES = 128 * 1024       # the most bytes of the choice contexts of all the legs of a block; the later legs are left out
INT64 = re.compile(r"-?[0-9]{1,19}")
DECIMAL = re.compile(r"-?[0-9]{1,28}(\.[0-9]{1,10})?")   # a Daml Decimal: 28 digits before the point, 10 after
CONTRACT_ID = re.compile(r"00[0-9a-f]{64}([0-9a-f]{2})+")   # a Daml contract id (V1): "00", a 32-byte discriminator, a non-empty suffix; lowercase hex, at most 254 characters
CONTRACT_ID_MAX = 254
TEMPLATE_ID = re.compile(r"(#[A-Za-z0-9_-]+|[0-9a-f]{64}):[A-Za-z_][A-Za-z0-9_]*(\.[A-Za-z_][A-Za-z0-9_]*)*:[A-Za-z_][A-Za-z0-9_]*(\.[A-Za-z_][A-Za-z0-9_]*)*")   # the Ledger API's identifier: <package id or #package name>:<module>:<entity>
DATE = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}")
TIME = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(\.[0-9]{1,6})?Z")   # UTC, to the microsecond
CONTEXT_SCALARS = {"AV_Text": (str,), "AV_Party": (str,), "AV_ContractId": (str,), "AV_Decimal": (str,), "AV_Date": (str,), "AV_Time": (str,),
                   "AV_RelTime": (dict,), "AV_Int": (str, int), "AV_Bool": (bool,)}   # the JSON API writes a Decimal as text, an Int as text (or a whole number), a RelTime as {"microseconds": Int}


def contract_id_ok(x) -> bool:
    return isinstance(x, str) and len(x) <= CONTRACT_ID_MAX and CONTRACT_ID.fullmatch(x) is not None


def int64_text(x) -> bool:
    return isinstance(x, str) and INT64.fullmatch(x) is not None and -2**63 <= int(x) < 2**63


def scalar_ok(tag: str, payload) -> bool:
    """Whether this scalar's value is one that Daml would parse as the tag's type (anything else makes Canton refuse the whole Advance)."""
    if tag == "AV_Party":
        return canton_party_text(payload)
    if tag == "AV_Decimal":
        return DECIMAL.fullmatch(payload) is not None
    if tag == "AV_Int":
        return int64_text(payload) if isinstance(payload, str) else -2**63 <= payload < 2**63
    if tag == "AV_ContractId":
        return contract_id_ok(payload)
    if tag == "AV_RelTime":
        return set(payload) == {"microseconds"} and (int64_text(payload["microseconds"]) or (type(payload["microseconds"]) is int and -2**63 <= payload["microseconds"] < 2**63))
    if tag in ("AV_Date", "AV_Time"):
        shape, form, text = (DATE, "%Y-%m-%d", payload) if tag == "AV_Date" else (TIME, "%Y-%m-%dT%H:%M:%S", payload[:19])
        if shape.fullmatch(payload) is None:
            return False
        try:
            datetime.strptime(text, form)
        except ValueError:
            return False
    return True


def check_any_value(value) -> None:
    """`value` is a Daml `AnyValue` as the JSON API writes it ({"tag": "AV_...", "value": ...}), no deeper than CONTEXT_MAX_DEPTH and with at most
    CONTEXT_MAX_NODES values in it, each scalar's text one that Daml parses as its type (party grammar, Int64, Decimal of 28 and 10 digits, hex
    contract id, YYYY-MM-DD date, UTC timestamp, a RelTime as {"microseconds": Int}), with no number that is not a whole one: anything else is a ValueError. Walks the value without recursion."""
    todo, nodes = [(value, 1)], 0
    while todo:
        v, depth = todo.pop()
        nodes += 1
        if nodes > CONTEXT_MAX_NODES or depth > CONTEXT_MAX_DEPTH:
            raise ValueError("a choice context value is too big")
        if not isinstance(v, dict) or set(v) != {"tag", "value"} or not isinstance(v["tag"], str):
            raise ValueError("not an AnyValue")
        tag, payload = v["tag"], v["value"]
        if tag == "AV_List" and isinstance(payload, list):
            todo.extend((x, depth + 1) for x in payload)
        elif tag == "AV_Map" and isinstance(payload, dict) and all(isinstance(k, str) for k in payload):
            todo.extend((x, depth + 1) for x in payload.values())
        elif tag in CONTEXT_SCALARS and type(payload) in CONTEXT_SCALARS[tag]:
            if not scalar_ok(tag, payload):
                raise ValueError(f"not a {tag[3:]}")
        else:
            raise ValueError("not an AnyValue")


def refuse_constant(name: str):
    """json.loads accepts NaN and Infinity; a choice context is not written with them."""
    raise ValueError(f"{name} is not JSON")


def context_values(data) -> dict:
    """The `values` of a choice context in the registry's answer (Daml's `ChoiceContext`, as JSON): at most CONTEXT_MAX_VALUES entries, each an
    `AnyValue` that Daml could hold (see check_any_value). Anything else is a ValueError."""
    values = data.get("values") if isinstance(data, dict) and set(data) == {"values"} else None
    if not isinstance(values, dict) or len(values) > CONTEXT_MAX_VALUES:
        raise ValueError("not a choice context")
    if not all(CONTEXT_KEY.fullmatch(key) for key in values):
        raise ValueError("not an entry of a choice context")
    check_any_value({"tag": "AV_Map", "value": values})   # the values together, as the Map they are, with the limits of one value
    if len(json.dumps(values, allow_nan=False)) > CONTEXT_MAX_CONTEXT_BYTES:
        raise ValueError("a choice context is too big")
    return {"values": values}


def context_disclosed(items) -> list:
    """The disclosed contracts in the registry's answer, in the Ledger API's form: templateId, contractId and createdEventBlob (text), and a
    synchronizerId (text) when the registry names one. At most CONTEXT_MAX_DISCLOSED; anything else is a ValueError."""
    if not isinstance(items, list) or len(items) > CONTEXT_MAX_DISCLOSED:
        raise ValueError("not a list of disclosed contracts")
    found = []
    for d in items:
        if not isinstance(d, dict) or not all(isinstance(d.get(k), str) and d[k] for k in ("templateId", "contractId", "createdEventBlob")):
            raise ValueError("not a disclosed contract")
        if d.get("synchronizerId") is not None and not isinstance(d["synchronizerId"], str):
            raise ValueError("not a disclosed contract")
        if not contract_id_ok(d["contractId"]) or TEMPLATE_ID.fullmatch(d["templateId"]) is None:
            raise ValueError("not a disclosed contract")
        try:   # the JSON API decodes the blob while it parses the request: strict base64 (binascii.Error is a ValueError), and something in it
            blob = base64.b64decode(d["createdEventBlob"], validate=True)
        except ValueError as e:
            raise ValueError("not a disclosed contract") from e
        if not blob:
            raise ValueError("not a disclosed contract")
        found.append({k: d[k] for k in ("templateId", "contractId", "createdEventBlob", "synchronizerId") if d.get(k)})
    return found


ROUNDS_PATH = "/open-and-issuing-mining-rounds"   # under an expiring instrument's registry URL (for Canton Coin the validator's scan proxy): the open rounds
ROUNDS_MAX_BODY = 64 * 1024   # the most the builder reads of that answer (about 14 KB today)
MICROS_PER_DAY = 86_400 * 1_000_000
AMULET = "#splice-amulet:Splice.Amulet:Amulet"   # the Canton Coin contract a Holding view is on: its created round and rate, where the view's meta has none


@dataclass(frozen=True)
class Rounds:
    """What the open rounds say, for the rules of an instrument whose holdings run out: the newest round's number, its holding fee per round in coin
    (the round's rate in USD over its price), how long a round lasts, the fewest inputs a transfer may take, and whether any create, transfer or
    lock-holder fee is above zero."""
    number: int
    rate: Fraction
    tick: int
    max_inputs: int
    fee: bool

    def per_day(self) -> Fraction:
        return Fraction(MICROS_PER_DAY, self.tick)

    def floor(self, days) -> int:
        """`days` of holding life at this rate, in base units, rounded up to a whole one."""
        return math.ceil(Fraction(days) * self.per_day() * self.rate * UNIT)


DECIMAL_TEXT = re.compile(r"-?[0-9]{1,28}(\.[0-9]{1,20})?")   # what a registry's or a holding's amount may be: no exponent (1e999999999 would take for ever), no NaN, no infinity


def decimal(x) -> Fraction:
    """The number in a registry's answer: text (or a whole JSON number) that is a plain decimal. A ValueError for anything else."""
    if isinstance(x, bool) or not isinstance(x, (str, int)) or DECIMAL_TEXT.fullmatch(str(x)) is None:
        raise ValueError("not a decimal")
    return Fraction(str(x))


def positive(x, what: str) -> Fraction:
    value = decimal(x)
    if value <= 0:
        raise ValueError(f"{what} is zero or less")
    return value


def whole(x, what: str, least: int = 0) -> int:
    value = decimal(x)
    if value.denominator != 1 or value < least:
        raise ValueError(f"{what} is not a whole number of {least} or more")
    return int(value)


def parse_rounds(doc) -> Rounds:
    """The `Rounds` of the answer of GET <registry>/open-and-issuing-mining-rounds (the open rounds' `transferConfigUsd` is in US dollars: coin is dollars
    over the round's `amuletPrice`). The newest open round gives the rate; the fewest `maxNumInputs` and any fee are over all the open rounds. A rate, price,
    tick or input limit of zero or less in any of them is a ValueError: the round is unreadable. So is anything not shaped as the answer is."""
    rows = doc.get("open_mining_rounds") if isinstance(doc, dict) else None
    rows = list(rows.values()) if isinstance(rows, dict) else rows
    if not isinstance(rows, list) or not rows:
        raise ValueError("no open round")
    found = []
    for row in rows:
        contract = row.get("contract", row) if isinstance(row, dict) else None
        payload = contract.get("payload") if isinstance(contract, dict) else None
        config = payload["transferConfigUsd"]
        number = whole(payload["round"]["number"], "the round number")
        price, usd = positive(payload["amuletPrice"], "the amulet price"), positive(config["holdingFee"]["rate"], "the holding fee rate")
        tick = whole(payload["tickDuration"]["microseconds"], "the tick", 1)
        inputs = whole(config["maxNumInputs"], "maxNumInputs", 1)
        steps = config["transferFee"].get("steps") or []
        rates = [config["createFee"]["fee"], config["lockHolderFee"]["fee"], config["transferFee"]["initialRate"],
                 *((step.get("_2") if isinstance(step, dict) else step[1]) for step in steps)]
        found.append((number, usd / price, tick, inputs, any(decimal(r) > 0 for r in rates)))
    number, rate, tick, _, _ = max(found, key=lambda f: f[0])
    return Rounds(number, rate, tick, min(f[3] for f in found), any(f[4] for f in found))


class ChoiceContexts:
    """What the token registries (`--registry ADMIN=URL`) say a leg's choice needs: the choice context, and the contracts it names, which go with
    the Advance as disclosed contracts. The registry is trusted for nothing (as for `twin_registry_reader`): a request is bounded by `deadline` seconds, by
    a timer; the answer is read to at most CONTEXT_MAX_BODY bytes; a redirect is not followed; the answer must be a choice context and disclosed
    contracts and nothing else. All the requests of one reader (the builder makes one for each block) to one registry share `budget` seconds (the deadline by
    default), each registry its own. A registry that cannot be reached or is too slow is not asked again for `backoff` seconds. Any bad answer leaves the leg out with a
    reason (NoCantonSide) and never fails the build. An answer is asked once."""

    def __init__(self, registries: dict, tokens: dict | None = None, timeout: float = 10, deadline: float = 10, backoff: float = REGISTRY_BACKOFF,
                 budget: float | None = None):
        self.registries, self.tokens, self.timeout, self.deadline, self.backoff = registries, tokens or {}, timeout, deadline, backoff
        self.budget, self.spent, self.seen, self.noted = deadline if budget is None else budget, {}, {}, set()   # spent: registry URL -> seconds
        self.parsed: dict = {}   # instrument admin -> its Rounds, or the Unreadable its read ended in

    def wants(self, admin: str) -> bool:
        """Whether the registry of this instrument admin is one the builder asks."""
        return admin in self.registries

    @registry_guard("token registry")
    def allocation(self, admin: str, allocation: str):
        """(context, disclosed contracts) for `Allocation_ExecuteTransfer` of this allocation."""
        reply = self.ask(admin, f"/registry/allocations/v1/{urllib.parse.quote(allocation, safe='')}/choice-contexts/execute-transfer", {"meta": {}, "excludeDebugFields": True})
        return self.read(reply)

    @registry_guard("token registry")
    def accept(self, admin: str, instruction: str):
        """(context, disclosed contracts) for `TransferInstruction_Accept` of this pending transfer."""
        reply = self.ask(admin, f"/registry/transfer-instruction/v1/{urllib.parse.quote(instruction, safe='')}/choice-contexts/accept", {"meta": {}, "excludeDebugFields": True})
        return self.read(reply)

    @registry_guard("token registry")
    def transfer(self, admin: str, factory: str, transfer: dict):
        """(context, disclosed contracts) for `TransferFactory_Transfer` of this transfer through this factory; the factory the registry names must be the token's."""
        args = {"expectedAdmin": admin, "transfer": transfer, "extraArgs": {"context": {"values": {}}, "meta": {"values": {}}}}
        timeless = {**transfer, "requestedAt": None, "executeBefore": None}   # the builder's clock moves on in a rebuild: the same transfer is not asked again for it
        reply = self.ask(admin, "/registry/transfer-instruction/v1/transfer-factory", {"choiceArguments": args, "excludeDebugFields": True},
                         {"choiceArguments": {**args, "transfer": timeless}})
        if not isinstance(reply, dict) or reply.get("factoryId") != factory:
            raise NoCantonSide("the token registry names another transfer factory than the token's")
        if reply.get("transferKind") != "direct" and (admin, args["transfer"].get("receiver")) not in self.noted:   # Daml's Receive then reuses this context to accept an offer
            self.noted.add((admin, args["transfer"].get("receiver")))
            print(f"the token registry's transfer to {args['transfer'].get('receiver')} is of kind {bounded_text(reply.get('transferKind'))[:32]!r}, not 'direct'", file=sys.stderr)
        return self.read(reply.get("choiceContext"))

    def read(self, reply):
        try:
            if not isinstance(reply, dict):
                raise ValueError("not a choice context")
            context = context_values(reply.get("choiceContextData"))
            disclosed = context_disclosed(reply.get("disclosedContracts", []))
        except (ValueError, TypeError, RecursionError) as e:
            raise NoCantonSide("the token registry gave an answer that is not a choice context") from e
        return (context if context["values"] else None), disclosed

    def rounds(self, admin: str) -> Rounds:
        """The open rounds of this instrument's registry (ROUNDS_PATH, with the registry's token), read and checked once for the block. The answer is size-capped
        and untrusted: one that cannot be read or used (a rate, price or tick of zero or less too) is Unreadable, and the legs that need it wait."""
        if admin not in self.parsed:
            try:
                self.parsed[admin] = parse_rounds(self.ask(admin, ROUNDS_PATH, None, method="GET", max_body=ROUNDS_MAX_BODY))
            except NoCantonSide as e:
                self.parsed[admin] = Unreadable(f"Canton Coin's open round cannot be read: {e.args[0] if e.args else 'no answer'}")
            except (ValueError, TypeError, LookupError, AttributeError, ArithmeticError, RecursionError) as e:
                self.parsed[admin] = Unreadable(f"Canton Coin's open round cannot be used ({type(e).__name__}: {bounded_text(e)})")
        got = self.parsed[admin]
        if isinstance(got, Unreadable):
            raise Unreadable(*got.args)
        return got

    def ask(self, admin: str, path: str, payload: "dict | None", identity: dict | None = None, method: str = "POST", max_body: int = CONTEXT_MAX_BODY):
        """The registry's answer to this request (a GET has no payload); `identity` (the payload by default) tells which requests are the same one."""
        base = self.registries[admin]
        key = (base, path, json.dumps(payload if identity is None else identity, sort_keys=True))
        if key in self.seen:
            return self.seen[key]
        down = REGISTRY_DOWN.get(("choice", base))
        if down and time.monotonic() < down[0]:
            raise NoCantonSide(down[1])
        limit = min(self.deadline, self.budget - self.spent.get(base, 0.0))
        if limit <= 0:   # this registry's own time is used: its remaining legs are left out for this block only (it is not marked down; it answered what it was asked)
            raise NoCantonSide(f"the token registry cannot be read: the block's {self.budget:g} s for it are used")
        headers = {"content-type": "application/json"} if method == "POST" else {}
        if self.tokens.get(admin):
            headers["authorization"] = f"Bearer {registry_token(self.tokens[admin])}"
        started = time.monotonic()
        try:
            self.seen[key] = json.loads(bounded_fetch(base, method, path, limit, self.timeout, max_body, json.dumps(payload).encode() if method == "POST" else None, headers),
                                        parse_constant=refuse_constant)
        except _RegistryStatus as e:
            raise NoCantonSide(f"the token registry answered HTTP {e.args[0]}") from e
        except (ValueError, TypeError, RecursionError) as e:   # also a UnicodeError; the text is not the answer's, which may hold what cannot be written
            raise NoCantonSide("the token registry gave an answer that is not JSON") from e
        except (OSError, http.client.HTTPException) as e:
            why = f"the token registry cannot be read: {bounded_text(e)}"
            if limit >= self.deadline or not isinstance(e, TimeoutError):   # a request cut short by what was left of the block's budget is not the registry's failure
                REGISTRY_DOWN[("choice", base)] = (time.monotonic() + self.backoff, why)
            raise NoCantonSide(why) from e
        finally:
            self.spent[base] = self.spent.get(base, 0.0) + time.monotonic() - started
        return self.seen[key]


class Reth:
    def __init__(self, cfg: Config, ws):
        self.cfg, self.ws, self.next_id = cfg, ws, 0
        self.imported: list = []   # the (hash, raw transaction) pairs of the block the builder last made reth's head
        self.send_again: dict = {}   # hash -> raw of the transactions the node refused with SEND_AGAIN when they were put back; build() sends them once more when its block is head
        self.packed: dict = {}     # how the last build's transactions were chosen: `packed` (gas_used or gas_limits), and `offered`; `pack_reason` when gas_limits is a fallback

    def call(self, method: str, params: list):
        """A call on the builder-only WebSocket port."""
        self.next_id += 1
        self.ws.send(json.dumps({"jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params}))
        reply = json.loads(self.ws.recv())
        if "error" in reply:
            error = reply["error"] if isinstance(reply["error"], dict) else {}
            raise RethError(f"{method} failed: {reply['error']}", error.get("code"), error.get("message", ""))
        return reply["result"]

    def call_many(self, method: str, params_list: list, limit: int | None = None) -> list:
        """The same method for each of the params, as JSON-RPC batches on the WebSocket port: one batch, split only when its request would be
        over `limit` bytes (reth refuses a WebSocket request over 15 MB). The results are in the order of params_list."""
        limit = WS_REQUEST_BYTES if limit is None else limit
        out: list = []
        batch, size = [], 2
        for params in params_list:
            self.next_id += 1
            req = {"jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params}
            n = len(json.dumps(req)) + 1
            if batch and size + n > limit:
                out.extend(self._send_batch(method, batch))
                batch, size = [], 2
            batch.append(req)
            size += n
        if batch:
            out.extend(self._send_batch(method, batch))
        return out

    def _send_batch(self, method: str, batch: list) -> list:
        self.ws.send(json.dumps(batch))
        replies = json.loads(self.ws.recv())
        if not isinstance(replies, list):   # a single answer to the whole batch is an error
            raise BuilderError(f"{method} batch failed: {replies.get('error') if isinstance(replies, dict) else replies}")
        by_id = {r.get("id"): r for r in replies}
        out = []
        for req in batch:
            reply = by_id.get(req["id"])
            if reply is None or "error" in reply:
                raise BuilderError(f"{method} failed: {reply['error'] if reply else 'no answer in the batch'}")
            out.append(reply["result"])
        return out

    def engine(self, method: str, params: list):
        auth = {"authorization": "Bearer " + jwt_token(self.cfg.jwt_secret)}
        try:
            reply = post_json(self.cfg.engine_url, {"jsonrpc": "2.0", "id": 1, "method": method, "params": params}, auth)
        except urllib.error.URLError as e:
            raise BuilderError(f"{method} failed: {e}") from e
        if "error" in reply:
            raise BuilderError(f"{method} failed: {reply['error']}")
        return reply["result"]

    def forkchoice(self, head: str, safe: str, finalized: str):
        state = {"headBlockHash": head, "safeBlockHash": safe, "finalizedBlockHash": finalized}
        status = self.engine("engine_forkchoiceUpdatedV3", [state, None])["payloadStatus"]["status"]
        if status != "VALID":
            raise BuilderError(f"engine_forkchoiceUpdatedV3 answered {status}")


SAVED_FILE = "kept-transactions.json"   # in the work folder: the transactions of the blocks being made, until Canton has them or reth has them back


def saved_path(cfg: Config) -> Path:
    return Path(cfg.work_dir) / SAVED_FILE


def parse_saved(data: "bytes | str") -> list:
    """The entries of a kept file, checked: a JSON list in which every entry is an object with a string `hash` and a string `raw`, and an
    integer `number` (the block it belongs to) when it has one (a file from an older builder has none, and then the entries are one
    block's). Raises ValueError for anything else, bytes that are not valid text included. Every reader of the file uses this one check."""
    try:
        entries = json.loads(data)
    except RecursionError as e:   # nested too deep to read
        raise ValueError("nested too deep") from e
    if not isinstance(entries, list):
        raise ValueError("not a list")
    for e in entries:
        if not isinstance(e, dict) or not isinstance(e.get("hash"), str) or not isinstance(e.get("raw"), str) \
                or ("number" in e and type(e["number"]) is not int):
            raise ValueError("an entry is not a transaction with a hash and a raw string")
    return entries


def load_saved(path: Path) -> list | None:
    """The entries of the file at `path`, checked, or None when there is no file. The bytes are read and checked in one step, so a file that
    is not valid text fails the check like any other damaged one (ValueError); a file that cannot be read raises OSError."""
    try:
        data = path.read_bytes()
    except FileNotFoundError:
        return None
    return parse_saved(data)


def saved_file_entries(cfg: Config) -> list:
    """The entries of the kept file, [] when there is no file. A file that exists and cannot be read or checked is an error and stays as it
    is: the entries in it may be the only copy of other blocks' transactions, and they must not be overwritten or removed as if there were none."""
    path = saved_path(cfg)
    try:
        return load_saved(path) or []
    except (OSError, ValueError) as e:
        raise BuilderError(f"cannot read {path}: {e}") from e


def write_saved(cfg: Config, entries: list) -> None:
    """Writes the kept file atomically and to disk; the file is removed when there is nothing to keep."""
    path = saved_path(cfg)
    if not entries:
        path.unlink(missing_ok=True)
        return
    tmp = path.with_name(path.name + ".tmp")
    path.parent.mkdir(parents=True, exist_ok=True)
    with open(tmp, "w") as f:
        f.write(json.dumps(entries))
        f.flush()
        os.fsync(f.fileno())
    os.replace(tmp, path)


def other_blocks(entries: list, number: int | None) -> list:
    """The entries that are not block `number`'s. An entry with no number (an older file) is the block being made, so it is the block's own."""
    return [e for e in entries if "number" in e and e["number"] != number]


def save_kept(cfg: Config, pairs: list, number: int, attempt: "Attempt | None" = None) -> None:
    """Writes the (hash, raw transaction) pairs of the block about to be made, atomically and to disk, before reth takes them out of its
    pool: reth does not give an unwound block's transactions back, so after a crash this file is all that is left of them. Each entry
    carries the block's `number`; the entries of other blocks stay, and a block's earlier entries (a rebuild) are replaced. With a journal,
    each entry also names the run and attempt, so that the next run can close that attempt's record (`Producer.restore`)."""
    if not pairs:
        return
    path = saved_path(cfg)
    try:
        ref = {"run": attempt.journal.run_id, "attempt": attempt.seq} if attempt is not None and attempt.journal is not None else {}
        keep = other_blocks(saved_file_entries(cfg), number)   # a file that cannot be read and checked stops the save: it is not replaced
        write_saved(cfg, [*keep, *({"hash": h, "raw": raw, "number": number, **ref} for h, raw in pairs)])
    except OSError as e:
        raise BuilderError(f"cannot save the block's transactions to {path}: {e}") from e


def clear_saved(cfg: Config, number: int | None = None) -> None:
    """Called once Canton has the block or the transactions are back in reth's pool. With a `number` only that block's entries go; the
    others stay. A file that cannot be changed is harmless: sent again, its transactions are `already known` or have a used nonce. A file
    that cannot be read and checked stays as it is, with or without a number: it may be the only copy of other blocks' transactions."""
    try:
        if saved_path(cfg).exists():
            entries = saved_file_entries(cfg)   # raises for a file that cannot be read and checked: it is left alone
            if number is None:
                saved_path(cfg).unlink(missing_ok=True)
            else:
                write_saved(cfg, other_blocks(entries, number))
    except (OSError, BuilderError):
        pass


UNRESOLVED_FILE = "unresolved.json"   # in the work folder: the Advance whose answer did not arrive, until it is settled


class Unresolved(BuilderError):
    """The command of an Advance with no answer has no completion yet and its window is not over: nothing may be decided."""


def unresolved_path(cfg: Config) -> Path:
    return Path(cfg.work_dir) / UNRESOLVED_FILE


def save_unresolved(cfg: Config, resolve: dict) -> None:
    """Written to disk before the unknown outcome is reported, so that a restart settles the command before it moves reth anywhere."""
    path = unresolved_path(cfg)
    tmp = path.with_name(path.name + ".tmp")
    try:
        path.parent.mkdir(parents=True, exist_ok=True)
        with open(tmp, "w") as f:
            f.write(json.dumps(resolve))
            f.flush()
            os.fsync(f.fileno())
        os.replace(tmp, path)
        fd = os.open(path.parent, os.O_RDONLY)   # the new name has to survive a crash too, as the journal's does
        try:
            os.fsync(fd)
        finally:
            os.close(fd)
    except OSError as e:
        raise BuilderError(f"cannot save the unresolved command to {path}: {e}") from e


def load_unresolved(cfg: Config) -> dict | None:
    try:
        found = json.loads(unresolved_path(cfg).read_text())
        if isinstance(found.get("commandId"), str) and isinstance(found.get("hash"), str) and type(found.get("begin")) is int \
                and type(found.get("submittedAt")) in (int, float) and math.isfinite(found["submittedAt"]) and found["submittedAt"] > 0:   # the window starts there: a record with no time (or NaN, infinity, zero, a negative one) is not one to settle by it
            return found
    except FileNotFoundError:
        return None
    except (OSError, ValueError, AttributeError) as e:
        raise BuilderError(f"cannot read {unresolved_path(cfg)}: {e}") from e
    raise BuilderError(f"{unresolved_path(cfg)} is not an unresolved command")


def clear_unresolved(cfg: Config) -> None:
    try:
        unresolved_path(cfg).unlink(missing_ok=True)
    except OSError:
        pass


def genesis_hash(reth: Reth) -> str:
    """The hash of the chain's block 0 on this reth."""
    found = reth.call("eth_getBlockByNumber", ["0x0", False])
    if not isinstance(found, dict) or not isinstance(found.get("hash"), str):
        raise BuilderError("reth did not answer with its genesis block")
    return found["hash"]


def check_chain(reth: Reth, u: dict) -> None:
    """The in-doubt record names the chain it was made on (the genesis hash). A record from another chain, left behind when that chain was
    taken down and a new one was started, is not this chain's command: it is refused, and the person who runs the builder removes it."""
    if isinstance(u.get("genesis"), str) and u["genesis"] != genesis_hash(reth):
        raise BuilderError(f"the in-doubt command {u['commandId']} in {unresolved_path(reth.cfg)} was made on another chain (genesis {u['genesis']}, "
                           f"this reth's is {genesis_hash(reth)}): if that chain is gone, remove that file and {saved_path(reth.cfg)}")


def put_back(reth: Reth, number: int | None = None) -> list:
    """reth does not return an unwound block's transactions to its pool, so the builder sends them again. A transaction the pool already
    has, or one whose nonce is used, is not a problem. Returns [{transaction, error}] for the ones reth refused for another reason: they
    are not in the pool, and the caller reports them. The saved copy of the block `number` is cleared (only its entries) when the transactions have been sent; when sending raises, nothing is forgotten
    (the list and the saved copy stay), so a second put_back or the next start's recover_saved sends them all again."""
    lost = resend(reth, reth.imported)
    reth.imported = []   # only after the resend returned: if it dies midway, the failure handler's put_back sends everything again
    clear_saved(reth.cfg, number)
    return lost


RESENT_ALREADY = ("already known", "known transaction", "nonce too low", "already imported")   # reth's answers that mean the transaction is not lost
SEND_AGAIN = "the head moved while the transaction was checked: send it again"   # the node's frame validator after a move back: it holds until a block of the unwound height is head again


def resend(reth: Reth, pairs: list) -> list:
    """Sends (hash, raw transaction) pairs to reth's pool again. Returns [{transaction, error}] for the ones reth refused for a reason
    other than already having them or the nonce being used: those are not in the pool."""
    lost = []
    for hash_, raw in pairs:
        try:
            reth.call("eth_sendRawTransaction", [raw])
        except BuilderError as e:
            if not any(m in str(e).lower() for m in RESENT_ALREADY):
                lost.append({"transaction": hash_, "error": str(e)})
                if SEND_AGAIN in str(e):
                    reth.send_again[hash_] = raw
    return lost


def is_frame_json(t: dict) -> bool:
    return str(t.get("type", "")).lower() in ("0x6", "0x06")


def gas_of(t: dict) -> int:
    """The gas limit of a pending transaction. A frame transaction has none of its own in the pool's JSON unless the node gives one: it is the most its frames may use."""
    if t.get("gas") is not None:
        return int(t["gas"], 16)
    sender = str(t.get("from") or t.get("sender") or "").lower()
    return frames.anchors(sender, frames.frames_of_json(t)).max_gas


def price(t: dict) -> int:
    """What a pending transaction offers for each unit of gas, to put them in order. A frame transaction's max fee is a total for the gas it may use."""
    per_gas = t.get("maxFeePerGas") or t.get("gasPrice")
    if per_gas is None and t.get("maxFee") is not None:
        gas = gas_of(t)
        return int(t["maxFee"], 16) // gas if gas else 0
    return int(per_gas or "0x0", 16)


def with_frame_sender(t: dict, raw) -> dict:
    """`t` with `from` the sender field of the transaction's bytes when they are a frame transaction (nothing is recovered, and the field is the truth whatever
    the pool's JSON says), else `t` as it is. A frame transaction that cannot be read is an error."""
    try:
        sender = frames.sender_if_frame(raw)
    except frames.FrameTxError as e:
        raise BuilderError(f"a pending transaction of type 0x06 cannot be read: {e.code}") from e
    return t if sender is None else {**t, "from": sender}


MIN_TX_GAS = 21000   # the least gas any transaction uses
OVERSIZED_REPLY_CODE = -32008   # the code of reth's (jsonrpsee's) answer "Response is too big": a reply over the node's size limit
WS_REQUEST_BYTES = 10_000_000   # the most a request to reth's WebSocket port may hold: reth refuses one over 15 MB (a batch of fetches is split by this; the offered raw hex stays under it)


def choose_txs(pending: dict, budget: int, exclude: set, used_each: int | None = None) -> list:
    """Takes transactions from reth's pending pool, best price first, each sender's in nonce order, until the gas
    budget is used. A transaction whose gas limit is more than the budget left, or that is excluded, ends its sender's turn: its
    followers could not run without it. What a chosen transaction takes off the budget is its gas limit, or `used_each` when that is given."""
    queues = [[t for _, t in sorted(by_nonce.items(), key=lambda kv: int(kv[0]))] for by_nonce in pending.values()]
    chosen = []
    while queues:
        queues.sort(key=lambda q: price(q[0]), reverse=True)
        head = queues[0].pop(0)
        limit = gas_of(head)
        if head["hash"] in exclude or limit > budget:
            queues.pop(0)
            continue
        chosen.append(head)
        budget -= limit if used_each is None else used_each
        queues = [q for q in queues if q]
    return chosen


def rlp_item(b: bytes, i: int) -> tuple:
    """(start, end, payload start) of the RLP item at i."""
    p = b[i]
    if p < 0x80:
        return i, i + 1, i
    if p < 0xB8:
        return i, i + 1 + p - 0x80, i + 1
    if p < 0xC0 or p >= 0xF8:
        n = p - (0xB7 if p < 0xC0 else 0xF7)
        return i, i + 1 + n + int.from_bytes(b[i + 1:i + 1 + n], "big"), i + 1 + n
    return i, i + 1 + p - 0xC0, i + 1


def split_block(raw: bytes) -> tuple:
    """The header and the transaction list of a block's RLP, each as it sits there."""
    _, end, at = rlp_item(raw, 0)
    h0, h1, _ = rlp_item(raw, at)
    t0, t1, _ = rlp_item(raw, h1)
    if end != len(raw):
        raise BuilderError("the raw block is not one RLP list")
    return raw[h0:h1], raw[t0:t1]


# ---- Canton ----------------------------------------------------------------------------------------------------

COMPLETION_IDLE_MS = 1000   # how long the completions stream waits for another completion before it ends
COMPLETION_TIMEOUT = 5.0    # seconds a completions read waits in all
COMPLETION_LIMIT = 500      # completions a read of the command's own outcome takes at most; a full page is followed by the next
MIN_RESOLVE_SECONDS = 120.0   # the least CZE_RESOLVE_SECONDS: the window starts on the builder's clock, so it must be long beside the skew the clocks may have
SKEW_SECONDS = 30.0           # Canton's time further than this ahead of the builder's clock is a skew, not a window that has passed
COMPLETION_READS = 20       # pages one look for a command's completion reads at most


def record_seconds(text) -> float | None:
    """Canton's record time (an ISO 8601 UTC string, up to nanoseconds, as in "2026-10-23T10:00:00.123456789Z") as epoch seconds, or None
    when it is not one."""
    match = re.fullmatch(r"(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d)(?:\.(\d+))?Z", text) if isinstance(text, str) else None
    if not match:
        return None
    whole = datetime.strptime(match.group(1), "%Y-%m-%dT%H:%M:%S").replace(tzinfo=timezone.utc).timestamp()
    return whole + float("0." + match.group(2)) if match.group(2) else whole


def completion_in(items: list, command_id: str) -> tuple:
    """(the command's outcome in a completions read, the last offset the read reached, Canton's time the read reached). The outcome is None
    when the read shows no completion of the command, else {"committed": True, "updateId", "completionOffset"} (status code 0 or no status)
    or {"committed": False, "reason", "unresponsive"?, "reportedByParticipant"?} (any other status code; "unresponsive": the parties a mediator's timeout names; "reportedByParticipant": a participant wrote the status). Canton's time is the latest OffsetCheckpoint record time in the read (epoch
    seconds; with several synchronizers in one checkpoint, the earliest of them), None when the read has no checkpoint with one."""
    found, last, reached = None, None, None
    for item in items:
        response = item.get("completionResponse", {}) if isinstance(item, dict) else {}
        for kind in ("Completion", "OffsetCheckpoint"):
            value = response.get(kind, {}).get("value") if isinstance(response.get(kind), dict) else None
            if isinstance(value, dict) and type(value.get("offset")) is int:
                last = value["offset"] if last is None else max(last, value["offset"])
        checkpoint = response.get("OffsetCheckpoint", {}).get("value") if isinstance(response.get("OffsetCheckpoint"), dict) else None
        times = checkpoint.get("synchronizerTimes") if isinstance(checkpoint, dict) else None
        stamps = [record_seconds(t.get("recordTime")) for t in times if isinstance(t, dict)] if isinstance(times, list) else []
        if stamps and None not in stamps:
            reached = min(stamps) if reached is None else max(reached, min(stamps))
        done = response.get("Completion", {}).get("value") if isinstance(response.get("Completion"), dict) else None
        if not isinstance(done, dict) or done.get("commandId") != command_id:
            continue
        status = done.get("status") if isinstance(done.get("status"), dict) else {}
        code = status.get("code", 0)
        if code in (0, None):
            update_id, offset = done.get("updateId"), done.get("offset")
            found = {"committed": True, "updateId": update_id if isinstance(update_id, str) else None,
                     "completionOffset": offset if type(offset) is int else None}
        else:
            found = {"committed": False, "reason": f"Canton failed the command (status {code}): {str(status.get('message', ''))[:500]}"}
            if names := unresponsive_of_status(status):
                found["unresponsive"] = names   # the parties the mediator says did not confirm in time
            if reported_in_status(status):
                found["reportedByParticipant"] = True   # a participant wrote this status: see `reported_in`
        break
    return found, last, reached


class PageFailed(OSError):
    """A page of a list after the first that the participant refused."""


class Ledger:
    def __init__(self, cfg: Config):
        self.cfg = cfg

    @property
    def auth(self) -> dict:
        """The bearer header. A token file is read on every call, so a token that is rotated needs no restart."""
        token = Path(self.cfg.ledger_token_file).read_text().strip() if self.cfg.ledger_token_file else self.cfg.ledger_token
        return {"authorization": "Bearer " + token} if token else {}

    def end(self) -> int:
        """The ledger end: the offset after everything the participant has recorded so far."""
        request = urllib.request.Request(self.cfg.ledger_url + "/v2/state/ledger-end", headers=self.auth)
        with urllib.request.urlopen(request, timeout=60) as r:
            return int(json.load(r)["offset"])

    def completion(self, command_id: str, begin: int) -> dict | None:
        """What the builder user's completions after offset `begin` say about the command: {"committed": True, "updateId", "completionOffset"}
        or {"committed": False, "reason"}, or None while there is no completion of it (it may still be in progress). Raises when the
        completions cannot be read."""
        return self.completion_and_time(command_id, begin)[0]

    def completion_and_time(self, command_id: str, begin: int) -> tuple:
        """(`completion`, Canton's time the read reached: the latest OffsetCheckpoint record time in the completions after `begin`, epoch
        seconds, None when there is none). A command that has no completion once this time is past the last moment it could commit never
        will have one. Raises when the completions cannot be read."""
        reached = None
        for _ in range(COMPLETION_READS):
            body = {"userId": self.cfg.ledger_user, "parties": [self.cfg.party], "beginExclusive": begin}
            try:
                items = post_json(f"{self.cfg.ledger_url}/v2/commands/completions?limit={COMPLETION_LIMIT}&stream_idle_timeout_ms={COMPLETION_IDLE_MS}",
                                  body, self.auth, timeout=COMPLETION_TIMEOUT)
            except urllib.error.HTTPError as e:
                e.close()
                raise
            if not isinstance(items, list):
                raise ValueError("the completions are not a list")
            found, last, seen = completion_in(items, command_id)
            if seen is not None:
                reached = seen if reached is None else max(reached, seen)
            if found or len(items) < COMPLETION_LIMIT or last is None or last <= begin:
                return found, reached
            begin = last   # a full page without the command: read on from where it ended
        return None, reached

    def readers(self) -> list:
        """The builder, then the parties given with --read-as."""
        return [self.cfg.party, *(p for p in self.cfg.read_as if p != self.cfg.party)]

    def _created(self, identifier_filter: dict, offset: int | None = None) -> list:
        """The created events of the active contracts the builder can see that match the filter. Read LIST_PAGE at a time, so that a list anyone can
        make long is never refused for its length: every page at the ledger end the first was read at (the participant refuses a page token
        used with any other offset than the one the first request named). The whole read, the ledger end included, may take LIST_TOTAL seconds.
        With an `offset` the list is as of that offset, and the ledger end is not read."""
        deadline = time.monotonic() + LIST_TOTAL
        left = lambda: deadline - time.monotonic()
        if left() <= 0:
            raise TimeoutError(f"the list took longer than {LIST_TOTAL} s")
        if offset is None:
            request = urllib.request.Request(self.cfg.ledger_url + "/v2/state/ledger-end", headers=self.auth)
            with urllib.request.urlopen(request, timeout=min(LIST_TIMEOUT, left())) as r:
                offset = json.load(r)["offset"]
        filters = {p: {"cumulative": [{"identifierFilter": identifier_filter}]} for p in self.readers()}
        body = {"eventFormat": {"filtersByParty": filters, "verbose": False}, "activeAtOffset": offset, "maxPageSize": LIST_PAGE}
        found = []
        for number in range(LIST_MAX_PAGES):
            if left() <= 0:
                raise TimeoutError(f"the list took longer than {LIST_TOTAL} s")
            try:
                page = post_json(self.cfg.ledger_url + "/v2/state/active-contracts-page", body, self.auth, timeout=min(LIST_TIMEOUT, left()))
            except urllib.error.HTTPError as e:
                if not number:
                    raise
                try:
                    why = bounded_text(e.read(300).decode("utf-8", "replace"))
                finally:
                    e.close()   # a later page that fails is never read as "no such template": the list is unreadable
                raise PageFailed(f"page {number + 1} answered HTTP {e.code}: {why}") from None
            found += [e["contractEntry"]["JsActiveContract"]["createdEvent"] for e in page["activeContracts"] if "JsActiveContract" in e["contractEntry"]]
            if not page.get("nextPageToken"):
                return found
            body = {**body, "pageToken": page["nextPageToken"]}
        raise ValueError(f"the list is longer than {LIST_MAX_PAGES} pages of {LIST_PAGE}")

    def active(self, template: str) -> list:
        """The create arguments (with contract ids) of the active contracts of a template the builder can see."""
        flt = {"TemplateFilter": {"value": {"templateId": template, "includeCreatedEventBlob": False}}}
        return [{"contractId": e["contractId"], **e["createArgument"]} for e in self._created(flt)]

    def interface_views(self, interface: str, offset: int | None = None) -> list:
        """(contract id, view) of the active contracts of a token standard interface that the builder can see (as of `offset`, the ledger end by
        default); the view is None if the participant shows none."""
        flt = {"InterfaceFilter": {"value": {"interfaceId": interface, "includeInterfaceView": True, "includeCreatedEventBlob": False}}}
        found = []
        for e in self._created(flt, offset):
            views = [v["viewValue"] for v in e.get("interfaceViews") or [] if v.get("viewStatus", {}).get("code", 0) == 0 and v.get("viewValue")]
            found.append((e["contractId"], views[0] if views else None))
        return found

    def active_allocations(self) -> dict:
        """The token standard's allocations that are active and that the builder can see: id -> the allocation's
        specification (executor, deadlines, the transfer leg), or None if the participant shows no view of it."""
        return {cid: view["allocation"] if view else None for cid, view in self.interface_views(ALLOCATION)}

    def active_transfers(self) -> dict:
        """The token standard's transfer instructions that are active and that the builder can see: id -> the instruction's view (transfer, status), or None
        if the participant shows no view of it."""
        return dict(self.interface_views(TRANSFER_INSTRUCTION))

    def archived_by(self, gateway: str, cid: str) -> tuple:
        """(archived, choice) of a contract, as the gateway's view of it shows: the archived event's offset (`events-by-contract-id`), then the ledger-effects shape of the
        transaction at that offset, whose consuming exercise of the contract names the choice. `archived` is False when the contract's events show no archive (it is
        active), True when they show one, and None when that cannot be told (not visible, a read that fails, an answer that cannot be used). `choice` is the choice
        that archived it, None when it is not archived or when the transaction shows no such exercise or cannot be read."""
        flt = {gateway: {"cumulative": [{"identifierFilter": {"WildcardFilter": {"value": {"includeCreatedEventBlob": False}}}}]}}
        try:
            found = post_json(self.cfg.ledger_url + "/v2/events/events-by-contract-id", {"contractId": cid, "eventFormat": {"filtersByParty": flt, "verbose": False}}, self.auth,
                              timeout=ACCEPTANCE_TIMEOUT)
            if not isinstance(found, dict):
                return None, None
            if not found.get("archived"):
                return (False, None) if isinstance(found.get("created"), dict) else (None, None)
            archived = found["archived"]["archivedEvent"]
            if not isinstance(archived, dict) or type(archived.get("offset")) is not int:
                return None, None
        except urllib.error.HTTPError as e:
            e.close()
            return None, None
        except (OSError, ValueError, RecursionError, KeyError, TypeError, AttributeError, http.client.HTTPException):
            return None, None
        body = {"offset": archived["offset"], "updateFormat": {"includeTransactions": {
            "eventFormat": {"filtersByParty": flt, "verbose": False}, "transactionShape": "TRANSACTION_SHAPE_LEDGER_EFFECTS"}}}
        try:   # archived: what cannot be read now only leaves the choice unknown
            update = post_json(self.cfg.ledger_url + "/v2/updates/update-by-offset", body, self.auth, timeout=ACCEPTANCE_TIMEOUT)
            for event in update["update"]["Transaction"]["value"]["events"]:
                exercised = event.get("ExercisedEvent") if isinstance(event, dict) else None
                exercised = exercised.get("value", exercised) if isinstance(exercised, dict) else None
                if isinstance(exercised, dict) and exercised.get("contractId") == cid and exercised.get("consuming") and isinstance(exercised.get("choice"), str):
                    return True, exercised["choice"]
        except urllib.error.HTTPError as e:
            e.close()
        except (OSError, ValueError, RecursionError, KeyError, TypeError, AttributeError, http.client.HTTPException):
            pass
        return True, None

    def archiving_choice(self, gateway: str, cid: str) -> str | None:
        """The choice that archived this contract (`archived_by`). None when it cannot be told (the contract is not archived, not visible, the transaction shows no
        such exercise, a read that fails or an answer that cannot be used): that says nothing, so nobody is held for it."""
        return self.archived_by(gateway, cid)[1]

    def active_holdings(self, offset: int | None = None) -> list:
        """The token standard's holdings that the builder can see (as of `offset`, the ledger end by default): each one's contract id and view (owner,
        instrument, amount, lock, meta)."""
        return [{"contractId": cid, **view} for cid, view in self.interface_views(HOLDING, offset) if view]

    def chain_of_commit(self, number: int, head_hash: str, offset: int | None, update_id: str | None) -> dict | None:
        """The ZkChain contract that the commit of block `number` created, read from that commit's own transaction (at its completion offset, else by its
        update id), as `head()` gives it. It is returned only when the transaction created exactly one ZkChain, built by the builder, at block `number`
        with head `head_hash`, and that contract is still active (read by its id). None for anything else, a read that fails included: the caller then
        searches the active contracts."""
        flt = {self.cfg.party: {"cumulative": [{"identifierFilter": {"TemplateFilter": {"value": {"templateId": CHAIN, "includeCreatedEventBlob": False}}}}]}}
        shape = {"updateFormat": {"includeTransactions": {"eventFormat": {"filtersByParty": flt, "verbose": False}, "transactionShape": "TRANSACTION_SHAPE_ACS_DELTA"}}}
        if type(offset) is int:
            path, key = "/v2/updates/update-by-offset", {"offset": offset}
        elif isinstance(update_id, str):
            path, key = "/v2/updates/update-by-id", {"updateId": update_id}
        else:
            return None
        try:
            update = post_json(self.cfg.ledger_url + path, {**key, **shape}, self.auth, timeout=COMMIT_READ_TIMEOUT)
            tx = update["update"]["Transaction"]["value"]
            if isinstance(update_id, str) and tx.get("updateId") != update_id:
                return None
            made = []
            for event in tx["events"]:
                created = event.get("CreatedEvent") if isinstance(event, dict) else None
                created = created.get("value", created) if isinstance(created, dict) else None
                if isinstance(created, dict) and str(created.get("templateId", "")).endswith(":Zk.Chain:ZkChain"):
                    made.append(created)
            if len(made) != 1:
                return None
            args = made[0]["createArgument"]
            if args.get("builder") != self.cfg.party or int(args["headNumber"]) != number or str(args["headHash"]).lower().removeprefix("0x") != head_hash.lower().removeprefix("0x"):
                return None
            chain = {"contractId": made[0]["contractId"], **args}
            if self.cfg.twin_registry_url and chain.get("gateway") not in self.readers():   # `head()` says why
                return None
        except urllib.error.HTTPError as e:
            e.close()
            return None
        except (OSError, ValueError, RecursionError, KeyError, TypeError, AttributeError, http.client.HTTPException):
            return None
        return chain if self.archived_by(self.cfg.party, chain["contractId"])[0] is False else None

    def head(self) -> dict:
        # Parties given with --read-as may let the builder see other builders' chains; only the ones it builds count.
        found = [c for c in self.active(CHAIN) if c.get("builder") == self.cfg.party]
        if len(found) != 1:   # the chain has exactly one state contract
            raise BuilderError(f"expected one active ZkChain contract built by {self.cfg.party}, found {len(found)}")
        gateway = found[0]["gateway"]
        if self.cfg.twin_registry_url and gateway not in self.readers():   # checked on the first read that succeeds: an unreachable Canton is retried as ever
            raise ReaderMissing(f"--twin-registry-url needs the builder to read as the chain's gateway party ({gateway}): add --read-as {gateway}")
        return found[0]

    def advance(self, chain: dict, argument: dict, command_id: str | None = None, disclosed: list | None = None) -> dict:
        """Submits the Advance and waits. Returns what the participant answered: {"updateId", "completionOffset"} (None for what it did not say)."""
        command = {"ExerciseCommand": {"templateId": CHAIN, "contractId": chain["contractId"], "choice": "Advance", "choiceArgument": argument}}
        body = {"commands": [command], "commandId": command_id or str(uuid.uuid4()), "userId": self.cfg.ledger_user,
                "actAs": [self.cfg.party], "readAs": self.readers()}
        shown = list(self.cfg.disclosed)   # --disclosed, then the venue trades' allocations and what the registries name: a contract once, by its id, as the copy that has a synchronizerId
        where = {d.get("contractId"): i for i, d in enumerate(shown) if isinstance(d, dict)}
        for d in disclosed or []:
            i = where.get(d.get("contractId"))
            if i is None:
                where[d.get("contractId")] = len(shown)
                shown.append(d)
            else:
                shown[i] = better_copy(shown[i], d)
        if shown:
            body["disclosedContracts"] = shown
        if self.cfg.package_id:   # without it Canton picks the highest version every hosting participant has vetted, so vetting a new one would switch it
            body["packageIdSelectionPreference"] = [self.cfg.package_id]
        answer = post_json(self.cfg.ledger_url + "/v2/commands/submit-and-wait", body, self.auth)
        answer = answer if isinstance(answer, dict) else {}
        update_id, offset = answer.get("updateId"), answer.get("completionOffset")
        return {"updateId": update_id if isinstance(update_id, str) else None, "completionOffset": offset if type(offset) is int else None}

    def paid_traffic(self, command_id: str, offset: int) -> int | None:
        """The traffic the participant paid for the command's confirmation request (`paidTrafficCost` of its completion, in bytes), or None.
        Reads the one completion at `offset` (the answer of submit-and-wait): it asks for one (limit=1), so the read ends at the command's
        completion and does not wait out the idle timeout for more; it waits for it only a few seconds. The participant may show one
        OffsetCheckpoint at the offset before it (the cached checkpoint, which counts toward the limit): when the one item is that, the read is
        made once more with limit=2, the checkpoint and then the completion, which ends at the second item as well. This never raises: a block
        Canton committed stays committed whatever this read does."""
        if completions_paused():   # a read that timed out leaves the participant alone for a minute, as the traffic read does
            return None
        body = {"userId": self.cfg.ledger_user, "parties": [self.cfg.party], "beginExclusive": max(0, offset - 1)}
        try:
            for limit in (1, 2):
                items = post_json(f"{self.cfg.ledger_url}/v2/commands/completions?limit={limit}&stream_idle_timeout_ms={COMPLETION_IDLE_MS}", body, self.auth,
                                  timeout=COMPLETION_TIMEOUT)
                if limit == 2 or not _only_a_checkpoint(items):
                    break
            return paid_traffic_cost(items, command_id)
        except urllib.error.HTTPError as e:
            e.close()
            return None
        except Exception as e:   # no answer, an error answer, nonsense, or a token file that cannot be read
            if isinstance(e, TimeoutError) or isinstance(getattr(e, "reason", None), TimeoutError):
                pause_completions()
            return None


def _only_a_checkpoint(items: object) -> bool:
    """True when a completions read shows no completion and its one item is an OffsetCheckpoint."""
    if not isinstance(items, list) or len(items) != 1 or not isinstance(items[0], dict):
        return False
    shown = items[0].get("completionResponse")
    return isinstance(shown, dict) and "OffsetCheckpoint" in shown and "Completion" not in shown


# ---- the legs a block records ----------------------------------------------------------------------------------

def run(cmd: str, *args: str) -> None:
    # Its own session: a Ctrl-C or a service manager's signal to the builder's group must not cut a proof short.
    name = Path(cmd.split()[0]).name if cmd.split() else "the input tool"
    try:
        done = subprocess.run([*cmd.split(), *args], capture_output=True, text=True, start_new_session=True)
    except OSError as e:   # the tool is not there, or cannot be started
        raise InputToolUnavailable(f"{name} could not be started: {e.strerror or type(e).__name__}") from e
    if done.returncode != 0:
        # Exit code 1 is what the tool itself ends with when it refuses a block (an error of its input code). A shell's 126 and 127 (not executable, not found:
        # for example `cargo`), a build failure, a signal (a negative code) or any other code is the tool's setup failing, not the block.
        kind = InputToolError if done.returncode == 1 else InputToolUnavailable
        raise kind(f"{name} failed: {(done.stderr or done.stdout).strip()[-400:]}")


def run_prover(cmd: str, args: list, env: dict | None = None, timeout: float | None = None) -> None:
    """Runs the prove command for the pool: one call per try, so that a test can see each (the pool looks this name up at every call)."""
    run_command(cmd, args, env, timeout)


def new_pool(provers: list, timeout: float = DEFAULT_TIMEOUT, stop: "threading.Event | None" = None, no_worker_retry_max: float = NO_WORKER_RETRY_MAX,
             cooldown_max: float = COOLDOWN_MAX, lock: "ProverLock | None" = None) -> Pool:
    return Pool(provers, timeout, run=lambda *a, **k: run_prover(*a, **k), stop=stop, no_worker_retry_max=no_worker_retry_max, cooldown_max=cooldown_max, lock=lock)


def utcnow() -> datetime:
    return datetime.now(timezone.utc)


def canton_amount(base: int) -> str:
    """A wrapped token amount in base units as the Canton amount it stands for, exactly: 40000000000 -> "4.0"."""
    whole, fraction = divmod(base, UNIT)
    return f"{whole}.{str(fraction).rjust(10, '0').rstrip('0') or '0'}"


def base_units(amount) -> int | None:
    """A Canton amount (digits, then a point and one to ten digits, or just digits) in base units; None for anything else."""
    found = re.fullmatch(r"(\d+)(?:\.(\d{1,10}))?", amount) if isinstance(amount, str) else None
    return int(found[1]) * UNIT + int((found[2] or "").ljust(10, "0")) if found else None


@dataclass
class LegEvent:
    """One Leg event of the gateway contract: what a transaction of the block asked of Canton."""
    kind: int
    id: str        # 64 lowercase hex digits
    token: str     # 40
    account: str   # 40: the recipient of a deposit, the holder who burnt, or the payee
    amount: int    # in base units
    party: str     # a withdrawal's receiver, as the text the holder sent; empty otherwise
    tx: str        # the hash of the transaction that made the event
    gateway: str = ""   # the registered gateway (40 lowercase hex digits) that recorded it; empty for the chain's first gateway


def decode_leg(log: dict) -> LegEvent:
    """A Leg log of the gateway: the event's six non-indexed fields, ABI encoded. Anything else is an error."""
    try:
        data = bytes.fromhex(log["data"][2:])
        words = [data[i:i + 32] for i in range(0, 192, 32)]
        kind, amount, offset = int.from_bytes(words[0], "big"), int.from_bytes(words[4], "big"), int.from_bytes(words[5], "big")
        size = int.from_bytes(data[192:224], "big")
        padded = 224 + -(-size // 32) * 32
        well_formed = (kind in (DEPOSIT, WITHDRAWAL, PAYMENT) and offset == 0xC0 and len(data) == padded and not any(words[2][:12] + words[3][:12])
                       and not any(data[224 + size:]))
        if not well_formed:
            raise ValueError("not the gateway's Leg event")
        return LegEvent(kind, words[1].hex(), words[2][12:].hex(), words[3][12:].hex(), amount,
                        data[224:224 + size].decode(errors="replace"), log["transactionHash"])
    except (KeyError, ValueError, TypeError, IndexError) as e:
        raise BuilderError(f"cannot read a Leg event of the gateway: {e}") from e


def registered_of_kind(chain: dict, wanted: str) -> list:
    """The addresses (40 lowercase hex digits) of the entries of one kind ("Gateway" or "Vault") in the chain's registry (`ZkChain.contracts`), in the
    registry's order. A chain with no registry has none."""
    found = []
    for entry in chain.get("contracts") or []:
        try:
            kind, address = entry["contractKind"], entry["contractAddress"]
            kind = kind.get("tag") if isinstance(kind, dict) else kind
            if kind not in ("Gateway", "Vault") or not re.fullmatch(r"[0-9a-f]{40}", address):
                raise ValueError(kind)
        except (KeyError, TypeError, ValueError, AttributeError) as e:
            raise BuilderError(f"the chain record's registry holds an entry the builder cannot read: {entry!r}") from e
        if kind == wanted:
            found.append(address)
    return found


def registered_gateways(chain: dict) -> list:
    """The addresses of the Gateway entries of the chain's registry. A chain with no registry, or only vaults, has none."""
    return registered_of_kind(chain, "Gateway")


def pinned_twins(chain: dict) -> dict:
    """The twins the chain record pins (`ZkChain.twins`, from package 0.5.0): ERC-20 address -> (the pinned TwinRules contract id, the ERC-20's
    decimals). A chain with no twins has none; an entry the builder cannot read is an error."""
    found = {}
    for entry in chain.get("twins") or []:
        try:
            token, rules, decimals = entry["twinToken"], entry["twinRules"], int(entry["twinDecimals"])
            if not re.fullmatch(r"[0-9a-f]{40}", token) or not isinstance(rules, str) or not rules or not 0 <= decimals <= 36:
                raise ValueError(token)
        except (KeyError, TypeError, ValueError) as e:
            raise BuilderError(f"the chain record pins a twin the builder cannot read: {entry!r}") from e
        found[token] = (rules, decimals)
    return found


def pinned_instruments(chain: dict) -> dict:
    """The instruments the chain record pins (`ZkChain.pins`, from package 0.7.0): (admin, instrument id) -> (the one wrapper, the gate), both 40 lowercase hex digits.
    A chain with no pins has none; an entry the builder cannot read is an error."""
    found = {}
    for entry in chain.get("pins") or []:
        try:
            instrument, wrapper, gate = entry["pinInstrument"], entry["pinWrapper"], entry["pinGate"]
            key = (instrument["admin"], instrument["id"])
            if not all(isinstance(x, str) and x for x in key) or not all(isinstance(x, str) and re.fullmatch(r"[0-9a-f]{40}", x) for x in (wrapper, gate)):
                raise ValueError(key)
        except (KeyError, TypeError, ValueError) as e:
            raise BuilderError(f"the chain record pins an instrument the builder cannot read: {entry!r}") from e
        found[key] = (wrapper, gate)
    return found


def pin_named(canton: "Canton", registration: dict) -> list:
    """The pins that name the registration's instrument or its wrapper: (instrument, wrapper, gate) each. None for a registration that is not pinned."""
    key = (registration["instrumentId"]["admin"], registration["instrumentId"]["id"])
    return [(i, w, g) for i, (w, g) in canton.pins.items() if i == key or w == registration["evmToken"]]


def pin_problem(canton: "Canton", registration: dict, account: str, kind: str) -> "str | None":
    """Why a deposit-kind leg (`kind` "deposit": the recipient is `account`) or a withdrawal-kind leg ("withdrawal": the burner is `account`) of this registration breaks the pin,
    or None. Daml's `pinFor` checks the same: a registration of a pinned instrument or wrapper is the pin's own pair, and the leg is for the pin's gate alone."""
    named = pin_named(canton, registration)
    if not named:
        return None
    key = (registration["instrumentId"]["admin"], registration["instrumentId"]["id"])
    if len(named) != 1 or named[0][0] != key or named[0][1] != registration["evmToken"]:
        return "the token is a registration of a pinned instrument or wrapper that is not the pin's own pair"
    gate = named[0][2]
    if account != gate:
        return f"the instrument is pinned to the gate {gate}: a {kind} of it is " + ("for that gate alone" if kind == "deposit" else "burnt by that gate alone")
    return None


def pin_trade_problem(canton: "Canton", registration: dict) -> "str | None":
    """A venue trade of a pinned instrument or wrapper is refused, whatever its registration."""
    return "the instrument or the wrapper is pinned: a venue does not trade it" if pin_named(canton, registration) else None


def read_legs(reth: Reth, chain: dict, block_hash: str) -> list:
    """The block's Leg events, in log order, which is the order of the gateway's running hash. This is reth's own view and nothing
    depends on it being honest: the hash in the proven state decides, and Daml compares the legs sent with it. The first gateway's events come
    first, then each registered gateway's in the registry's order (each marked with its `gateway`), the order Advance settles them in."""
    events = []
    for address in ["", *registered_gateways(chain)]:
        logs = reth.call("eth_getLogs", [{"blockHash": block_hash, "address": "0x" + (address or chain["gatewayAddress"]), "topics": [LEG_TOPIC]}])
        events += [dataclasses.replace(decode_leg(log), gateway=address) for log in logs]
    return events


def claim_used(reth: Reth, chain: dict, block_hash: str, claim_id: str) -> bool:
    """Whether the gateway's `used[claim_id]` is set at the block (its slot 1 mapping)."""
    slot = "0x" + keccak256(bytes.fromhex(claim_id) + (1).to_bytes(32, "big")).hex()
    return int(reth.call("eth_getStorageAt", ["0x" + chain["gatewayAddress"], slot, block_hash]), 16) != 0


def proofs_of(reth: Reth, address: str, number: str) -> tuple:
    """(account nodes, storage nodes) of a gateway's account and its `legs[number]` slot at the block, in hex without 0x."""
    slot = "0x" + keccak256(int(number, 16).to_bytes(32, "big") + bytes(32)).hex()   # Solidity's key for a mapping at slot 0
    proof = reth.call("eth_getProof", ["0x" + address, [slot], number])
    return [x[2:] for x in proof["accountProof"]], [x[2:] for x in proof["storageProof"][0]["proof"]]


def gateway_proofs(reth: Reth, chain: dict, number: str) -> tuple:
    """(account nodes, storage nodes) of the chain's first gateway at the block."""
    return proofs_of(reth, chain["gatewayAddress"], number)


def extra_gateway_blocks(reth: Reth, chain: dict, number: str, legs: dict) -> list:
    """Advance's `extraGateways`: one entry for each registered gateway, each with its proofs at the block and the legs it recorded in it (`legs`
    maps an address to them). A chain with no registered gateway gets an empty list, which `prepare_submit` leaves out of the argument (a package before 0.5.0 has no such field)."""
    blocks = []
    for address in registered_gateways(chain):
        account_nodes, storage_nodes = proofs_of(reth, address, number)
        blocks.append({"address": address, "accountNodes": account_nodes, "storageNodes": storage_nodes, "legs": legs.get(address, [])})
    return blocks


class NoCantonSide(Exception):
    """A leg that has no Canton side now; the message says why."""


class Unreadable(NoCantonSide):
    """A leg that cannot be judged because a read for it failed (a Canton read that failed or timed out, a service that is down or backing off): the builder
    could not find out, which is not the same as the leg having no Canton side. A block leaves the leg out for it; the leg check does not refuse a send for it."""


class ListUnreadable(Unreadable):
    """A list of contracts that could not be read whole: no leg that needs it is matched on a part of it, or on another kind of contract instead."""


LEG_WAITS = "its leg waits until the blocks before it are final"   # the reason of a leg that has its Canton side but the block is built on a block in flight


def waiting_legs(left_out: list) -> bool:
    """Whether a block left a leg out because it waits for the blocks in flight."""
    return any(x["reason"] == LEG_WAITS for x in left_out)


# ---- the pause and the withdrawal quota of the chain contract (Daml 0.3.0) -----------------------------------------------------
# While the legs are paused, or when a block's withdrawals would take an instrument over the quota, Canton refuses the Advance of a block
# that carries a leg. The builder reads both from the chain contract it cuts the block on and leaves those legs out, so such a block is never
# proven. A chain contract of an earlier version has none of the fields, and nothing here applies to it.
PROOF_MARGIN = timedelta(seconds=60)   # just before the Advance is sent: a block whose earliest deposit expires within this is dropped and built again
SETTLE_MARGIN = timedelta(minutes=5)   # a deposit leg is left out unless its allocation outlives the block by this much: proving and committing take time after the check, well under this
LEDGER_MARGIN = timedelta(seconds=5)   # the builder's clock is not Canton's: a pause is treated as in force a few seconds past its end, a tally as counted a few seconds longer
# What the chain contract's own Daml says when it refuses a block for them (Chain.daml), in whole sentences. A text that merely contains some of these
# words does not match. A choice that runs inside Advance and writes the same sentence cannot be told apart by its words: a refusal of the same legs
# a second time is held against them as any refusal is (see Producer.refusal).
PAUSE_REFUSAL = re.compile(r"the legs are paused until [^\\\"]{0,64}: a block that carries a leg is refused")
QUOTA_REFUSAL = re.compile(r"the block's withdrawals of the instrument .{1,300}? are over the withdrawal quota: [0-9.]+ more would make [0-9.]+ "
                           r"in the last [0-9]+ s, and the quota is [0-9.]+")
# Daml's refusal of a block that lacks the entry of a registered gateway (checkRegisteredGateways, Chain.daml). The builder reads the registry with the chain
# contract; a Gateway entry accepted between that read and the submit is a race, never a transaction's fault. The block carries an entry for every gateway the
# builder read: a refusal that names one of those is not that race (Daml cannot say "no entry" for it), so its words are no proof and it is handled as any refusal.
GATEWAY_REFUSAL = re.compile(r"the block carries no entry for the registered gateway ([0-9a-f]{40})")


def no_fault_refusal(result: dict) -> str | None:
    """Why Canton's refusal of a block says nothing against its transactions, or None. Four refusals: the legs are paused, a withdrawal quota is over
    (only for a block that carried a leg, in the words of the chain contract), the chain contract the Advance names is gone (a change of
    the chain contract, such as a pause, came between the builder's read and the submit), or the block lacks the entry of a gateway registered since the read."""
    text = result.get("reason") or ""
    if result.get("legTransactions") and (PAUSE_REFUSAL.search(text) or QUOTA_REFUSAL.search(text)):
        return "limit"
    cid = result.get("chainContract")
    if cid and "CONTRACT_NOT_FOUND" in text and cid in text:
        return "changed"
    named = GATEWAY_REFUSAL.search(text)
    if named:   # a race only when the block did not carry that entry AND the registry as Canton holds it now has it: any other address is a forged sentence
        norm = lambda key: {str(a).lower().removeprefix("0x") for a in result.get(key, [])}
        if named.group(1) not in norm("carriedGateways") and named.group(1) in norm("registeredGateways"):
            return "changed"
    return None


def gateway_evidence(cfg: "Config", sub: "Submission") -> dict:
    """What tells the registry race from a forged refusal sentence: the gateways the block carried, and the Gateway entries of the registry as Canton holds
    it now (one chain read). The registry has no removal, so a real race names an entry that is there now. A read that fails leaves the list empty: an ordinary refusal."""
    try:
        registered = registered_gateways(Ledger(cfg).head())
    except Exception:
        registered = []
    return {"carriedGateways": [sub.built.chain["gatewayAddress"], *(g["address"] for g in sub.built.extra_gateways)], "registeredGateways": registered}


class Said(str):
    """A reason for leaving a transaction out that is already a whole sentence."""


class Unread(Said):
    """A reason that says the builder could not find out (a Canton read that failed or timed out, a service that is down or backing off, a hosting lookup
    that got no answer), not that the leg has no Canton side. A block leaves the leg out for it, as for any reason; the leg check, which refuses a send
    only on a fact, never refuses on this one."""


class HeldReason(Said):
    """Why a held deposit's leg is left out for its transfer: `kind` is "gone" (the transfer is not active, or not visible to the builder) or "ending" (it ends inside the
    margin). The instruction and its sender ride along, so that the second look before the Advance can hold the sender for a take-back or an end."""
    kind = instruction = sender = None


def held_reason(text: str, kind: str, held: dict) -> HeldReason:
    reason = HeldReason(text)
    reason.kind, reason.instruction, reason.sender = kind, held["instruction"], held["sender"]
    return reason


@dataclass(frozen=True)
class HeldInfo:
    """A held-deposit leg of a block: the transfer it accepts, its sender, the instrument (admin and id) and the transfer's end; `tx` the transaction that recorded it."""
    instruction: str
    held: str
    sender: str
    admin: str
    instrument: str
    end: datetime
    tx: str = ""


def stamp(t: datetime) -> str:
    return t.astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def ledger_time(text, what: str) -> datetime:
    try:
        return datetime.fromisoformat(text)
    except (TypeError, ValueError) as e:
        raise BuilderError(f"the chain record's {what} is not a time: {text!r}") from e


def pause_in_force(chain: dict, now: datetime) -> datetime | None:
    """The end of the pause that keeps the legs out of a block now, or None."""
    if not chain.get("pausedUntil"):
        return None
    until = ledger_time(chain["pausedUntil"], "pausedUntil")
    return until if now < until + LEDGER_MARGIN else None


def instrument_name(token: dict) -> str:
    return f"{token['instrumentId']['admin']}/{token['instrumentId']['id']}"


def quota_state(chain: dict, now: datetime) -> tuple | None:
    """(limit, live) of the chain contract's withdrawal quota, or None when it has none. A quota needs the window too. `live` is, per instrument,
    the withdrawals that still count: the chain's `withdrawn` entries not yet past `countedUntil`, as [(counted until, base units)]."""
    if chain.get("withdrawalQuota") is None or chain.get("quotaWindow") is None:
        return None
    limit = base_units(chain["withdrawalQuota"])
    if limit is None:
        raise BuilderError(f"the chain record's withdrawalQuota is not an amount: {chain['withdrawalQuota']!r}")
    live: dict = {}
    for t in chain.get("withdrawn") or []:
        amount = base_units(t.get("tallyAmount"))
        if amount is None:
            raise BuilderError(f"the chain record's withdrawn amount is not an amount: {t.get('tallyAmount')!r}")
        until = ledger_time(t.get("countedUntil"), "countedUntil")
        if until + LEDGER_MARGIN > now:
            live.setdefault(t.get("tallyToken"), []).append((until, amount))
    return limit, live


def quota_problem(state: tuple, name: str, amount: int) -> Said | None:
    """Why `amount` base units of the instrument `name` would be refused for the quota, or None. `amount` is the withdrawal's own, and in the second
    pass of match_legs it is added to what the block's earlier legs of the instrument count, so each is held to the quota less what is counted."""
    limit, live = state
    counted = sorted(live.get(name, []))
    over = sum(a for _, a in counted) + amount - limit   # what must stop counting before it fits
    if over <= 0:
        return None
    if amount > limit:
        return Said(f"the withdrawal is over the whole withdrawal quota of {name}")
    for until, spent in counted:
        over -= spent
        if over <= 0:
            return Said(f"the withdrawal quota of {name} is used up until {stamp(until + LEDGER_MARGIN)}")
    return Said(f"the withdrawal is over the whole withdrawal quota of {name}")   # unreachable: the tallies alone are within the quota


def allocation_problem(spec: dict | None, operator: str, now: datetime, sender: str, receiver: str, sender_is: str, receiver_is: str,
                       executor_is: str = "the chain's operator", margin: timedelta = timedelta(0)) -> str | None:
    """Why an allocation cannot settle in this block, or None. The deadline is judged by the builder's clock. `operator` is the executor
    the allocation must name (for a venue's trade, the venue). With a `margin`, an allocation that expires within it of `now` is refused too."""
    if spec is None:
        return "the participant shows no view of its allocation"
    try:
        settle_before = datetime.fromisoformat(spec["settlement"]["settleBefore"])
        if settle_before.tzinfo is None:
            raise ValueError("no time zone")
    except (KeyError, TypeError, ValueError):
        return "its allocation's settle-before time cannot be read"
    if now >= settle_before:
        return f"its allocation's settle-before time ({spec['settlement']['settleBefore']}) has passed"
    if now + margin >= settle_before:
        return f"its allocation's settle-before time ({spec['settlement']['settleBefore']}) is less than {margin.total_seconds():g} s away, too near for the block to be proven and committed first"
    if spec["settlement"].get("executor") != operator:
        return f"its allocation's executor is not {executor_is}"
    leg = spec.get("transferLeg") or {}
    if leg.get("sender") != sender:
        return f"its allocation's sender is not {sender_is}"
    if leg.get("receiver") != receiver:
        return f"its allocation's receiver is not {receiver_is}"
    return None


def names_chain(contract: dict, chain: dict, *roles: str) -> bool:
    """Whether a contract names this chain's id, operator and confirmer, and the chain's party for each of `roles` besides. Daml checks the
    same before it settles a leg: the builder is a controller of Advance, so a contract that names it in one of those roles would otherwise pass."""
    return int(contract["chainId"]) == int(chain["chainId"]) and all(contract[r] == chain[r] for r in ("operator", "confirmer", *roles))


# ---- who must confirm a leg (Canton's confirmation of a block) ------------------------------------------------------------------
# One block is one Canton transaction, so the participant of every party whose contract a leg uses (the depositor who signed a request, the receiver who
# signed a withdrawal acceptance, the two parties of payment terms, ...) must confirm the block. A participant that does not answer holds the block up
# until Canton's confirmation timeout, and the same leg is in the next block too. Two things keep one outside party from doing that over and over:
# the leg is taken only for a party that is hosted on a participant the operator lists (`Hosting`), and a block whose Advance failed on a confirmation
# timeout holds the parties of its legs back for a while, one at a time when there are several (`PartyBlame`).
HOSTING_TIMEOUT = 10        # seconds one hosting lookup may take
HOSTING_TTL = 300           # seconds an answer of a lookup is kept
HOSTING_FAILED_TTL = 30     # seconds a lookup that could not be made is kept: a slow participant is not asked again for every leg
HOSTING_CACHE = 10000       # the most parties remembered
HOSTING_PERMISSIONS = ("PARTICIPANT_PERMISSION_SUBMISSION", "PARTICIPANT_PERMISSION_CONFIRMATION")   # the rights with which a participant confirms for a party; observation does not
HOSTING_PROBE_PARTY = "hosting-probe::1220" + "0" * 64   # a well-formed party id that nobody holds: the start's one lookup that is none of the builder's own
BLAME_CAP = 86400.0         # the longest a party is held back for one conviction, whatever the number of them
# What a failed completion says when the mediator did not get the confirmations in time: Canton's own codes MEDIATOR_SAYS_TX_TIMED_OUT and LOCAL_VERDICT_TIMEOUT,
# and nothing else. Other timeouts are not one: a command that was not sequenced in time (NOT_SEQUENCED_TIMEOUT) is the synchronizer's, the JSON API's own
# answer that it took too long (REQUEST_TIME_OUT, HTTP 408) and a proxy's "504 Gateway Time-out" page say nothing about the confirmations. The command's
# completion does, and a text from the HTTP answer counts only when the answer is a definite rejection.
CONFIRMATION_TIMEOUT = re.compile(r"\b(?:MEDIATOR_SAYS_TX_TIMED_OUT|LOCAL_VERDICT_TIMEOUT)\b")


# What a refusal says when the confirmation phase ran and a participant answered "no": Canton's own LOCAL_VERDICT_ codes (not the timeout). A refusal without
# one (CONTRACT_NOT_FOUND from the submitting participant's own reading, say) came before any confirmation was asked for and says nothing of them.
CONFIRMATION_REFUSAL = re.compile(r"\bLOCAL_VERDICT_(?!TIMEOUT\b)[A-Z_]+\b")


def confirmation_refusal(text) -> bool:
    """Whether the words of a refused command say that the confirmation phase ran and the confirmations came (as refusals)."""
    return bool(CONFIRMATION_REFUSAL.search(str(text or "")))


def confirmation_timeout(text) -> bool:
    """Whether the words of a failed command say that the confirmations did not come in time."""
    return bool(CONFIRMATION_TIMEOUT.search(str(text or "")))


MEDIATOR_TIMEOUT, LOCAL_TIMEOUT = "MEDIATOR_SAYS_TX_TIMED_OUT", "LOCAL_VERDICT_TIMEOUT"


def timeout_code(text) -> str | None:
    """Which of Canton's two confirmation timeouts the words of a failed command carry (the mediator's when both), None when neither."""
    found = {m.group(0) for m in CONFIRMATION_TIMEOUT.finditer(str(text or ""))}
    return MEDIATOR_TIMEOUT if MEDIATOR_TIMEOUT in found else LOCAL_TIMEOUT if found else None


PARTICIPANT_KEYS = ("reported_by_participant_id", "confirming_parties")


def reported_in(metadata) -> bool:
    """Whether a participant wrote the error that this metadata belongs to. On Canton 3.7.2 a confirming participant that rejects chooses the status of its rejection
    itself (`LocalVerdict.reason`), and the submitter's completion carries it with the keys `reported_by_participant_id` and `confirming_parties` added; the mediator's
    own timeout has neither (read on a local network). So these words may be a participant's, whatever code they carry, and they name nobody to blame."""
    return isinstance(metadata, dict) and any(key in metadata for key in PARTICIPANT_KEYS)


def unresponsive_in(metadata) -> list | None:
    """The parties the mediator's timeout names, from the metadata of its error: `unresponsiveParties` holds their ids, joined by commas (Canton 3.7.2, read
    on a local network with one participant that stopped answering, for one party and for two). None when the metadata names none, and when a participant
    wrote it (`reported_in`)."""
    value = metadata.get("unresponsiveParties") if isinstance(metadata, dict) and not reported_in(metadata) else None
    if not isinstance(value, str):
        return None
    return [p for p in (x.strip() for x in value.split(",")) if p] or None


def details_of(status) -> list:
    """The detail entries of a failed completion's status that are objects."""
    return [d for d in (status.get("details") if isinstance(status, dict) else None) or [] if isinstance(d, dict)]


def is_canton_category(value) -> bool:
    """Whether Canton reads this metadata value as an error category: a string that Java's `Integer.parseInt` takes (`StringOps.toInt`, Canton 3.7.2): an optional sign
    and decimal digits of the Basic Multilingual Plane only (Java reads UTF-16 code units, so a digit above U+FFFF, such as U+1D7D0, is refused), no space, no
    underscore, nothing after the digits, and a value within 32 bits. Python's `int()` takes more (' 2', '2\\n', '1_2', any size, digits above U+FFFF)."""
    if not isinstance(value, str) or not re.fullmatch(r"[+-]?\d+", value) or any(ord(ch) > 0xFFFF for ch in value):
        return False
    try:
        return -2**31 <= int(value) < 2**31
    except ValueError:   # more digits than Python converts
        return False


def decodes_as_canton_error(status) -> bool:
    """Whether Canton would decode this status as an error of its own (`DecodedCantonError.tryDeserializeStatus`, Canton 3.7.2): exactly one ErrorInfo detail with
    an integer `category` in its metadata, and at most one RequestInfo and one RetryInfo. Only a status that decodes gets the participant's keys (`reported_in`) when a
    participant wrote it, and every error Canton makes itself decodes, so a status that names parties and does not decode is a forgery."""
    kinds = [str(d.get("typeUrl") or "").rsplit(".", 1)[-1] for d in details_of(status)]
    if kinds.count("ErrorInfo") != 1 or kinds.count("RequestInfo") > 1 or kinds.count("RetryInfo") > 1:
        return False
    info = next(d for d, kind in zip(details_of(status), kinds) if kind == "ErrorInfo").get("valueDecoded")
    metadata = info.get("metadata") if isinstance(info, dict) else None
    return is_canton_category(metadata.get("category") if isinstance(metadata, dict) else None)


def unresponsive_of_status(status) -> list | None:
    """The parties named by a failed completion's status: the ErrorInfo detail of MEDIATOR_SAYS_TX_TIMED_OUT, whose metadata has them. Only that structured
    detail counts, never the words of the message (a contract's own error text can say anything), and only when the status decodes as one of Canton's
    (`decodes_as_canton_error`): a participant's status that Canton passes through unchanged because it cannot decode it has no keys to show who wrote it."""
    if not decodes_as_canton_error(status):
        return None
    for detail in details_of(status):
        info = detail.get("valueDecoded")
        if isinstance(info, dict) and info.get("reason") == MEDIATOR_TIMEOUT:
            return unresponsive_in(info.get("metadata"))
    return None


def reported_in_status(status) -> bool:
    """Whether a participant wrote a failed completion's status: an ErrorInfo detail of it has the keys of `reported_in`, or it does not decode as one of Canton's
    (see `decodes_as_canton_error`) and either names unresponsive parties or says in its words that a confirmation timed out (every timeout Canton writes itself decodes)."""
    infos = [d["valueDecoded"].get("metadata") for d in details_of(status) if isinstance(d.get("valueDecoded"), dict)]
    if any(reported_in(m) for m in infos):
        return True
    words = status.get("message") if isinstance(status, dict) else None
    return not decodes_as_canton_error(status) and (any(isinstance(m, dict) and "unresponsiveParties" in m for m in infos) or confirmation_timeout(words))


def reported_in_body(text) -> bool:
    """Whether a participant wrote a definite rejection (the JSON API's error body): its `context` has the keys of `reported_in`, or its `code` is not the bare id of
    one of Canton's two confirmation timeouts. When the JSON API cannot decode the status (`DecodedCantonError.fromStatusRuntimeException`, Canton 3.7.2), it
    falls back to `JsCantonError.fromUnstructuredError`: the `code` is the whole description of the status, and the `context` is empty. Canton never words its own
    timeout that way, so such a body is a participant's."""
    try:
        body = json.loads(text)
    except (TypeError, ValueError):
        return False
    return isinstance(body, dict) and (reported_in(body.get("context")) or body.get("code") not in (MEDIATOR_TIMEOUT, LOCAL_TIMEOUT))


def unresponsive_of_body(text) -> list | None:
    """The parties named by a definite rejection of a command (the JSON API's error body): its `context` has them when its `code` is the mediator's timeout."""
    try:
        body = json.loads(text)
    except (TypeError, ValueError):
        return None
    return unresponsive_in(body.get("context")) if isinstance(body, dict) and body.get("code") == MEDIATOR_TIMEOUT else None


class Hosting:
    """Whether a party is hosted, with the right to confirm, on one of the participants the operator lists. Asked of the builder's own participant for each
    listed participant (`GET /v2/state/connected-synchronizers?party=&participantId=`: the permission that participant holds for the party on each
    synchronizer). A party hosted on a listed participant and on another participant too counts as hosted: only the first can be asked about; with a
    confirmation threshold above 1 on the party, the other participant must confirm as well, which this cannot see. The second defence, `PartyBlame`, covers it.
    Answers are kept for HOSTING_TTL seconds (a lookup that failed for HOSTING_FAILED_TTL)."""

    def __init__(self, cfg: "Config", participants, clock=time.monotonic):
        self.cfg, self.participants, self.clock = cfg, tuple(participants), clock
        self.cache: dict = {}   # party -> (valid until, state, reason)

    def headers(self) -> dict:
        """The bearer header of a lookup: the hosting token file when there is one (read for each lookup), else the ledger's token."""
        if not self.cfg.hosting_auth_file:
            return Ledger(self.cfg).auth
        bearer = Path(self.cfg.hosting_auth_file).read_text().strip()
        return {"authorization": "Bearer " + bearer} if bearer else {}

    def get(self, path: str):
        request = urllib.request.Request(self.cfg.ledger_url + path, headers=self.headers())
        with urllib.request.urlopen(request, timeout=HOSTING_TIMEOUT) as r:
            return json.load(r)

    def probe(self) -> None:
        """Asks once, at start, about a party that is none of the builder's own, to learn whether the lookup's token may ask at all. The lookup of a party that the
        token does not act or read as needs the right to read as any party (or participant admin or identity-provider admin): without it the participant answers 401
        or 403 for every outside party, and every leg of one would be left out with "cannot be read". That is a setting to fix, so it stops the start with the
        words that say which right. A --hosting-token-file that cannot be read or is empty stops it too. Any other answer (an unknown party, an unreachable participant) says nothing about the right and is left to the lookups."""
        if self.cfg.hosting_auth_file:   # read here, outside the try below: a file that is missing, unreadable or empty is a setting to fix, not a participant that did not answer
            try:
                token = Path(self.cfg.hosting_auth_file).read_text().strip()
            except (OSError, UnicodeError) as e:
                raise BuilderError(f"--hosting-token-file cannot be read: {bounded_text(e)}") from None
            if not token:
                raise BuilderError("--hosting-token-file is empty")
        query = urllib.parse.urlencode({"party": HOSTING_PROBE_PARTY, "participantId": self.participants[0]})
        try:
            self.get("/v2/state/connected-synchronizers?" + query)
        except urllib.error.HTTPError as e:
            e.close()
            if e.code in (401, 403):
                raise BuilderError(f"--hosted-on is set, but {self.needs(e.code)}") from None
        except (OSError, ValueError, http.client.HTTPException, UnicodeError):
            pass

    @staticmethod
    def needs(code: int) -> str:
        """What a refused lookup says the token lacks."""
        return (f"the participant answered HTTP {code} to the lookup of where a party is hosted. The lookup of a party the token does not act or read as needs the right to "
                f"read as any party (CanReadAsAnyParty), or participant admin or identity-provider admin, on the ledger user of the token; give that right to the user, or "
                f"pass the token of a user that has it with --hosting-token-file")

    def ask(self, party: str) -> tuple:
        """(state, reason): "hosted", "foreign" (asked, and not hosted on a listed participant) or "unknown" (could not be asked)."""
        listed = ", ".join(self.participants)
        try:
            for participant in self.participants:
                query = urllib.parse.urlencode({"party": party, "participantId": participant})
                answer = self.get("/v2/state/connected-synchronizers?" + query)
                found = answer.get("connectedSynchronizers") if isinstance(answer, dict) else None
                if not isinstance(found, list):
                    raise ValueError("the participant's answer is not a list of synchronizers")
                if any(isinstance(c, dict) and c.get("permission") in HOSTING_PERMISSIONS for c in found):
                    return "hosted", None
            # Not hosted on any listed participant. A participant connected to no synchronizer answers an empty list for every party: that says nothing.
            everywhere = self.get("/v2/state/connected-synchronizers")
            if not isinstance(everywhere, dict) or not everywhere.get("connectedSynchronizers"):
                raise ValueError("the participant is connected to no synchronizer")
        except urllib.error.HTTPError as e:
            e.close()
            more = f": {self.needs(e.code)}" if e.code in (401, 403) else ""
            return "unknown", f"where the party {party} is hosted cannot be read: the participant answered HTTP {e.code}{more}"
        except (OSError, ValueError, http.client.HTTPException) as e:
            return "unknown", f"where the party {party} is hosted cannot be read: {bounded_text(e)}"
        return "foreign", (f"the party {party} is not hosted with the right to confirm on a participant this builder's operator lists ({listed}), so that its confirmation "
                           f"of a block cannot be relied on")

    def check(self, party: str, fresh: bool = False) -> tuple:
        now = self.clock()
        hit = self.cache.get(party)
        if hit is not None and hit[0] > now and not fresh:
            return hit[1], hit[2]
        state, reason = self.ask(party)
        if len(self.cache) >= HOSTING_CACHE:
            self.cache.clear()
        self.cache[party] = (now + (HOSTING_FAILED_TTL if state == "unknown" else HOSTING_TTL), state, reason)
        return state, reason

    def problem(self, party: str) -> "Said | None":
        """Why a leg of this party is not taken, or None when the party is hosted on a participant the operator lists."""
        state, reason = self.check(party)
        if state == "hosted":
            return None
        return Unread(reason) if state == "unknown" else Said(reason)


def _locked(method):
    """A method of an object with a `lock`: runs holding it."""
    @functools.wraps(method)
    def run(self, *args, **kw):
        with self.lock:
            return method(self, *args, **kw)
    return run


class Waiting(Said):
    """A reason that passes by itself (a party held back for a while): a leg that has it is left out of the block, and is not refused when it is sent."""


class PartyBlame:
    """The parties held back after a block failed on a confirmation timeout. When the mediator's timeout names the parties that did not confirm and all of
    them have a leg in the block, they are held (`named`); when it names one that has none (the chain's own, an admin), nobody is. When it names nobody, as follows: a leg's party that is not on the operator's participants is held at once
    (`Hosting`, asked again without its cache). Otherwise the parties of the block's legs are tried a few at a time: half of them are kept out of the
    next blocks, and the half that is let in is cleared by a block that carries one of its parties and is answered, or narrowed again by another timeout,
    until one party is left, which is held back (`convict`). Each conviction of a party holds it twice as long as the one before, from `cooldown` up to a day,
    so that one party can never stop the chain for more than the one block that finds it, and then for less and less often. Nothing is remembered from
    one run to the next."""

    def __init__(self, cooldown: float = 600.0, clock=time.time):
        self.cooldown, self.clock = cooldown, clock
        self.lock = threading.RLock()   # the leg check (a thread of its own) reads it while the loop changes it
        self.until: dict = {}      # party -> when its hold ends (convicted)
        self.strikes: dict = {}    # party -> how many times it was convicted
        self.suspects: set = set() # the parties of the block that timed out, one of which is to blame
        self.live: set = set()     # of them, the ones the blocks may carry meanwhile: the others wait
        self.trial_ends = 0.0      # a trial that finds nothing (the parties have no legs waiting) ends by itself
        self.silent = 0            # the timeouts in a row that held nobody back and put nobody on trial (`no_blame`)
        self.instruments: dict = {}   # (admin, instrument id) -> when its hold ends: the held-deposit legs of an instrument whose admin's participant timed out, or whose accepts were refused
        self.refused: dict = {}       # (admin, instrument id) -> {sender: when the sender's accept was refused}

    def expire(self, now: float) -> None:
        for party in [p for p, t in self.until.items() if t <= now]:
            del self.until[party]
        for key in [k for k, t in self.instruments.items() if t <= now]:
            del self.instruments[key]
        for key in list(self.refused):
            self.refused[key] = {s: t for s, t in self.refused[key].items() if t + self.cooldown > now}
            if not self.refused[key]:
                del self.refused[key]
        if self.suspects and now >= self.trial_ends:
            self.suspects, self.live = set(), set()

    @_locked
    def hold_reason(self, party: str) -> "Waiting | None":
        now = self.clock()
        self.expire(now)
        if party in self.until:
            return Waiting(f"the party {party} is held back until {stamp(datetime.fromtimestamp(self.until[party], timezone.utc))}: a block that carried its leg did not get "
                           f"Canton's confirmations in time")
        if party in self.suspects and party not in self.live:
            return Waiting(f"the party {party} waits: a block that carried its leg and others' did not get Canton's confirmations in time, and the parties are tried a few at a time")
        return None

    @_locked
    def instrument_reason(self, admin: str, instrument: str) -> "Waiting | None":
        now = self.clock()
        self.expire(now)
        if (admin, instrument) in self.instruments:
            return Waiting(f"the instrument {instrument} of {admin} is held back until {stamp(datetime.fromtimestamp(self.instruments[(admin, instrument)], timezone.utc))}: "
                           f"a block that carried a deposit of it did not get its admin's confirmations in time, or its accepts were refused")
        return None

    @_locked
    def hold_instrument(self, key: tuple) -> bool:
        """Holds an instrument for the cool-down, the same each time (it does not double: every send of the coin is turned down meanwhile, and repeated timeouts of an
        admin are for a person to look at). Returns whether it was newly held; one that is held is left as it is."""
        now = self.clock()
        self.expire(now)
        if key in self.instruments:
            return False
        self.instruments[key] = now + self.cooldown
        return True

    @_locked
    def accept_refused(self, key: tuple, sender: str) -> bool:
        """The registry refused the accept of this sender's transfer of the instrument. Two different senders' refusals within one cool-down hold the
        instrument (returns True when it is newly held); one sender's, however often, does not."""
        now = self.clock()
        self.expire(now)
        self.refused.setdefault(key, {})[sender] = now
        return len(self.refused[key]) >= 2 and self.hold_instrument(key)

    @_locked
    def held_instruments(self) -> dict:
        """The instruments held back now, for the status: "<admin>/<id>" -> {"until"}, the form of the held parties."""
        self.expire(self.clock())
        return {f"{a}/{i}": {"until": iso(t)} for (a, i), t in sorted(self.instruments.items())}

    @_locked
    def held(self) -> dict:
        """The parties held back now, for the status: party -> {"until", "strikes"} (a party that waits for a trial has no end time)."""
        now = self.clock()
        self.expire(now)
        return {**{p: {"waiting": True} for p in sorted(self.suspects - self.live)},
                **{p: {"until": iso(t), "strikes": self.strikes.get(p, 1)} for p, t in sorted(self.until.items())}}

    def convict(self, party: str, now: float) -> float:
        self.silent = 0
        self.strikes[party] = self.strikes.get(party, 0) + 1
        hold = min(self.cooldown * 2 ** (self.strikes[party] - 1), max(self.cooldown, BLAME_CAP))
        self.until[party] = now + hold
        return hold

    def end_trial(self) -> None:
        self.suspects, self.live = set(), set()

    def narrow(self, suspects: set, now: float) -> None:
        order = sorted(suspects)
        self.suspects, self.live = set(order), set(order[:(len(order) + 1) // 2])
        self.trial_ends = now + max(self.cooldown, 60.0)

    @_locked
    def no_blame(self, limit: int) -> bool:
        """A timeout that holds nobody back and puts nobody on trial: True, and it counts, while fewer than `limit` such timeouts came in a row (a party held back
        or a block answered by Canton ends the row). False after that: the parties of the block are tried instead."""
        if self.silent >= limit:
            return False
        self.silent += 1
        return True

    @_locked
    def named(self, carried: set, unresponsive) -> list:
        """The mediator named the parties that did not confirm a block that carried the legs of `carried`. Returns the parties held back for it: the ones of
        `carried` that it names, when it names no other. A party it names that has no leg in the block is the chain's own (the operator's and the gateway's, so
        the participant that confirms for them), an instrument's admin or another outside participant's: the mediator names every confirmer that is still
        missing, so the users hosted on a silent participant of the operator's are named with the chain's own parties, and none of the block's users is held
        for it (a user that was the cause is found by the next timeouts, `no_blame` and then the trial)."""
        now = self.clock()
        self.expire(now)
        named = set(unresponsive)
        if not named <= set(carried):
            return []
        gone = sorted(p for p in carried if p in named and p not in self.until)
        for party in gone:
            self.convict(party, now)
        if gone:
            self.end_trial()
        return gone

    @_locked
    def timed_out(self, carried: set, hosting: "Hosting | None" = None) -> list:
        """A block that carried the legs of these parties failed on a confirmation timeout. Returns the parties held back for it, [] when a trial goes on."""
        now = self.clock()
        self.expire(now)
        carried = {p for p in carried if p not in self.until}
        if hosting is not None:
            gone = [p for p in sorted(carried) if hosting.check(p, fresh=True)[0] == "foreign"]
            if gone:
                for party in gone:
                    self.convict(party, now)
                self.end_trial()
                return gone
        suspects = carried & self.live if self.live else set(carried)
        if not suspects and self.live:   # the block held none of the parties on trial, and failed all the same: the trial says nothing
            self.end_trial()
            suspects = set(carried)
        if not suspects:
            return []
        if len(suspects) == 1:
            (party,) = suspects
            self.convict(party, now)
            self.end_trial()
            return [party]
        self.narrow(suspects, now)
        return []

    @_locked
    def hold(self, parties) -> list:
        """Canton refused a block because a contract of these parties' legs was gone (archived by its signers, who are these parties): they are held back, as after a convicted
        timeout, and the transactions of the block are not blamed. Returns the parties newly held."""
        self.expire(self.clock())
        gone = sorted(p for p in parties if p not in self.until)
        for party in gone:
            self.convict(party, self.clock())
        return gone

    @_locked
    def answered(self, carried: set) -> None:
        """A block that carried these parties' legs was answered by Canton (committed, or refused for another reason: the confirmations came): the parties of
        it that were on trial are cleared, and the rest are narrowed again."""
        self.silent = 0
        if not self.live:
            return
        tried = set(carried) & self.live
        if not tried:
            return
        rest = self.suspects - tried
        if not rest:
            self.end_trial()
        else:
            self.narrow(rest, self.clock())


# ---- an instrument whose holdings run out (Canton Coin) --------------------------------------------------------------------------------
# Canton archives a holding once its built-up holding fee reaches its amount, and custody then falls below the wrapped supply. For the instruments named
# with --expiring-instrument: a deposit must have `custody_floor_days` of holding life (the floor), a withdrawal leaves custody at zero or at least the
# floor and takes its inputs nearest expiry first, and after every committed Canton Coin withdrawal custody is checked (README.md, "Expiring instruments").
CUSTODY_CHECK_FILE = "custody-check.json"   # in the work folder: a Canton Coin withdrawal's check, from before its Advance goes out until the check has run
CUSTODY_STOP_FILE = "custody-stop.json"     # in the work folder: while it exists, Canton Coin withdrawals are left out (`builder.py custody-clear` removes it)
CUSTODY_ROWS_SECONDS = 600                  # how often the status file's custody rows are read again
CUSTODY_RETRY_SECONDS = 60                  # how long a kept custody check that could not be settled waits before the loop tries it again
CUSTODY_STOPPED = "Canton Coin withdrawals are stopped: the bridge's custody check found a difference. Nothing was burnt."
CUSTODY_FEE = "Canton Coin charges a create, transfer or lock fee, which this builder does not price."


def meta_text(view: dict, name: str):
    """A value of a Holding view's meta, by its key or by its key after a prefix and a slash; None when it has none."""
    values = (view.get("meta") or {}).get("values")
    for key, value in (values.items() if isinstance(values, dict) else ()):
        if isinstance(key, str) and isinstance(value, str) and (key == name or key.endswith("/" + name)):
            return value
    return None


def holding_lives(holdings: list, amulets) -> dict:
    """{contract id: (the round it was made in, its holding fee per round)} for each holding: from the view's meta, and for one whose view has neither
    value from the `Splice.Amulet:Amulet` contract (`amulets()` reads those once: {contract id: create arguments}). Unreadable when a holding has neither."""
    found, missing = {}, []
    for h in holdings:
        try:
            found[h["contractId"]] = (whole(meta_text(h, "created-in-round"), "the round"), positive(meta_text(h, "rate-per-round"), "the rate"))
        except (TypeError, ValueError):
            missing.append(h["contractId"])
    if missing:
        read = amulets()
        for cid in missing:
            try:
                amount = read[cid]["amount"]
                found[cid] = (whole(amount["createdAt"]["number"], "the round"), positive(amount["ratePerRound"]["rate"], "the rate"))
            except (LookupError, TypeError, ValueError):
                raise Unreadable("the life of a Canton Coin holding cannot be read") from None
    return found


def expiry_round(base: int, created: int, rate: Fraction) -> int:
    """The round from which Canton may archive a holding of `base` units: the one it was made in plus the rounds its holding fee takes to reach its amount."""
    return created + math.ceil(Fraction(base, UNIT) / rate)


def custody_inputs(held: list, need: int, floor: int, cap: int) -> tuple:
    """The holdings a withdrawal of `need` takes, as (contract ids, None), or (None, why). `held` is [(contract id, amount, expiry round)] of the usable ones.
    The change and what custody keeps must each be zero or at least `floor`; at most `cap` inputs. First the `cap` nearest to expiry (ties: the larger, then the
    lower id) when they cover it. Else the fewest, largest first (more of them until the change is right), and the free slots filled nearest expiry first
    while the change stays zero or at least the floor. `why` is ("left", the amount that would be left), ("many", the most `cap` holdings give), or ("cap", None): the `cap` largest cover it only with a change under the floor."""
    good = lambda x: x == 0 or x >= floor
    total = sum(h[1] for h in held)
    if not good(total - need):
        return None, ("left", total - need)
    near = sorted(held, key=lambda h: (h[2], -h[1], h[0]))
    first = near[:cap]
    got = sum(h[1] for h in first)
    if got >= need and good(got - need):
        return [h[0] for h in first], None
    taken, got = [], 0
    for h in sorted(held, key=lambda h: (-h[1], h[0]))[:cap]:
        taken.append(h)
        got += h[1]
        if got >= need and good(got - need):
            break
    else:
        return None, (("many", got) if got < need else ("cap", None))
    change, chosen = got - need, {h[0] for h in taken}
    for h in near:
        if len(taken) >= cap or not good(change + h[1]):
            break
        if h[0] not in chosen:
            taken.append(h)
            change += h[1]
    return [h[0] for h in taken], None


def custody_reason(why: tuple, total: int, floor: int, cap: int) -> Said:
    kind, amount = why
    if kind == "cap":
        return Said(f"This withdrawal cannot be covered by {cap} Canton Coin holdings without returning a change under the bridge's minimum of {canton_amount(floor)} CC. Try a different amount.")
    if kind == "many":
        return Said(f"Covering this withdrawal takes more than {cap} Canton Coin holdings. The most one withdrawal can take now is {canton_amount(amount)} CC.")
    most = f"Withdraw at most {canton_amount(total - floor)} CC, or exactly" if total > floor else "Withdraw exactly"
    return Said(f"This withdrawal would leave {canton_amount(amount)} CC of Canton Coin in the bridge, under its minimum of {canton_amount(floor)} CC. "
                f"{most} {canton_amount(total)} CC (all that is left).")


class ExpiryRules:
    """The rules of the instruments named with --expiring-instrument, for one block (or one leg check): the settings, and the open rounds through `reader`
    (a ChoiceContexts, which reads them from the instrument's own registry with its token and keeps them for the block)."""

    def __init__(self, cfg: "Config", reader: "ChoiceContexts"):
        self.cfg, self.reader = cfg, reader

    def covers(self, admin: str) -> bool:
        return admin in self.cfg.expiring

    def rounds(self, admin: str) -> Rounds:
        return self.reader.rounds(admin)

    def floor(self, admin: str) -> int:
        return self.rounds(admin).floor(self.cfg.custody_floor_days)

    def cap(self, admin: str) -> int:
        return min(self.cfg.max_transfer_inputs, self.rounds(admin).max_inputs)

    def held_up(self) -> "Said | None":
        """Why a Canton Coin withdrawal waits or is refused whatever it is: a stop, or a custody check that has not run yet."""
        work = Path(self.cfg.work_dir)
        if (work / CUSTODY_STOP_FILE).exists():
            return Said(CUSTODY_STOPPED)
        if (work / CUSTODY_CHECK_FILE).exists():
            return Waiting("the custody check of the last Canton Coin withdrawal has not run yet")
        return None


def deposit_floor_problem(canton: "Canton", admin: str, amount: int) -> "Said | None":
    """Why a deposit request of this amount is not taken: it is under the floor. Unreadable while the round cannot be read."""
    if canton.expiry is None or not canton.expiry.covers(admin):
        return None
    floor = canton.expiry.floor(admin)
    return Said(f"Canton Coin deposits must be at least {canton_amount(floor)} CC.") if amount < floor else None


def expiring_inputs(canton: "Canton", leg: "LegEvent", admin: str, usable: list) -> list:
    """The inputs of a withdrawal of an expiring instrument (`custody_inputs`), or a NoCantonSide that says why there are none. A holding at or past its
    expiry round (at most the newest open round plus one) is never an input: Canton may archive it before the block commits."""
    rules = canton.expiry
    stopped = rules.held_up()
    if stopped is not None:
        raise NoCantonSide(stopped)
    rounds = rules.rounds(admin)
    if rounds.fee:
        raise NoCantonSide(Said(CUSTODY_FEE))
    lives = canton.lives(usable)
    held = [(h["contractId"], base_units(h["amount"]), expiry_round(base_units(h["amount"]), *lives[h["contractId"]])) for h in usable]
    held = [h for h in held if h[2] > rounds.number + 1]
    total, floor, cap = sum(h[1] for h in held), rules.floor(admin), rules.cap(admin)
    if total < leg.amount:
        raise NoCantonSide("the gateway's holdings of the token do not cover the amount")
    inputs, why = custody_inputs(held, leg.amount, floor, cap)
    if why is not None:
        raise NoCantonSide(custody_reason(why, total, floor, cap))
    return inputs


def write_json_file(path: Path, value: dict) -> None:
    """Atomic and on disk, the name too, as save_unresolved writes its record."""
    tmp = path.with_name(path.name + ".tmp")
    path.parent.mkdir(parents=True, exist_ok=True)
    with open(tmp, "w") as f:
        f.write(json.dumps(value))
        f.flush()
        os.fsync(f.fileno())
    os.replace(tmp, path)
    fd = os.open(path.parent, os.O_RDONLY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def custody_plan(canton: "Canton", events: list, legs: list) -> list:
    """What the custody check needs of a block: for each expiring instrument it withdraws, [{"instrument", "withdrawn", "deposits"}] in base units, the
    deposits being the block's DepositLegs and HeldLegs of it (a held leg's accept makes the gateway's holding as a deposit's allocation does). A ClaimLeg, a ReceiptLeg and a PayoutLeg move no holding, and the other legs cannot move these holdings
    (README.md, "Expiring instruments")."""
    rules = canton.expiry
    withdrawn: dict = {}
    deposits: dict = {}
    for event, leg in zip(events, legs) if rules is not None else ():
        if leg.get("tag") not in ("WithdrawalLeg", "DepositLeg", "HeldLeg"):
            continue
        instrument = canton.token(event)["instrumentId"]
        if rules.covers(instrument["admin"]):
            key = (instrument["admin"], instrument["id"])
            into = withdrawn if leg["tag"] == "WithdrawalLeg" else deposits
            into[key] = into.get(key, 0) + event.amount
    return [{"instrument": {"admin": a, "id": i}, "withdrawn": n, "deposits": deposits.get((a, i), 0)} for (a, i), n in withdrawn.items()]


def custody_check_path(cfg: Config) -> Path:
    return Path(cfg.work_dir) / CUSTODY_CHECK_FILE


def custody_stop_path(cfg: Config) -> Path:
    return Path(cfg.work_dir) / CUSTODY_STOP_FILE


def load_custody_check(cfg: Config) -> dict | None:
    """The kept custody check, or None when there is none. One that cannot be read or is not one is a BuilderError, and stays: withdrawals wait."""
    try:
        found = json.loads(custody_check_path(cfg).read_text())
        if isinstance(found.get("commandId"), str) and type(found.get("begin")) is int and isinstance(found.get("gateway"), str) and isinstance(found.get("plan"), list) \
                and type(found.get("submittedAt")) in (int, float):
            return found
    except FileNotFoundError:
        return None
    except (OSError, ValueError, AttributeError) as e:
        raise BuilderError(f"cannot read {custody_check_path(cfg)}: {e}") from e
    raise BuilderError(f"{custody_check_path(cfg)} is not a custody check")


def read_custody_stop(cfg: Config) -> dict | None:
    """The stop that keeps Canton Coin withdrawals out, or None. A stop file that cannot be read is a stop all the same."""
    path = custody_stop_path(cfg)
    if not path.exists():
        return None
    try:
        found = json.loads(path.read_text())
        return found if isinstance(found, dict) else {"reason": "the stop file is not an object"}
    except (OSError, ValueError):
        return {"reason": "the stop file cannot be read"}


def custody_sum(holdings: list, gateway: str, instrument: dict) -> int:
    """The gateway's custody of the instrument: the sum of its holdings' amounts (the Holding view's amount, as the explorer and the watch measure it)."""
    total = 0
    for h in holdings:
        if h["owner"] == gateway and h["instrumentId"] == instrument:
            units = base_units(h["amount"])
            if units is None:
                raise ValueError("a holding's amount is not an amount")
            total += units
    return total


def stop_custody(cfg: Config, rec: dict, update_id, reason: str, plan: dict | None = None, before: int | None = None, after: int | None = None) -> str:
    """Writes the stop file (atomically), then ends the check's record: Canton Coin withdrawals are left out until the operator clears the stop."""
    amount = lambda n: None if n is None else canton_amount(n)
    stop = {"reason": reason, "block": rec.get("number"), "updateId": update_id, "commandId": rec["commandId"],
            "instrument": plan and plan["instrument"], "withdrawn": amount(plan and plan["withdrawn"]), "deposits": amount(plan and plan["deposits"]),
            "custodyBefore": amount(before), "custodyAfter": amount(after), "at": iso(time.time())}
    write_json_file(custody_stop_path(cfg), stop)
    custody_check_path(cfg).unlink(missing_ok=True)
    print(f"custody check: {json.dumps(stop)}", file=sys.stderr, flush=True)
    return "stopped"


def run_custody_check(cfg: Config, rec: dict, offset: int, update_id=None, clear: bool = True) -> str:
    """The check of a committed Advance, at its completion `offset`: for each expiring instrument it withdrew, the gateway's custody read at the offset before
    it and at it must differ by exactly what the block took out less what its deposits put in. "ok", or "stopped" (a difference, or a read the participant
    refused: it fails closed), or "pending" (a read that failed in a way that may clear by itself: the record stays, and Canton Coin withdrawals wait).
    With clear=False an "ok" leaves the folder's custody-check.json alone (a check of another writer, which is not this record)."""
    ledger = Ledger(cfg)
    try:
        for plan in rec["plan"]:
            before = custody_sum(ledger.active_holdings(offset - 1), rec["gateway"], plan["instrument"])
            after = custody_sum(ledger.active_holdings(offset), rec["gateway"], plan["instrument"])
            if after != before - plan["withdrawn"] + plan["deposits"]:
                return stop_custody(cfg, rec, update_id, "custody did not fall by exactly the amount withdrawn (less the deposits of the block)", plan, before, after)
    except urllib.error.HTTPError as e:
        e.close()
        if e.code >= 500 or e.code in (401, 403, 408, 429):
            return "pending"
        return stop_custody(cfg, rec, update_id, f"the participant refused to show the holdings at offset {offset - 1} or {offset} (HTTP {e.code})")
    except (OSError, ValueError, KeyError, TypeError, http.client.HTTPException):
        return "pending"
    if clear:
        custody_check_path(cfg).unlink(missing_ok=True)
    return "ok"


def settle_custody(cfg: Config) -> str | None:
    """A kept custody check whose Advance is settled now (a restart, or a read that failed after the commit): the command's completion, found by its id from
    the ledger end before the submit, says what to do. Committed: check at its offset. Failed: the command never committed and the record is dropped. No
    completion: the record is dropped only once Canton's own time has passed the last moment the command could commit (`submittedAt` + cfg.resolve_seconds, as
    `resolve_unknown` judges it, and not while Canton's clock is more than SKEW_SECONDS ahead of the builder's); until then it stays. None when there is no
    record; "pending" when nothing can be decided yet."""
    rec = load_custody_check(cfg)
    if rec is None:
        return None
    try:
        found, reached = Ledger(cfg).completion_and_time(rec["commandId"], rec["begin"])
    except (OSError, ValueError, http.client.HTTPException):
        return "pending"
    if found is None:
        if reached is None or reached < rec["submittedAt"] + cfg.resolve_seconds or reached > builder_now() + SKEW_SECONDS:
            return "pending"
    if found is None or not found["committed"]:
        custody_check_path(cfg).unlink(missing_ok=True)
        return "dropped"
    if type(found.get("completionOffset")) is not int:
        return stop_custody(cfg, rec, found.get("updateId"), "the offset of the committed Advance is not known")
    return run_custody_check(cfg, rec, found["completionOffset"], found.get("updateId"))


def check_after_commit(cfg: Config, command_id: str, offset, update_id) -> str:
    """The custody check of the Advance that has just committed. It never fails the commit: what cannot be done now stays in the kept record, which the
    next step of the loop (or the next start) finds again by the command's id."""
    try:
        rec = load_custody_check(cfg)
        if rec is None or rec["commandId"] != command_id:
            return "none"
        return run_custody_check(cfg, rec, offset, update_id) if type(offset) is int else settle_custody(cfg) or "none"
    except Exception as e:
        print(f"the custody check of command {command_id} could not run now: {type(e).__name__}: {bounded_text(e)}", file=sys.stderr, flush=True)
        return "pending"


def custody_row(cfg: Config, rounds: Rounds, holdings: list, lives: dict, now: float) -> dict:
    """The status file's custody row of one instrument (the fields the explorer and the watch read: README.md, "The status file"). `holdings` are the gateway's."""
    shown = []
    for h in holdings:
        units = base_units(h["amount"])
        expires = expiry_round(units, *lives[h["contractId"]])
        left = Fraction(expires - rounds.number) / rounds.per_day()
        level = "expiring" if expires <= rounds.number + 1 else "alert" if left < Fraction(cfg.custody_alert_days) else "due" if left < Fraction(cfg.custody_due_days) else "ok"
        shown.append({"contractId": h["contractId"], "amount": canton_amount(units), "expiresAt": iso(now + (expires - rounds.number) * rounds.tick / 1_000_000),
                      "daysLeft": round(float(left), 4), "level": level})
    shown.sort(key=lambda r: (r["daysLeft"], r["contractId"]))
    return {"readAt": iso(now), "floor": canton_amount(rounds.floor(cfg.custody_floor_days)), "floorDays": cfg.custody_floor_days, "dueDays": cfg.custody_due_days,
            "alertDays": cfg.custody_alert_days, "maxInputs": min(cfg.max_transfer_inputs, rounds.max_inputs), "holdings": shown}


def custody_rows(cfg: Config, now: float) -> dict:
    """{instrument admin: its custody row}: one read of the chain, one of the holdings, and one of the open rounds of each registry."""
    ledger = Ledger(cfg)
    gateway = ledger.head()["gateway"]
    holdings = ledger.active_holdings()
    reader = ChoiceContexts(cfg.registries, cfg.registry_tokens)
    out = {}
    for admin in cfg.expiring:
        mine = [h for h in holdings if h["owner"] == gateway and h["instrumentId"]["admin"] == admin and base_units(h["amount"]) is not None]
        lives = holding_lives(mine, lambda: {c["contractId"]: c for c in ledger.active(AMULET)})
        out[admin] = custody_row(cfg, reader.rounds(admin), mine, lives, now)
    return out


def active_if_uploaded(ledger, template: str) -> list:
    """The active contracts of a template that a newer package version added. A participant that has not uploaded that version refuses the
    query (the template is in no package it holds); then there are none. Any other refusal is raised."""
    try:
        return ledger.active(template)
    except urllib.error.HTTPError as e:
        try:
            text = e.read().decode("utf-8", "replace")
        finally:
            e.close()
        if any(code in text for code in NO_TEMPLATE_CODES):
            return []
        raise


def open_rows(ledger: Ledger, chain: dict, now: float) -> dict:
    """The status file's `open`: for each token registered with the chain's gateway, how many Receipts and Payouts are open and their amounts
    (decimal text), so that custody = wrapped supply + open receipts + open payouts can be read per token."""
    names = {t["contractId"]: instrument_name(t) for t in ledger.active(GATEWAY_TOKEN) if names_chain(t, chain, "gateway")}
    rows = {name: {"receipts": 0, "receiptAmount": 0, "payouts": 0, "payoutAmount": 0} for name in names.values()}
    for template, count, total in ((RECEIPT, "receipts", "receiptAmount"), (PAYOUT, "payouts", "payoutAmount")):
        for c in active_if_uploaded(ledger, template):
            row = rows.get(names.get(c["gatewayToken"])) if names_chain(c, chain, "gateway") else None
            units = base_units(c["amount"])
            if row is not None and units is not None:
                row[count] += 1
                row[total] += units
    return {"readAt": iso(now), "tokens": {n: {**r, "receiptAmount": canton_amount(r["receiptAmount"]), "payoutAmount": canton_amount(r["payoutAmount"])} for n, r in rows.items()}}


PREFERRED_PACKAGES, UNKNOWN_INFORMEES, PARTY_PACKAGE = "/v2/interactive-submission/preferred-packages", "UNKNOWN_INFORMEES", "splice-amulet"
PARTY_TIMEOUT = 10   # seconds one question about a party may take
NOT_KNOWN, NOT_LOOKED_UP = "the Canton account is not known on the network", "the Canton account cannot be looked up now"
CUSTODY_LIMITS_FILE = "custody-limits.json"   # in the work folder: what the custody worker enforces, written by it (apps/custody/limits.py)


def party_known(ledger: "Ledger", party: str) -> bool:
    """Whether the party is known on a synchronizer the participant is connected to, wherever it is hosted. The Ledger API's preferred-packages question for one package name, the
    read the Bridge page uses: an answer means known, UNKNOWN_INFORMEES (HTTP 404) means no connected synchronizer knows it, the answer that stops a payout offer at
    submission. Anything else (a refusal, a timeout, an answer that is not JSON) is raised, never read as known."""
    body = {"packageVettingRequirements": [{"parties": [party], "packageName": PARTY_PACKAGE}]}
    try:
        post_json(ledger.cfg.ledger_url + PREFERRED_PACKAGES, body, ledger.auth, timeout=PARTY_TIMEOUT)
    except urllib.error.HTTPError as e:
        try:
            code = json.loads(e.read(2000)).get("code")
        except (OSError, ValueError, AttributeError):
            code = None
        finally:
            e.close()
        if e.code == 404 and code == UNKNOWN_INFORMEES:
            return False
        raise
    return True


def payout_least(cfg: "Config", instrument: dict) -> str | None:
    """The least payout of the instrument that the custody worker publishes (`minPayouts` of custody-limits.json in the work folder), as the decimal text it wrote, or None when there is
    none: no file, payouts not switched on in it, or no least for this instrument. A file that is there and cannot be read is Unreadable: nothing is burnt on a guess."""
    try:
        text = (Path(cfg.work_dir) / CUSTODY_LIMITS_FILE).read_text()
    except FileNotFoundError:
        return None
    except (OSError, UnicodeError) as e:
        raise Unreadable(f"the custody's limits cannot be read: {bounded_text(e)}") from None
    try:
        listed = json.loads(text).get("minPayouts")
        for row in listed or []:
            if row["instrumentAdmin"] == instrument["admin"] and row["instrumentId"] == instrument["id"]:
                Fraction(row["least"])   # a text that is not an amount is caught here, not at the comparison
                return row["least"]
    except (ValueError, ArithmeticError, AttributeError, KeyError, TypeError) as e:
        raise Unreadable(f"the custody's limits cannot be read: {bounded_text(e)}") from None
    return None


class Canton:
    """What the builder can see on Canton for the legs of one block. Each kind of contract is read once, when a leg first needs it."""

    def __init__(self, ledger: Ledger, chain: dict, now: datetime, venues: tuple = (), used=None, lock_parts=None, derived_ids: bool = True, contexts=None, lists: dict | None = None,
                 settle_margin: timedelta = SETTLE_MARGIN, hosting: "Hosting | None" = None, blame: "PartyBlame | None" = None, expiry: "ExpiryRules | None" = None):
        self.ledger, self.chain, self.now, self.venues = ledger, chain, now, venues
        self.expiry = expiry   # the rules of the instruments whose holdings run out (--expiring-instrument), or None: no instrument has them
        self.hosting, self.blame = hosting, blame   # who may confirm (`Hosting`, None: nobody is asked) and who is held back after a confirmation timeout (`PartyBlame`, None: nobody)
        self.leg_parties: dict = {}   # id of a leg (the dict) -> the parties, other than the chain's own, whose participants must confirm it
        self.leg_owned: dict = {}   # id of a leg (the dict) -> the contracts that its own parties sign or control and that it uses up (request, terms, trade, release request, acceptance, allocation)
        self.known: dict = {}   # party -> whether Canton knows it (a bool), or the Unreadable that the question ended in: asked once for this block
        self.settle_margin = settle_margin   # how long before its settle-before time a deposit's allocation is no longer used
        self.lock_parts = lock_parts   # lock id (hex) -> {"receiver", "ref"} the twin registry service has announced, or None; None here: no registry is configured
        self.contexts = contexts   # the token registries' choice contexts (ChoiceContexts), or None: no leg is given one
        self.leg_context_bytes: dict = {}   # leg key -> the bytes of its choice context
        self.leg_disclosed: dict = {}   # leg key -> the contracts its choice context names, which the block's final legs pick from for the Advance
        self.derived_ids = derived_ids   # package 0.5.0 or later settles only a request whose id is derived from its depositor and a label
        self.used = used   # claim id (hex) -> whether the gateway has used it at the block the new block builds on; None: not asked
        self.quota_limits = True   # whether a release is held to the withdrawal quota (match_legs sets it from its `limits`)
        self.lists: dict = {} if lists is None else lists   # name -> a list read from Canton for this block (the caller's dict, so that every pass of the block shares it), or the ListUnreadable that its read ended in (see `listed`)
        self.acceptances_read: set = set()   # (contract id, receiver) of the TwinAcceptance contracts that were read and count, for this block
        self.held_legs: dict = {}   # id of a leg (the dict) -> the HeldInfo of a HeldLeg: the block's final legs give its held deposits' transfers, senders and ends
        self.deadlines: dict = {}   # deposit request contract id -> the settle-before time (UTC) of the allocation a DepositLeg used; the block's final legs give the earliest
        self.disclosed: dict = {}   # trade contract id -> the disclosed allocation of each venue trade a leg may use; the block's final legs pick which go with the Advance

    def admin_problem(self, admin: str) -> "Said | None":
        """The hosting rule for an instrument's admin, as for a sender; Canton Coin's admin is excepted, whose confirmations come from the Super Validators (it is the
        admin that --expiring-instrument names)."""
        if self.expiry is not None and self.expiry.covers(admin):
            return None
        return self.party_problem(admin)

    def instrument_problem(self, admin: str, instrument: str) -> "Waiting | None":
        return self.blame.instrument_reason(admin, instrument) if self.blame is not None else None

    def party_problem(self, *parties) -> "Said | None":
        """Why a leg that uses a contract of these parties is not taken, or None. The chain's own parties are the operator's and are not asked about. A party
        held back after a confirmation timeout is refused first; then, when the operator lists participants, one that is not hosted on them."""
        own = {self.chain.get("operator"), self.chain.get("confirmer"), self.chain.get("gateway"), self.chain.get("builder"), self.ledger.cfg.party}
        for party in dict.fromkeys(p for p in parties if isinstance(p, str) and p not in own):
            found = self.blame.hold_reason(party) if self.blame is not None else None
            if found is None and self.hosting is not None:
                found = self.hosting.problem(party)
            if found is not None:
                return found
        return None

    def require_known(self, party: str) -> None:
        """A NoCantonSide when Canton does not know the party, an Unreadable when it could not be asked (never read as known)."""
        if party not in self.known:
            try:
                self.known[party] = party_known(self.ledger, party)
            except (OSError, ValueError, http.client.HTTPException) as e:   # a refusal, a timeout, a dropped connection, an answer that is not JSON
                self.known[party] = Unreadable(f"{NOT_LOOKED_UP}: {bounded_text(e)}")
        got = self.known[party]
        if isinstance(got, Unreadable):
            raise Unreadable(str(got))
        if not got:
            raise NoCantonSide(NOT_KNOWN)

    def note_parties(self, leg: dict, *parties, owned=()) -> None:
        """The parties whose participants must confirm this leg, for a block that fails on a confirmation timeout to be told apart, and `owned`: the contracts of the leg that
        those parties can archive or withdraw (and only those: not the token, the gateway's inputs or the registry's contracts), for a refusal that names one to be told apart."""
        own = {self.chain.get("operator"), self.chain.get("confirmer"), self.chain.get("gateway"), self.chain.get("builder"), self.ledger.cfg.party}
        self.leg_parties[id(leg)] = tuple(dict.fromkeys(p for p in parties if isinstance(p, str) and p not in own))
        self.leg_owned[id(leg)] = tuple(dict.fromkeys(c for c in owned if isinstance(c, str) and c))

    def listed(self, name: str, read):
        """What `read()` gives, asked for once in this block. A read that fails (an HTTP error of any status such as 413 or 500, a timeout, a dropped
        connection, an answer that is not JSON or not a page of contracts) is ListUnreadable (a NoCantonSide) for this leg and for every later leg that needs the list,
        without another request: those legs are left out, never the block."""
        if name not in self.lists:
            try:
                self.lists[name] = read()
            except urllib.error.HTTPError as e:
                e.close()
                self.lists[name] = ListUnreadable(f"the {name} cannot be read: the participant answered HTTP {e.code}")
            except (OSError, http.client.HTTPException) as e:   # a timeout, a refused or dropped connection
                self.lists[name] = ListUnreadable(f"the {name} cannot be read: {bounded_text(e)}")
            except (ValueError, RecursionError, KeyError, TypeError, AttributeError) as e:   # not JSON, or not the shape of a page
                self.lists[name] = ListUnreadable(f"the {name} cannot be read: the answer cannot be used ({type(e).__name__}: {bounded_text(e)})")
        got = self.lists[name]
        if isinstance(got, ListUnreadable):
            raise ListUnreadable(str(got))
        return got

    @property
    def requests(self): return self.listed("deposit requests", lambda: self.ledger.active(DEPOSIT_REQUEST))

    @property
    def tokens(self): return self.listed("gateway tokens", lambda: self.ledger.active(GATEWAY_TOKEN))

    @property
    def acceptances(self): return self.listed("withdrawal acceptances", lambda: self.ledger.active(ACCEPTANCE))

    @property
    def terms(self): return self.listed("payment terms", lambda: self.ledger.active(TERMS))

    def active_if_uploaded(self, template: str) -> list:
        return active_if_uploaded(self.ledger, template)

    @property
    def trades(self): return self.listed("venue trades", lambda: self.active_if_uploaded(TRADE))

    @property
    def claims(self): return self.listed("funded claims", lambda: self.active_if_uploaded(CLAIM))

    @property
    def redeems(self): return self.listed("redeem requests", lambda: self.active_if_uploaded(REDEEM))

    @property
    def payouts(self): return self.listed("payouts", lambda: self.active_if_uploaded(PAYOUT))

    @property
    def receipts(self): return self.listed("receipts", lambda: self.active_if_uploaded(RECEIPT)) if self.ledger.cfg.receipts else []

    @property
    def held(self): return self.listed("held deposits", lambda: self.active_if_uploaded(HELD_DEPOSIT)) if self.ledger.cfg.held_deposits else []

    @property
    def transfers(self): return self.listed("transfer instructions", self.ledger.active_transfers)

    @property
    def rules(self) -> dict:
        """The TwinRules contracts the builder can use: contract id -> its create arguments (None for one that is only disclosed to it, whose
        arguments it cannot read)."""
        def read():
            found = {r["contractId"]: r for r in self.active_if_uploaded(TWIN_RULES)}
            for d in self.ledger.cfg.disclosed:
                if isinstance(d, dict) and str(d.get("templateId", "")).endswith(":Twin.Twin:TwinRules"):
                    found.setdefault(d.get("contractId"), None)
            return found
        return self.listed("twin rules", read)

    @functools.cached_property
    def quota(self): return quota_state(self.chain, self.now)

    @functools.cached_property
    def vaults(self): return registered_of_kind(self.chain, "Vault")

    @functools.cached_property
    def twins(self): return pinned_twins(self.chain)

    @functools.cached_property
    def pins(self): return pinned_instruments(self.chain)

    @property
    def allocations(self): return self.listed("allocations", self.ledger.active_allocations)

    def check_acceptance(self, receiver: str, cid) -> None:
        """Raises NoCantonSide unless `cid` is an active TwinAcceptance of `receiver` for the chain's gateway: one contract, read as the gateway, so that
        what the block asks of the participant does not grow with what others create. The registry service's word is not believed; any failure of the
        read (an HTTP error of any status, a timeout, an answer that cannot be used) leaves out this lock only."""
        if not isinstance(cid, str) or not cid:
            raise NoCantonSide("the twin registry service gave no acceptance contract for the receiver")
        if (cid, receiver) in self.acceptances_read:
            return
        gateway = self.chain["gateway"]
        flt = {gateway: {"cumulative": [{"identifierFilter": {"WildcardFilter": {"value": {"includeCreatedEventBlob": False}}}}]}}
        body = {"contractId": cid, "eventFormat": {"filtersByParty": flt, "verbose": False}}
        try:
            found = post_json(self.ledger.cfg.ledger_url + "/v2/events/events-by-contract-id", body, self.ledger.auth, timeout=ACCEPTANCE_TIMEOUT)
        except urllib.error.HTTPError as e:
            try:
                text = e.read(4096).decode("utf-8", "replace")
            except Exception:
                text = ""
            finally:
                e.close()
            if any(code in text for code in NO_TEMPLATE_CODES):
                raise NoCantonSide("the twin acceptance template is not on this participant") from None
            if e.code == 404:
                raise NoCantonSide("the acceptance contract is not found by the participant") from None
            raise Unreadable(f"the acceptance contract cannot be read: the participant answered HTTP {e.code}") from None
        except (OSError, http.client.HTTPException) as e:   # a timeout, a refused or dropped connection
            raise Unreadable(f"the acceptance contract cannot be read: {bounded_text(e)}") from None
        except (ValueError, RecursionError):
            raise Unreadable("the participant gave an answer for the acceptance contract that is not JSON") from None
        try:
            created = found["created"]["createdEvent"] if isinstance(found, dict) and found.get("created") else None
            archived = isinstance(found, dict) and bool(found.get("archived"))
            if created is None:
                raise NoCantonSide("the acceptance contract is not found by the participant")
            if archived:
                raise NoCantonSide("the acceptance contract is archived")
            template, arguments = str(created["templateId"]).split(":"), created["createArgument"]
            if created["contractId"] != cid or template[-2:] != ["Twin.Twin", "TwinAcceptance"] or created["packageName"] != "ostia-twin":
                raise NoCantonSide("the contract the registry service named is not a TwinAcceptance")
            if arguments["party"] != receiver or arguments["admin"] != gateway:
                raise NoCantonSide("the acceptance contract is not the receiver's acceptance of the chain's gateway")
        except (KeyError, TypeError, AttributeError):
            raise Unreadable("the participant gave an answer for the acceptance contract that cannot be used") from None
        self.acceptances_read.add((cid, receiver))

    @property
    def holdings(self): return self.listed("holdings", self.ledger.active_holdings)

    @property
    def amulets(self): return self.listed("amulets", lambda: self.ledger.active(AMULET))

    def lives(self, holdings: list) -> dict:
        """(created round, holding fee per round) of each holding (see `holding_lives`); Unreadable when one cannot be read."""
        return holding_lives(holdings, lambda: {c["contractId"]: c for c in self.amulets})

    def token(self, leg: LegEvent) -> dict:
        found = [t for t in self.tokens if t["evmToken"] == leg.token and names_chain(t, self.chain, "gateway")]
        if not found:
            raise NoCantonSide("the EVM token is not registered with the gateway on Canton")
        return found[0]


def first_fit(candidates: list, problem_of, none_found: str):
    """The first candidate without a problem. If there is none, the first candidate's problem, or `none_found` if there are no candidates."""
    problems = []
    for candidate in candidates:
        problem = problem_of(candidate)
        if problem is None:
            return candidate
        problems.append(problem)
    raise NoCantonSide(problems[0] if problems else none_found)


def allocation_in_use(cid: str, taken: set | None) -> str | None:
    """An allocation can be executed once, so one leg of a block can use it. `taken` is None while only a leg's own faults are looked for."""
    return "an earlier leg of this block uses the same allocation" if taken is not None and cid in taken else None


def deposit_leg(leg: LegEvent, canton: Canton, claimed: dict | None) -> dict:
    """A deposit is settled by a receipt (a transfer to the gateway that it accepted) with its id and recipient, for the registered token of the EVM token and the
    amount claimed. Otherwise it needs an active request with its id and recipient, whose allocation goes from the depositor to the gateway in the registered
    instrument, for the amount claimed, and is live. A deposit whose request is no good may instead redeem a funded claim: any party can sign a
    request that names a claim's id, so a request never holds the claim back. The reverse holds too: a claim's id is public (the payment's id is
    in the chain's event), so an id that is the claim id of a funded claim, or of a venue trade whose payment would create one, is never settled
    by a request: only that funded claim, with its own recipient, may settle it. Otherwise another party's request could use the id at the
    gateway first, and the claim would be refused as used for ever. (From package 0.5.0 a request's id is derived from its depositor and a label, so this
    applies to requests made before 0.5.0 and to a builder run with --unlabelled-deposits, which in turn turns down a request that carries a label.)"""
    chain = canton.chain
    problem = None
    receipts = [r for r in canton.receipts if r["depositId"] == leg.id and r["recipient"] == leg.account and names_chain(r, chain, "gateway")]
    if receipts:
        try:
            return receipt_leg(leg, canton, claimed, receipts)
        except ListUnreadable:
            raise
        except NoCantonSide as e:
            problem = e
    helds = [h for h in canton.held if h["depositId"] == leg.id and h["recipient"] == leg.account and names_chain(h, chain, "gateway")]
    if helds:
        try:
            return held_leg(leg, canton, claimed, helds)
        except ListUnreadable:
            raise
        except NoCantonSide as e:
            problem = e
    claims = [c for c in canton.claims if c["claimId"] == leg.id and names_chain(c, chain, "gateway")]
    reserved = bool(claims) or any(t["claimId"] == leg.id and names_chain(t, chain, "gateway") for t in canton.trades)
    requests = [r for r in canton.requests if r["depositId"] == leg.id and r["recipient"] == leg.account and names_chain(r, chain, "gateway")]
    if requests and not reserved:
        try:
            return request_leg(leg, canton, claimed, requests)
        except ListUnreadable:
            raise
        except NoCantonSide as e:
            if not (problem is not None and problem.args and isinstance(problem.args[0], HeldReason)):   # a held deposit's reason stays: the second look holds a sender by it
                problem = e
    own = [c for c in claims if c["recipient"] == leg.account]
    if own:
        return claim_leg(leg, canton, claimed, own)
    if reserved:
        raise NoCantonSide("this id belongs to a venue trade's funded claim")
    raise problem or NoCantonSide("no deposit request or receipt of this chain for this id and recipient")


def deposit_id_of(depositor: str, label: str) -> str:
    """The deposit id Daml's `depositIdOf` makes: the SHA-256, in lowercase hex, of "deposit,<depositor party id>,<label>"."""
    return hashlib.sha256(f"deposit,{depositor},{label}".encode("utf-8")).hexdigest()


def derived_problem(r: dict) -> str | None:
    """Package 0.5.0 refuses a request whose id is not derived from its depositor and its label, and Canton refuses the whole Advance that
    carries one, after the block is proven: so the builder leaves such a request out. That covers a request made under an older package."""
    label = r.get("label")
    if not isinstance(label, str):
        return "it has no label, so its id is not derived from its depositor (package 0.5.0 refuses it)"
    if r["depositId"] != deposit_id_of(r["depositor"], label):
        return "its id is not derived from its depositor and its label (package 0.5.0 refuses it)"
    return None


def request_leg(leg: LegEvent, canton: Canton, claimed: dict | None, requests: list) -> dict:
    chain, taken = canton.chain, None if claimed is None else claimed["allocations"]
    token = canton.token(leg)

    def problem(r):
        found = pin_problem(canton, token, r["recipient"], "deposit")
        if found:
            return found
        if canton.derived_ids:
            found = derived_problem(r)
        elif r.get("label") is not None:
            found = "it carries a label (made under 0.5.0), which a package before 0.5.0 cannot take"
        else:
            found = None
        if found:
            return found
        if r["allocation"] not in canton.allocations:
            return "its allocation is not active, or not visible to the builder"
        spec = canton.allocations[r["allocation"]]
        found = allocation_problem(spec, chain["operator"], canton.now, r["depositor"], chain["gateway"], "the depositor", "the gateway",
                                   margin=canton.settle_margin)
        if found:
            return found
        transfer = spec["transferLeg"]
        if transfer.get("instrumentId") != token["instrumentId"]:
            return "its allocation is of another instrument than the token's"
        if base_units(transfer.get("amount")) != leg.amount:
            return "its allocation's amount is not the amount claimed"
        return deposit_floor_problem(canton, token["instrumentId"]["admin"], leg.amount) or canton.party_problem(r["depositor"]) or allocation_in_use(r["allocation"], taken)

    request = first_fit(requests, problem, "")
    canton.deadlines[request["contractId"]] = datetime.fromisoformat(canton.allocations[request["allocation"]]["settlement"]["settleBefore"])
    leg_out = {"tag": "DepositLeg", "value": {"request": request["contractId"], "token": token["contractId"]}}
    canton.note_parties(leg_out, request["depositor"], owned=(request["contractId"], request["allocation"]))
    with_context(canton, leg_out, token["instrumentId"]["admin"], lambda c, admin: c.allocation(admin, request["allocation"]))
    if claimed is not None:
        claimed["allocations"].add(request["allocation"])
    return leg_out


def claim_leg(leg: LegEvent, canton: Canton, claimed: dict | None, claims: list) -> dict:
    """A deposit with no request may redeem a funded claim: the claim's token is the registered one of the EVM token, and its amount is the amount claimed.
    A claim can be redeemed once, so one leg of a block can use it."""
    taken = None if claimed is None else claimed["claims"]

    def problem(c):
        token = next((t for t in canton.tokens if t["contractId"] == c["gatewayToken"]), None)
        if token is None or token["evmToken"] != leg.token or not names_chain(token, canton.chain, "gateway"):
            return "the funded claim is for another token"
        found = pin_problem(canton, token, c["recipient"], "deposit")
        if found:
            return found
        if base_units(c["amount"]) != leg.amount:
            return "the funded claim's amount is not the amount claimed"
        return "an earlier leg of this block redeems the same claim" if taken is not None and c["contractId"] in taken else None

    claim = first_fit(claims, problem, "")
    if claimed is not None:
        claimed["claims"].add(claim["contractId"])
    leg_out = {"tag": "ClaimLeg", "value": {"claimCid": claim["contractId"], "tokenCid": claim["gatewayToken"]}}
    canton.note_parties(leg_out)   # a claim has no party to confirm: nothing a freed leg of an earlier pass left under this dict's id may stay
    return leg_out


def receipt_leg(leg: LegEvent, canton: Canton, claimed: dict | None, receipts: list) -> dict:
    """A receipt settles a deposit when its token is the registered one of the EVM token and its amount is the amount claimed. It is settled once, so one leg of a block can use it.
    No holding moves and no party but the chain's own confirms it."""
    taken = None if claimed is None else claimed["receipts"]

    def problem(r):
        token = next((t for t in canton.tokens if t["contractId"] == r["gatewayToken"]), None)
        if token is None or token["evmToken"] != leg.token or not names_chain(token, canton.chain, "gateway"):
            return "the receipt is for another token"
        found = pin_problem(canton, token, r["recipient"], "deposit")
        if found:
            return found
        if base_units(r["amount"]) != leg.amount:
            return "the receipt's amount is not the amount claimed"
        return "an earlier leg of this block settles the same receipt" if taken is not None and r["contractId"] in taken else None

    receipt = first_fit(receipts, problem, "")
    if claimed is not None:
        claimed["receipts"].add(receipt["contractId"])
    leg_out = {"tag": "ReceiptLeg", "value": {"receipt": receipt["contractId"]}}
    canton.note_parties(leg_out)
    return leg_out


def held_leg(leg: LegEvent, canton: Canton, claimed: dict | None, helds: list) -> dict:
    """A held deposit (a transfer to the gateway that the gateway noted and did not accept) settles a deposit when its token is the registered one of the EVM token, its
    amount is the amount claimed, and its transfer is still active and visible, waits for the gateway, is of the held deposit's sender, amount and instrument, and does not
    end within the settle margin. The leg accepts the transfer inside Advance, so it is settled once: one leg of a block can use a transfer. The sender's participant and the
    instrument's admin confirm the block (the hosting rule, and the holds, apply to both); the admin's registry gives the accept's choice context."""
    taken = None if claimed is None else claimed["instructions"]

    def problem(h):
        token = next((t for t in canton.tokens if t["contractId"] == h["gatewayToken"]), None)
        if token is None or token["evmToken"] != leg.token or not names_chain(token, canton.chain, "gateway"):
            return "the held deposit is for another token"
        found = pin_problem(canton, token, h["recipient"], "deposit")
        if found:
            return found
        if base_units(h["amount"]) != leg.amount:
            return "the held deposit's amount is not the amount claimed"
        gone = canton.transfers
        if h["instruction"] not in gone:
            return held_reason(f"the held deposit's transfer {h['instruction']} is not active, or not visible to the builder", "gone", h)
        view = gone[h["instruction"]]
        sent = view.get("transfer") if isinstance(view, dict) else None
        if not isinstance(sent, dict):
            return f"the participant shows no view of the transfer {h['instruction']}"
        admin, instrument = token["instrumentId"]["admin"], token["instrumentId"]["id"]
        if sent.get("instrumentId") != token["instrumentId"]:
            return "the transfer is of another instrument than the token's"
        if sent.get("receiver") != canton.chain["gateway"]:
            return "the transfer is not to the gateway"
        if sent.get("sender") != h["sender"]:
            return "the transfer is of another sender than the held deposit notes"
        if base_units(sent.get("amount")) != base_units(h["amount"]):
            return "the transfer is of another amount than the held deposit notes"
        status = view.get("status")
        if not isinstance(status, dict) or status.get("tag") != "TransferPendingReceiverAcceptance":
            return "the transfer is not waiting for its receiver"
        try:
            end = datetime.fromisoformat(sent["executeBefore"])
        except (KeyError, TypeError, ValueError):
            return "the transfer's end time cannot be read"
        if end.tzinfo is None:
            return "the transfer's end time cannot be read"
        if canton.now + canton.settle_margin >= end:
            return held_reason(f"the transfer {h['instruction']} ends at {end.isoformat()}, inside the settle margin of {canton.settle_margin.total_seconds():g} s", "ending", h)
        return (deposit_floor_problem(canton, admin, leg.amount) or canton.instrument_problem(admin, instrument) or canton.party_problem(h["sender"])
                or canton.admin_problem(admin)
                or ("an earlier leg of this block accepts the same transfer" if taken is not None and h["instruction"] in taken else None))

    held = first_fit(helds, problem, "")
    token = next(t for t in canton.tokens if t["contractId"] == held["gatewayToken"])
    admin, instrument = token["instrumentId"]["admin"], token["instrumentId"]["id"]
    end = datetime.fromisoformat(canton.transfers[held["instruction"]]["transfer"]["executeBefore"])
    leg_out = {"tag": "HeldLeg", "value": {"held": held["contractId"]}}
    canton.note_parties(leg_out, held["sender"])   # the held deposit is Rome's own: the generic rule that holds a leg's parties for a contract that is gone does not apply to it
    with_context(canton, leg_out, admin, lambda c, a: c.accept(a, held["instruction"]))
    canton.held_legs[id(leg_out)] = HeldInfo(held["instruction"], held["contractId"], held["sender"], admin, instrument, end)
    if claimed is not None:
        claimed["instructions"].add(held["instruction"])
    return leg_out


def largest_first_inputs(usable: list, needed: int) -> list:
    """The contract ids of the holdings (Holding views whose amounts are whole base units) a transfer of `needed` base units takes: the largest first, no more than needed. A NoCantonSide when they do not cover it."""
    inputs, total = [], 0
    for h in sorted(usable, key=lambda h: (-base_units(h["amount"]), h["contractId"])):
        if total >= needed:
            break
        inputs.append(h["contractId"])
        total += base_units(h["amount"])
    if total < needed:
        raise NoCantonSide("the gateway's holdings of the token do not cover the amount")
    return inputs


def payout_leg(leg: LegEvent, canton: Canton, claimed: dict | None = None) -> dict:
    """With --payout-offers a withdrawal is a payout to the party the holder named: no acceptance, no holdings, no choice context. The party must be a Canton party
    (Canton refuses the whole Advance that names another text); it is not a stakeholder of the payout, so no hosting or blame check applies to it. Several payouts of one token go in a block.
    The party must be one that Canton knows (an unknown party can never be paid: the offer is refused and Daml has no way back), and the amount at least the least payout that the
    custody publishes for the token (below it the worker never offers): a leg that fails either is left out, so that nothing is burnt that cannot be paid.
    For an expiring instrument (Canton Coin) custody less the open payouts less this amount must be zero or at least the floor, so that nothing is burnt that cannot be paid."""
    registered = canton.token(leg)
    found = pin_problem(canton, registered, leg.account, "withdrawal")
    if found:
        raise NoCantonSide(found)
    if not canton_party_text(leg.party):
        raise NoCantonSide("the receiver is not a Canton party")
    instrument, rules = registered["instrumentId"], canton.expiry
    least = payout_least(canton.ledger.cfg, instrument)
    if least is not None and Fraction(leg.amount, UNIT) < Fraction(least):
        raise NoCantonSide(f"the payout is below the least payout of {least} that the custody offers for the token")
    canton.require_known(leg.party)
    if rules is not None and rules.covers(instrument["admin"]):
        key = (instrument["admin"], instrument["id"])
        promised = claimed["payouts"] if claimed is not None else {}
        kept = custody_sum(canton.holdings, canton.chain["gateway"], instrument) - promised.get(key, 0) - sum(
            base_units(p["amount"]) for p in canton.payouts if p["gatewayToken"] == registered["contractId"] and names_chain(p, canton.chain, "gateway"))
        floor, left = rules.floor(instrument["admin"]), kept - leg.amount
        if left < 0:
            raise NoCantonSide("the gateway's custody of the token, less its open payouts, does not cover the amount")
        if left and left < floor:
            raise NoCantonSide(custody_reason(("left", left), kept, floor, 0))
        promised[key] = promised.get(key, 0) + leg.amount
    leg_out = {"tag": "PayoutLeg", "value": {"id": leg.id, "gatewayToken": registered["contractId"], "from": leg.account, "amount": canton_amount(leg.amount), "party": leg.party}}
    canton.note_parties(leg_out)
    return leg_out


def withdrawal_leg(leg: LegEvent, canton: Canton, claimed: dict | None) -> dict:
    """With --payout-offers a withdrawal is a payout (`payout_leg`). Otherwise it needs the registered token, the named party's standing acceptance and unlocked gateway holdings of the instrument that
    cover the amount. A holding made earlier in the same transaction cannot be named in advance, so one withdrawal of an instrument goes in a block."""
    if canton.ledger.cfg.payout_offers:
        return payout_leg(leg, canton, claimed)
    chain = canton.chain
    token = canton.token(leg)
    found = pin_problem(canton, token, leg.account, "withdrawal")
    if found:
        raise NoCantonSide(found)
    instrument = (token["instrumentId"]["admin"], token["instrumentId"]["id"])
    if claimed is not None and instrument in claimed["instruments"]:
        raise NoCantonSide("another withdrawal of the same token is already in this block")
    acceptances = [a for a in canton.acceptances if a["party"] == leg.party and names_chain(a, chain, "gateway")]
    if not acceptances:
        raise NoCantonSide("the receiver has no standing acceptance of withdrawals")
    found = canton.party_problem(leg.party)
    if found is not None:
        raise NoCantonSide(found)
    usable = [h for h in canton.holdings if h["owner"] == chain["gateway"] and h["instrumentId"] == token["instrumentId"] and not h.get("lock")]
    usable = [h for h in usable if base_units(h["amount"]) is not None]   # whole base units: a sum is never rounded
    if canton.expiry is not None and canton.expiry.covers(instrument[0]):
        inputs = expiring_inputs(canton, leg, instrument[0], usable)
    else:
        inputs = largest_first_inputs(usable, leg.amount)
    leg_out = {"tag": "WithdrawalLeg", "value": {"id": leg.id, "token": token["contractId"], "from": leg.account, "amount": canton_amount(leg.amount),
                                                 "acceptance": acceptances[0]["contractId"], "inputs": inputs}}
    transfer = {"sender": chain["gateway"], "receiver": leg.party, "amount": canton_amount(leg.amount), "instrumentId": token["instrumentId"],
                "requestedAt": stamp(canton.now), "executeBefore": stamp(canton.now + timedelta(days=1)), "inputHoldingCids": inputs, "meta": {"values": {}}}
    canton.note_parties(leg_out, leg.party, owned=(acceptances[0]["contractId"],))
    with_context(canton, leg_out, instrument[0], lambda c, admin: c.transfer(admin, token["factory"], transfer))
    if claimed is not None:
        claimed["instruments"].add(instrument)
    return leg_out


def payment_leg(leg: LegEvent, canton: Canton, claimed: dict | None) -> dict:
    """A payment needs active terms with its id, token, payee and amount, whose allocation goes from u to v and is live. A payment whose terms
    are no good may instead settle a venue's trade."""
    chain = canton.chain
    named = [t for t in canton.terms if t["dvpId"] == leg.id and names_chain(t, chain)]
    problem = None
    if named:   # the trades are read only when no terms settle
        try:
            return terms_leg(leg, canton, claimed, named)
        except ListUnreadable:
            raise
        except NoCantonSide as e:
            problem = e
    trades = [t for t in canton.trades if t["payId"] == leg.id and names_chain(t, chain, "gateway")]
    if trades:
        return trade_leg(leg, canton, claimed, trades)
    twin = twin_leg(leg, canton, claimed)
    if twin is not None:
        return twin
    raise problem or NoCantonSide("no terms of this chain for this payment id")


def terms_leg(leg: LegEvent, canton: Canton, claimed: dict | None, named: list) -> dict:
    chain, taken = canton.chain, None if claimed is None else claimed["allocations"]

    def problem(t):
        if t["token"] != leg.token:
            return "the terms name another token"
        if t["payee"] != leg.account:
            return "the terms name another payee"
        if t["amount"] != f"{leg.amount:064x}":
            return "the terms name another amount"
        if t["allocation"] not in canton.allocations:
            return "its allocation is not active, or not visible to the builder"
        found = allocation_problem(canton.allocations[t["allocation"]], chain["operator"], canton.now, t["u"], t["v"], "the terms' u", "the terms' v")
        return found or canton.party_problem(t["u"], t["v"]) or allocation_in_use(t["allocation"], taken)

    terms = first_fit(named, problem, "")
    leg_out = {"tag": "PaymentLeg", "value": {"terms": terms["contractId"]}}
    canton.note_parties(leg_out, terms["u"], terms["v"], owned=(terms["contractId"], terms["allocation"]))
    admin = canton.allocations[terms["allocation"]]["transferLeg"]["instrumentId"]["admin"]
    with_context(canton, leg_out, admin, lambda c, a: c.allocation(a, terms["allocation"]))
    if claimed is not None:
        claimed["allocations"].add(terms["allocation"])
    return leg_out


def trade_leg(leg: LegEvent, canton: Canton, claimed: dict | None, trades: list) -> dict:
    """A payment may settle a venue's trade: the trade names the payment's token, payee and amount, its gateway token is a token of this chain, and
    its allocation, executed by the venue, goes from the trade's sender to the gateway in that token's instrument and is live. The allocation
    belongs to the seller and the registry, so the builder may not see it: the trade then carries it as a disclosed contract, and that
    allocation (its contract id the trade's) is accepted unseen, as Daml's SettleTrade checks it when the block is settled."""
    chain, taken = canton.chain, None if claimed is None else claimed["allocations"]

    def problem(t):
        if t["token"] != leg.token:
            return "the venue trade names another token"
        if t["payee"] != leg.account:
            return "the venue trade names another payee"
        if t["amount"] != f"{leg.amount:064x}":
            return "the venue trade names another amount"
        token = next((g for g in canton.tokens if g["contractId"] == t["gatewayToken"] and names_chain(g, chain, "gateway")), None)
        if token is None:
            return "the venue trade's token is not a token of this chain"
        found = pin_trade_problem(canton, token)
        if found:
            return found
        if canton.expiry is not None and canton.expiry.covers(token["instrumentId"]["admin"]):   # SettleTrade moves any amount: the bridge cannot check the floor on a trade
            return Said("Canton Coin is not taken through venue trades yet: the bridge cannot check its minimum on a trade.")
        if canton.used is not None:
            try:
                is_used = canton.used(t["claimId"])
            except (BuilderError, ValueError, TypeError):   # a read that fails leaves the payment out; a closed WebSocket still raises
                return "the gateway's used(claimId) could not be read"
            if is_used:   # the claim's deposit settled first: paying now would leave the buyer's claim unredeemable
                return "the trade's claim id is already used"
        shown = disclosed_allocation(t)
        if shown is False:
            return "the trade's disclosed allocation is not a JSON object"
        if shown and shown.get("contractId") != t["allocation"]:
            return "the trade's disclosed contract is not its allocation"
        if t["allocation"] in canton.allocations:
            found = allocation_problem(canton.allocations[t["allocation"]], t["venue"], canton.now, t["sender"], chain["gateway"], "the trade's sender",
                                       "the gateway", "the trade's venue")
            if found:
                return found
            if canton.allocations[t["allocation"]]["transferLeg"].get("instrumentId") != token["instrumentId"]:
                return "its allocation is of another instrument than the token's"
        elif not shown:
            return "its allocation is not active, or not visible to the builder"
        elif t["venue"] not in canton.venues:
            return "its allocation is not visible to the builder, and its venue is not one the builder trusts to disclose it (--venue)"
        return canton.party_problem(t["venue"], t["sender"]) or allocation_in_use(t["allocation"], taken)

    trade = first_fit(trades, problem, "")
    leg_out = {"tag": "TradeLeg", "value": {"tradeCid": trade["contractId"]}}
    canton.note_parties(leg_out, trade["venue"], trade["sender"], owned=(trade["contractId"], trade["allocation"]))
    token = next(g for g in canton.tokens if g["contractId"] == trade["gatewayToken"])
    with_context(canton, leg_out, token["instrumentId"]["admin"], lambda c, admin: c.allocation(admin, trade["allocation"]))
    shown = disclosed_allocation(trade)
    if shown and any(not same_contract(o, shown) for o in canton.leg_disclosed.get(leg_key(leg_out), ()) if o["contractId"] == shown.get("contractId")):
        forget_leg(canton, leg_out)   # a leg that is left out holds no bytes and no contracts of the block's
        raise NoCantonSide("the token registry names the venue's allocation differently than the trade carries it")
    if claimed is not None:
        claimed["allocations"].add(trade["allocation"])
    if shown and trade["allocation"] not in canton.allocations:   # only an allocation the builder cannot see needs it, and only a trusted venue's got here
        canton.disclosed[trade["contractId"]] = shown
    return leg_out


def venue_disclosed(legs: list, canton: Canton) -> list:
    """The disclosed allocations of the venue trades that the block's legs finally use, each once."""
    found = {}
    for leg in legs:
        shown = canton.disclosed.get(leg["value"]["tradeCid"]) if leg["tag"] == "TradeLeg" else None
        if shown:
            found[shown.get("contractId")] = better_copy(found.get(shown.get("contractId")), shown)
        for named in canton.leg_disclosed.get(leg_key(leg), ()):   # what the registry's choice context for the leg names
            found[named["contractId"]] = better_copy(found.get(named["contractId"]), named)
    return list(found.values())


def better_copy(have: dict | None, other: dict) -> dict:
    """Of two copies of one contract (the same id and blob), the one to send: the first, unless only the other has a synchronizerId."""
    return other if have is not None and not have.get("synchronizerId") and other.get("synchronizerId") else (have or other)


def same_contract(a: dict, b: dict) -> bool:
    """Two copies with the same contract id are one contract when their blobs are the same: the blob is the contract, and the spelling of
    the template id or a missing synchronizerId do not make it another."""
    return a.get("contractId") == b.get("contractId") and a.get("createdEventBlob") == b.get("createdEventBlob")


def leg_key(leg: dict) -> tuple:
    """What tells a leg of a block from the others: its kind, and the contract (a withdrawal: the id) that it settles."""
    value = leg["value"]
    return leg["tag"], value.get({"DepositLeg": "request", "PaymentLeg": "terms", "TradeLeg": "tradeCid"}.get(leg["tag"], "id"))


def disclosed_forms(canton: Canton, contract_id: str) -> list:
    """The disclosed contracts with this id that the block already has: those the registry named for its legs, `--disclosed`, and the venues' allocations."""
    held = [*(o for legs in canton.leg_disclosed.values() for o in legs), *canton.ledger.cfg.disclosed, *canton.disclosed.values()]
    return [o for o in held if isinstance(o, dict) and o.get("contractId") == contract_id]


def with_context(canton: Canton, leg: dict, admin: str, ask) -> None:
    """The leg gets the choice context that the registry of its instrument says its choice needs, when the builder is given that registry
    (`--registry`); `ask(contexts, admin)` is what to ask it. The contracts the context names are kept for the Advance: one that another leg
    of the block names too must be the same contract. A registry that has no entry to give leaves the field out (the empty context)."""
    if canton.contexts is None or not canton.contexts.wants(admin):
        return
    context, shown = ask(canton.contexts, admin)
    for named in shown:
        if any(not same_contract(o, named) for o in disclosed_forms(canton, named["contractId"])):
            raise NoCantonSide("the token registry names a contract differently than it is given for another leg of the block, with --disclosed or by a venue")
    held = {o["contractId"]: o for legs in canton.leg_disclosed.values() for o in legs}
    given = {d.get("contractId") for d in [*canton.ledger.cfg.disclosed, *canton.disclosed.values()] if isinstance(d, dict)}
    added = {o["contractId"]: o for o in shown if o["contractId"] not in held}
    if sum(len(json.dumps(o)) for cid, o in {**held, **added}.items() if cid not in given) > CONTEXT_MAX_DISCLOSED_BYTES:
        raise NoCantonSide("the token registry names more disclosed contracts than a block may carry")
    size = len(json.dumps(context)) if context is not None else 0
    if size + sum(n for k, n in canton.leg_context_bytes.items() if k != leg_key(leg)) > CONTEXT_MAX_BLOCK_BYTES:
        raise NoCantonSide("the token registries' choice contexts are more than a block may carry")
    if context is not None:
        leg["value"]["choiceContext"] = context
    canton.leg_context_bytes[leg_key(leg)] = size
    canton.leg_disclosed[leg_key(leg)] = shown


def forget_leg(canton: Canton, leg: dict) -> None:
    """What with_context recorded for a leg that is then left out: its context's bytes and the contracts it named do not count for the block."""
    canton.leg_context_bytes.pop(leg_key(leg), None)
    canton.leg_disclosed.pop(leg_key(leg), None)


def disclosed_allocation(trade: dict) -> "dict | None | bool":
    """The allocation a venue trade carries as a disclosed contract (a JSON object in the Ledger API's form): None if it carries none, False if what it carries is not one."""
    text = trade.get("allocationDisclosed")
    if text is None:
        return None
    try:
        found = json.loads(text)
    except (TypeError, ValueError):
        return False
    return found if isinstance(found, dict) else False


def twin_units(base: int, decimals: int) -> int | None:
    """An ERC-20 amount in base units as the twin's amount, in units of 10^-10 (the twin has 10 decimals); None if that is not exact or is more
    than a Daml Decimal holds (`Twin.Amount.fromBaseUnits`, which also refuses 10^36 base units or more of a token with more than 10 decimals)."""
    if decimals > 10:
        if base >= 10**36:
            return None
        step = 10 ** (decimals - 10)
        units = base // step if base % step == 0 else None
    else:
        units = base * 10 ** (10 - decimals)
    return units if units is not None and 0 < units < 10**27 else None


def twin_base_units(units: int, decimals: int) -> int | None:
    """The reverse (`Twin.Amount.toBaseUnits`): a twin amount in units of 10^-10 as ERC-20 base units; None if it is not a whole number of them, is
    10^17 whole twin units or more, or (more than 10 decimals) would be 10^36 base units or more."""
    if units < 0 or units >= 10**27:
        return None
    if decimals > 10:
        return units * 10 ** (decimals - 10) if units < 10 ** (46 - decimals) else None
    step = 10 ** (10 - decimals)
    return units // step if units % step == 0 else None


def lock_id_of(receiver: str, ref: str) -> str:
    return hashlib.sha256(f"lock,{receiver},{ref}".encode()).hexdigest()


def release_id_of(vault: str, ref: str) -> str:
    return hashlib.sha256(f"vault-release,{vault},{ref}".encode()).hexdigest()


def twin_leg(leg: LegEvent, canton: Canton, claimed: dict | None) -> "dict | None":
    """The twin legs. A payment whose id is the release id of a redeem request of this chain (for a registered vault) is a release, whoever the
    payee is; a payment into a registered vault is otherwise a lock. A payment that is neither returns None, so that the caller says what it always says."""
    if not canton.vaults:   # a chain with no registered vault has no twin legs, and nothing is read for them
        return None
    requests = [(q, v) for q in canton.redeems if names_chain(q, canton.chain, "gateway") for v in canton.vaults if release_id_of(v, q["ref"]) == leg.id]
    if requests:
        return release_leg(leg, canton, claimed, requests)
    return lock_leg(leg, canton) if leg.account in canton.vaults else None


def pinned_for(leg: LegEvent, canton: Canton) -> tuple:
    """(the pinned TwinRules contract id, the ERC-20's decimals) of the token's twin. The rules must be active and visible to the builder (archiving
    them is how a token is stopped: Canton refuses every leg that names them), and be the pinned token's of this chain's gateway."""
    if leg.token not in canton.twins:
        raise NoCantonSide("the token's Canton twin is not pinned in the chain record")
    rules, decimals = canton.twins[leg.token]
    if rules not in canton.rules:
        raise NoCantonSide("the token's pinned TwinRules is not active, or not visible to the builder")
    r = canton.rules[rules]
    try:
        same = r is None or (r.get("admin") == canton.chain["gateway"] and r.get("token") == leg.token and int(r.get("decimals")) == decimals)
    except (TypeError, ValueError):
        same = False
    if not same:
        raise NoCantonSide("the token's pinned TwinRules is not the admin, token and decimals that the chain record pins")
    return rules, decimals


def lock_leg(leg: LegEvent, canton: Canton) -> dict:
    """A lock: the twin of the token is pinned, the amount converts exactly, the registry service has announced the parts of the id, and the receiver's
    TwinAcceptance (the contract the parts name, which the builder reads itself) is active."""
    rules, decimals = pinned_for(leg, canton)
    if twin_units(leg.amount, decimals) is None:
        raise NoCantonSide("the lock's amount is not exact in the twin's 10 decimals")
    if canton.lock_parts is None:
        raise NoCantonSide("the builder has no twin registry service to read the lock's id parts from")
    parts = canton.lock_parts(leg.id)
    if parts is None:
        raise NoCantonSide("the twin registry service has no parts for the lock's id")
    receiver, ref = parts["receiver"], parts["ref"]
    try:
        made = lock_id_of(receiver, ref) if ref and canton_party_text(receiver) else None
    except ValueError:   # a ref that cannot be written as UTF-8
        made = None
    if made != leg.id:
        raise NoCantonSide("the parts the twin registry service gave do not make the lock's id")
    canton.check_acceptance(receiver, parts.get("acceptance"))
    found = canton.party_problem(receiver)
    if found is not None:
        raise NoCantonSide(found)
    leg_out = {"tag": "LockLeg", "value": {"lockRules": rules, "lockReceiver": receiver, "lockRef": ref, "lockVault": leg.account, "lockAmount": f"{leg.amount:064x}"}}
    canton.note_parties(leg_out, receiver, owned=(parts.get("acceptance"),))
    return leg_out


def release_holdings_problem(q: dict, units: int, canton: Canton, taken: set | None) -> str | None:
    """Why the redeem request's burn would be refused, or None: Canton burns the request's holdings, which must be the holder's own twin holdings
    (each listed once, active, unlocked, visible to the builder) that cover the amount. Any party can sign a request, so nothing in it is believed.
    `taken` is the holdings an earlier release of this block burns (None while only a leg's own faults are looked for)."""
    cids = q["holdings"]
    if not isinstance(cids, list) or not cids or len(set(cids)) != len(cids):
        return "the redeem request lists no holdings, or one twice"
    instrument = {"admin": canton.chain["gateway"], "id": "erc20:" + q["token"]}
    seen = {h["contractId"]: h for h in canton.holdings}
    total = 0
    for cid in cids:
        h = seen.get(cid)
        if h is None:
            return "a holding of the redeem request is not active, or not visible to the builder"
        if h["owner"] != q["holder"] or h["instrumentId"] != instrument or h.get("lock"):
            return "a holding of the redeem request is not the holder's unlocked twin"
        held = base_units(h["amount"])
        if held is None:
            return "a holding of the redeem request has an amount the builder cannot read"
        total += held
    if total < units:
        return "the holdings of the redeem request are less than its amount"
    return "an earlier leg of this block burns the same holding" if taken is not None and any(c in taken for c in cids) else None


def release_leg(leg: LegEvent, canton: Canton, claimed: dict | None, requests: list) -> dict:
    """A release: a redeem request of this chain with the payment's ref (its release id), token, recipient and amount; the token's twin is pinned
    and active. The builder includes it only while Canton would accept it: the request's holdings are there and cover the amount, and the amount
    is within the withdrawal quota (a release counts against it like a withdrawal, under the twin's instrument)."""
    taken = None if claimed is None else claimed["redeems"]
    rules, decimals = pinned_for(leg, canton)

    def problem(found):
        q, _ = found
        if q["token"] != leg.token:
            return "the redeem request is for another token"
        if q["recipient"] != leg.account:
            return "the redeem request names another recipient"
        units = base_units(q["amount"])
        if units is None or twin_base_units(units, decimals) != leg.amount:
            return "the redeem request's amount is not the amount paid"
        found_problem = release_holdings_problem(q, units, canton, None if claimed is None else claimed["holdings"]) or canton.party_problem(q["holder"])
        if found_problem:
            return found_problem
        if canton.quota_limits and canton.quota is not None:
            name = f"{canton.chain['gateway']}/erc20:{leg.token}"
            said = quota_problem(canton.quota, name, units + (0 if claimed is None else claimed["quota"].get(name, 0)))
            if said:
                return str(said)
        return "an earlier leg of this block releases the same request" if taken is not None and q["contractId"] in taken else None

    request, vault = first_fit(requests, problem, "")
    if claimed is not None:
        claimed["redeems"].add(request["contractId"])
        claimed["holdings"].update(request["holdings"])
        name = f"{canton.chain['gateway']}/erc20:{leg.token}"
        claimed["quota"][name] = claimed["quota"].get(name, 0) + base_units(request["amount"])
    leg_out = {"tag": "ReleaseLeg", "value": {"releaseRequest": request["contractId"], "releaseRules": rules, "releaseVault": vault}}
    canton.note_parties(leg_out, request["holder"], owned=(request["contractId"],))
    return leg_out


def match_legs(canton: Canton, events: list, limits: bool = True) -> tuple:
    """(legs, missing). Each event's Canton side is found, in the order of the events; `missing` is the events with none, each with its reason.
    A leg's own faults are looked for first, and for a withdrawal that includes the withdrawal quota (`limits`, with the chain contract's tallies
    and the time of the read): a withdrawal that cannot fit is left out before it claims its instrument, so the next withdrawal of that instrument
    can take its place. Only when every leg is fine on its own is it asked whether two legs want the same allocation or the same instrument's
    holdings, so a leg that is going to be left out never takes the place of another."""
    finders = {DEPOSIT: deposit_leg, WITHDRAWAL: withdrawal_leg, PAYMENT: payment_leg}
    canton.quota_limits = limits
    state = canton.quota if limits and any(e.kind == WITHDRAWAL for e in events) else None
    for claimed in (None, {"allocations": set(), "instruments": set(), "claims": set(), "receipts": set(), "instructions": set(), "redeems": set(), "holdings": set(), "quota": {}, "payouts": {}}):
        legs, missing = [], []
        canton.leg_context_bytes.clear()   # each pass counts the legs it keeps, and only those
        canton.leg_disclosed.clear()
        canton.leg_parties.clear()   # keyed by the id of a leg's dict, which a later leg can reuse once the first is freed
        canton.leg_owned.clear()
        canton.held_legs.clear()
        for event in events:
            before = set(canton.leg_context_bytes)
            try:
                leg = finders[event.kind](event, canton, claimed)
                if claimed is None and state is not None and event.kind == WITHDRAWAL:
                    found = quota_problem(state, instrument_name(canton.token(event)), event.amount)
                    if found:
                        forget_leg(canton, leg)   # the finder gave it a context; a leg that is left out holds no bytes and no contracts of the block's
                        missing.append((event, found))
                        continue
                if claimed is not None and state is not None and event.kind == WITHDRAWAL:   # what the release legs of this block add to is counted with it
                    name = instrument_name(canton.token(event))
                    found = quota_problem(state, name, claimed["quota"].get(name, 0) + event.amount)   # with what this block's earlier legs of it count
                    if found:
                        forget_leg(canton, leg)
                        missing.append((event, found))
                        continue
                    claimed["quota"][name] = claimed["quota"].get(name, 0) + event.amount
                legs.append(leg)
            except NoCantonSide as e:
                for key in set(canton.leg_context_bytes) - before:   # a leg left out after its context was recorded
                    canton.leg_context_bytes.pop(key, None)
                    canton.leg_disclosed.pop(key, None)
                reason = e.args[0] if e.args and isinstance(e.args[0], Said) else str(e)
                if isinstance(e, Unreadable) and not isinstance(reason, Unread):   # worded as the block words a plain reason, and marked as one that could not be read
                    reason = Unread(f"its {KINDS[event.kind]} leg has no Canton side: {reason}")
                missing.append((event, reason))
        if missing:
            return legs, missing
    return legs, []


# ---- a leg check for one transaction, before it is sent -----------------------------------------------------------------------------
# A transaction that records a leg whose Canton side does not exist is never mined: the builder leaves it out of every block, and its sender's later
# transactions with it. The public RPC asks this check, before it sends a transaction to reth's pool, whether the transaction would record such a leg now, and
# refuses it with the reason when it would. The check runs the call on reth (`debug_traceCall`, with the logs), reads the gateway's Leg events from the trace,
# and finds each one's Canton side with the code the blocks use (`match_legs`, without the withdrawal quota, and a party that is only held back for a while
# does not refuse a leg). It says "ok" whenever it cannot tell: a call that does not run now (it may depend on a transaction that is still in the pool), a Canton
# read that fails, no gateway Leg event. The transaction then goes on as before.
LEG_CHECK_SECONDS = 20          # how long the reads of one check may take, one by one
LEG_CHECK_BODY = 600_000        # the most bytes of a request (a call's data is up to 128 KiB, as hex)
LEG_CHECK_CONCURRENCY = 4       # the most checks running at once: another is answered 503, and the sender's transaction goes on unchecked
ADDRESS_TEXT = re.compile(r"0x[0-9a-fA-F]{40}")
QUANTITY_TEXT = re.compile(r"0x[0-9a-fA-F]{1,64}")
DATA_TEXT = re.compile(r"0x(?:[0-9a-fA-F]{2})*")


class TimedReth(Reth):
    """A `Reth` whose calls give up after LEG_CHECK_SECONDS: the check never holds a thread of the service for ever."""

    def call(self, method: str, params: list):
        self.next_id += 1
        self.ws.send(json.dumps({"jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params}))
        reply = json.loads(self.ws.recv(timeout=LEG_CHECK_SECONDS))
        if "error" in reply:
            raise BuilderError(f"{method} failed: {reply['error']}")
        return reply["result"]


def trace_logs(frame) -> list:
    """The logs of a call tracer's frame and of the calls under it. A frame that failed (it has an "error": an inner call that reverted) and the frames under
    it are skipped: a node may keep the logs of a reverted frame, which the transaction does not record."""
    if not isinstance(frame, dict) or frame.get("error"):
        return []
    return [*(x for x in (frame.get("logs") or []) if isinstance(x, dict)), *(x for call in (frame.get("calls") or []) for x in trace_logs(call))]


def call_of(body) -> dict:
    """The call a check is asked about, from the request's JSON: from, to (null for a creation), data, value and gas, each checked. Raises ValueError."""
    if not isinstance(body, dict) or not isinstance(body.get("from"), str) or not ADDRESS_TEXT.fullmatch(body["from"]):
        raise ValueError("from is not an address")
    call = {"from": body["from"]}
    if body.get("to") is not None:
        if not isinstance(body["to"], str) or not ADDRESS_TEXT.fullmatch(body["to"]):
            raise ValueError("to is not an address")
        call["to"] = body["to"]
    for key in ("value", "gas"):
        if body.get(key) is not None:
            if not isinstance(body[key], str) or not QUANTITY_TEXT.fullmatch(body[key]):
                raise ValueError(f"{key} is not a hex quantity")
            call[key] = body[key]
    if body.get("data") is not None:
        if not isinstance(body["data"], str) or not DATA_TEXT.fullmatch(body["data"]):
            raise ValueError("data is not hex bytes")
        call["input"] = body["data"]
    return call


CLAIM_IN = keccak256(b"claimIn(string,string,uint256)")[:4]   # the issuer gate's claim of a held deposit; it reverts for a pause, an unverified holder, an inexact amount and a refused mint


def gate_claim_reverted(ledger: "Ledger", call: dict, trace: dict) -> bool:
    """Whether the call is `claimIn` at a pinned instrument's gate and reverted at the top level ("execution reverted": any other error, such as running out of gas, says nothing)."""
    if trace.get("error") != "execution reverted" or bytes.fromhex(str(call.get("input", "0x"))[2:])[:4] != CLAIM_IN:
        return False
    gates = {gate for _, gate in pinned_instruments(ledger.head()).values()}
    return str(call.get("to", ""))[2:].lower() in gates


def claim_in_id(call: dict) -> str | None:
    """The deposit id (64 hex digits) that a `claimIn(party, label, units)` call would claim, from its ABI-encoded arguments; None when they do not decode."""
    args = bytes.fromhex(str(call.get("input", "0x"))[2:])[4:]

    def text(at: int) -> str:
        start = int.from_bytes(args[at:at + 32], "big")
        size = int.from_bytes(args[start:start + 32], "big")
        raw = args[start + 32:start + 32 + size]
        if len(raw) != size:
            raise ValueError("a string runs past the data")
        return raw.decode("utf-8")
    try:
        return deposit_id_of(text(0), text(32))
    except ValueError:
        return None


def leg_check(cfg: Config, call: dict) -> dict:
    """What the Canton legs of this call would be now. {"ok": true}, or {"ok": true, "unknown": why} when it cannot tell, or
    {"ok": false, "reason": a sentence, "legs": [{"kind", "reason"}]} when a leg it would record has no Canton side."""
    if "to" not in call:   # a creation records no leg of the gateway
        return {"ok": True}
    try:
        with connect(cfg.ws_url, max_size=None, open_timeout=LEG_CHECK_SECONDS) as ws:
            reth = TimedReth(cfg, ws)
            try:
                trace = reth.call("debug_traceCall", [call, "latest", {"tracer": "callTracer", "tracerConfig": {"withLog": True}}])
            except (BuilderError, TimeoutError, ValueError) as e:
                return {"ok": True, "unknown": f"the call does not run now: {bounded_text(e)}"}
            if isinstance(trace, dict) and trace.get("error"):   # a call that reverts at the top level is an answer, not an error: it records no leg
                if gate_claim_reverted(Ledger(cfg), call, trace):   # but a gate's claim that reverts is a refusal of the deposit: the transfer cannot settle, so it goes back
                    claimed = claim_in_id(call)   # unless its id is used at the latest block: the claim is in a block already (it reverts in the gateway, "id used"), which is not a refusal
                    if claimed is not None:
                        try:
                            if claim_used(reth, Ledger(cfg).head(), "latest", claimed):
                                return {"ok": True, "unknown": "the deposit's id is used already: its claim is in a block"}
                        except (BuilderError, TimeoutError, ValueError, KeyError, TypeError) as e:
                            return {"ok": True, "unknown": f"the deposit's id cannot be read: {bounded_text(e)}"}
                    said = f"the gate refuses this claim now: {bounded_text(trace['error'])}" + (f" ({bounded_text(trace['revertReason'])})" if isinstance(trace.get("revertReason"), str) else "")
                    return {"ok": False, "reason": said, "legs": [{"kind": KINDS[DEPOSIT], "reason": said}]}
                return {"ok": True, "unknown": f"the call does not run now: {bounded_text(trace['error'])}"}
            logs = trace_logs(trace)
            if not any(isinstance(x.get("topics"), list) and x["topics"] and str(x["topics"][0]).lower() == LEG_TOPIC for x in logs):
                return {"ok": True}
            ledger = Ledger(cfg)
            chain = ledger.head()
            if not re.fullmatch(r"[0-9a-f]{40}", str(chain.get("gatewayAddress"))):
                return {"ok": True, "unknown": "the chain record's gateway address is not 40 lowercase hex digits"}
            gateways = {"0x" + chain["gatewayAddress"]: "", **{"0x" + a: a for a in registered_gateways(chain)}}
            events = []
            for log in logs:
                topics = log.get("topics")
                if isinstance(topics, list) and topics and str(topics[0]).lower() == LEG_TOPIC and str(log.get("address", "")).lower() in gateways:
                    try:
                        events.append(dataclasses.replace(decode_leg({**log, "transactionHash": "0x" + "00" * 32}), gateway=gateways[str(log["address"]).lower()]))
                    except BuilderError:
                        continue   # not the gateway's event, whatever the address says
            if not events:
                return {"ok": True}
            parent = "0x" + chain["headHash"]
            canton = Canton(ledger, chain, utcnow(), cfg.venues, used=lambda claim_id: claim_used(reth, chain, parent, claim_id),
                            lock_parts=twin_registry_reader(cfg.twin_registry_url) if cfg.twin_registry_url else None, derived_ids=not cfg.unlabelled_deposits,
                            settle_margin=timedelta(seconds=cfg.settle_margin_seconds), hosting=cfg.hosting, blame=cfg.blame,
                            expiry=ExpiryRules(cfg, ChoiceContexts(cfg.registries, cfg.registry_tokens)) if cfg.expiring else None)   # the rules of a block, with no choice contexts asked
            legs, missing = match_legs(canton, events, limits=False)
    except (BuilderError, OSError, ValueError, http.client.HTTPException, TimeoutError) as e:
        return {"ok": True, "unknown": f"the legs could not be checked: {bounded_text(e)}"}
    if any(isinstance(v, ListUnreadable) for v in canton.lists.values()):   # a list that could not be read says nothing about the leg
        return {"ok": True, "unknown": "a list of Canton's contracts could not be read"}
    refused = [(event, reason) for event, reason in missing if not isinstance(reason, (Waiting, Unread))]
    if not refused:   # a leg the builder could not look into (Unread) says nothing about its Canton side
        unread = next((reason for _, reason in missing if isinstance(reason, Unread)), None)
        return {"ok": True} if unread is None else {"ok": True, "unknown": str(unread)}
    said = [{"kind": KINDS[event.kind], "reason": str(reason) if isinstance(reason, Said) else f"its {KINDS[event.kind]} leg has no Canton side: {reason}"} for event, reason in refused]
    return {"ok": False, "reason": said[0]["reason"], "legs": said}


class LegCheckServer(http.server.ThreadingHTTPServer):
    """The service the public RPC asks: `POST /v1/leg-check` with {"from", "to", "data", "value", "gas"} answers `leg_check`. On 127.0.0.1 only."""
    daemon_threads = True

    def __init__(self, cfg: Config, port: int, host: str = "127.0.0.1", check=None):
        self.cfg, self.check = cfg, check or leg_check
        self.slots = threading.BoundedSemaphore(LEG_CHECK_CONCURRENCY)
        server = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def reply(self, code: int, body: dict) -> None:
                out = json.dumps(body).encode()
                self.send_response(code)
                self.send_header("content-type", "application/json")
                self.send_header("content-length", str(len(out)))
                self.end_headers()
                self.wfile.write(out)

            def do_POST(self):
                if self.path != "/v1/leg-check":
                    return self.reply(404, {"error": "not found"})
                try:
                    size = int(self.headers.get("content-length", ""))
                except ValueError:
                    return self.reply(411, {"error": "a content-length is needed"})
                if not 0 < size <= LEG_CHECK_BODY:
                    return self.reply(413, {"error": "the body is empty or too big"})
                try:
                    call = call_of(json.loads(self.rfile.read(size)))
                except ValueError as e:
                    return self.reply(400, {"error": str(e)})
                if not server.slots.acquire(blocking=False):
                    return self.reply(503, {"error": "busy"})
                try:
                    answer = server.check(server.cfg, call)
                except Exception as e:   # the check never takes the service down: the sender's transaction goes on unchecked
                    answer = {"ok": True, "unknown": f"the check failed: {bounded_text(e)}"}
                finally:
                    server.slots.release()
                self.reply(200, answer)

        super().__init__((host, port), Handler)


# ---- one block -------------------------------------------------------------------------------------------------

def build_block(cfg: Config, exclude: set = frozenset(), prove_empty: bool = True, unknown_pairs: list | None = None,
                journal: "Attempt | None" = None) -> dict:
    """One block, as README.md says. With prove_empty False a block that would hold no transaction is not proven or submitted:
    reth goes back to Canton's head and the answer is {"skipped": true, ...}. If the outcome is not known, the block's
    (hash, raw transaction) pairs are appended to unknown_pairs, so that a loop can find out what became of them. `journal` is the attempt
    whose lines the block's steps are written to (README.md, "The journal")."""
    attempt = journal or Attempt(None, 1)
    with connect(cfg.ws_url, max_size=None) as ws:
        reth = Reth(cfg, ws)
        started = time.monotonic()
        chain = Ledger(cfg).head()
        attempt.head_read = (round(time.monotonic() - started, 3), "search")
        head = "0x" + chain["headHash"]
        attempt.cut(int(chain["headNumber"]) + 1)
        # reth's head, safe and finalized are Canton's head before anything is built (also after a crash).
        reth.forkchoice(head, head, head)
        lost_so_far: list = []   # the transactions _build's left-out rebuilds could not put back: they must reach the report even when a later step fails
        try:
            return _build(cfg, reth, chain, head, set(exclude), prove_empty, unknown_pairs, lost_so_far, attempt)
        except BaseException as e:
            if unresolved_path(cfg).exists():
                # An Advance was sent and is not settled: the command may still commit, so reth is not moved and nothing is put back.
                # The record (and the saved copy of the transactions) make the next start settle it by its command id first.
                raise
            try:
                reth.forkchoice(head, head, head)
            except Exception as rewind:   # the error that brought us here is the one to report; the failed move back rides along as rewindError
                e.rewind_error = str(rewind) if isinstance(rewind, BuilderError) else f"{type(rewind).__name__}: {rewind}"
            # what _build's left-out rebuilds could not put back, what the error already carries, and what the last put-back loses
            e.lost_transactions = [*lost_so_far, *getattr(e, "lost_transactions", [])]
            # When the move back failed, reth's head is still the failed block and answers "nonce too low" for every one of its
            # transactions: sending them would look like success and clear the saved copy. The copy stays; the next start's
            # recover_saved moves reth back first and sends them then.
            if not getattr(e, "rewind_error", None):
                try:
                    e.lost_transactions += put_back(reth, int(chain["headNumber"]) + 1)   # the loop reports them with the failure
                    e.lost_transactions = list({x["transaction"]: x for x in reversed(e.lost_transactions)}.values())[::-1]   # each once
                except Exception:   # the error that brought us here is the one to report; the saved copy stays for the next start
                    pass
            if not e.lost_transactions:
                del e.lost_transactions
            raise


def check_built(built: dict, asked: list, cap: int, may_leave_out: bool) -> None:
    """The block reth built is the list asked for, or (may_leave_out) that list less some transactions, in the same order; and its gas limit and
    gas used are no more than the cap. Anything else is an error."""
    payload = built["executionPayload"]
    ran = payload["transactions"]
    rest = iter(asked)
    same = all(raw in rest for raw in ran) if may_leave_out else ran == asked
    if not same or int(payload["gasLimit"], 16) > cap or int(payload["gasUsed"], 16) > cap:
        raise BuilderError("reth built a block other than the one asked for, or over the gas cap")


class ExactBuildRefused(BuilderError):
    """reth would not build a block of exactly the transactions asked for (an error answer, or a different block)."""


def build_exactly(reth: Reth, head: str, attributes: dict, raws: list, cap: int) -> dict:
    """Asks reth to build a block of exactly these transactions."""
    try:
        built = reth.call("testing_buildBlockV1", [head, attributes, raws, None])   # always a list, never null
        check_built(built, raws, cap, may_leave_out=False)
    except BuilderError as e:
        raise ExactBuildRefused(str(e)) from e
    return built


def build_and_import(cfg: Config, reth: Reth, chain: dict, head: str, exclude: set, attempt: "Attempt | None" = None, known: list | None = None,
                     settled=None, only: list | None = None, timestamp: str | None = None) -> tuple:
    """Builds a block on `head` (Canton's head, or with several blocks in flight the newest of them) and makes it reth's head. `settled` says
    which block reth's safe and finalized are: the last one Canton committed, read when the block is imported (default: `head`). The transactions are chosen from reth's pending pool, best price first, less
    the excluded ones (and each such sender's later ones), every time: after a transaction was left out for its leg, put_back has sent the
    block's transactions to the pool again, so the choice is made again with the larger exclude set and the gas and bytes the left-out ones
    held go to others. `known` is the (transaction, raw) pairs of the block just unwound: one of them that the pool did not take back
    (put_back reports it as lost) is still a candidate, with the raw bytes in hand; if it does not make the rebuilt block it is reported in
    lostTransactions. `only`, when given, is the (transaction, raw) pairs of the block to build exactly, as they are, in place of a choice from the pool (the pre-check's
    prefix of a block). `timestamp` (hex), when given, is the block's time in place of the clock's, so that a block built again from the same transactions is the
    same block. (payload, the (transaction, raw bytes) pairs in the block, as reth built it)."""
    n, cap = int(chain["headNumber"]) + 1, int(chain["gasCap"])
    parent = reth.call("eth_getBlockByHash", [head, False])
    if not parent or int(parent["number"], 16) != n - 1:
        raise BuilderError("reth does not have Canton's head block")
    attributes = {"timestamp": timestamp or hex(max(int(time.time()), int(parent["timestamp"], 16) + 1)), "prevRandao": ZERO32,
                  "suggestedFeeRecipient": cfg.fee_recipient, "withdrawals": [], "parentBeaconBlockRoot": ZERO32}
    target = target_for(cfg, cap)
    if target is not None:   # reth moves each block's limit toward this by less than 1/1024 of the parent's; without it, toward --builder.gaslimit (the genesis cap)
        attributes["targetGasLimit"] = hex(target)

    def keep(pairs: list) -> None:
        kept = [(t["hash"], raw) for t, raw in pairs]
        if not kept:   # a block with no transaction: nothing leaves reth's pool, and this block's earlier copy (the list before reth emptied it) is of transactions that are in the pool
            clear_saved(cfg, n)
        save_kept(cfg, kept, n, attempt)   # before reth drops them from its pool
        reth.imported = kept

    def build_listed(offered: list) -> tuple:
        """reth builds the offered (transaction, raw) pairs in order and leaves out any it cannot run, with its sender's later ones (it was started
        with --testing.skip-invalid-transactions). check_built requires what it built to be the offered list in order less some, under the cap.
        Returns (the block reth built, the pairs in it)."""
        raws = [raw for _, raw in offered]
        built = reth.call("testing_buildBlockV1", [head, attributes, raws, None])   # always a list, never null
        check_built(built, raws, cap, may_leave_out=True)
        by_raw = {raw: (t, raw) for t, raw in offered}
        return built, [by_raw[raw] for raw in built["executionPayload"]["transactions"]]

    pending = reth.call("txpool_content", [])["pending"]
    budget = budget_for(cfg, cap, int(parent["gasLimit"], 16))
    raws: dict = {}   # hash -> raw transaction, each fetched once
    stopped: set = set()
    for t, raw in known or []:   # in the pool already, or not taken back: either way the raw bytes are in hand
        t = with_frame_sender(t, raw)
        if t["hash"] in exclude or t["from"] in stopped:   # an excluded transaction ends its sender's turn: the later ones could not run without it
            stopped.add(t["from"])
            continue
        pending.setdefault(t["from"], {}).setdefault(str(int(t["nonce"], 16)), t)
        raws[t["hash"]] = raw

    def fetch(chosen: list) -> list:
        """The (transaction, raw) pairs of the chosen ones, the raw ones in one batch. A transaction whose raw is null (replaced or evicted
        since txpool_content), one that would take the block's raw bytes over cfg.max_block_tx_bytes, or one that would take the raw hex
        over WS_REQUEST_BYTES (reth refuses a bigger request) is not offered, and nor are its sender's later ones: every sender's
        transactions stay in nonce order. The first transaction is always offered, so one bigger than the cap does not wait for ever."""
        missing = [t["hash"] for t in chosen if t["hash"] not in raws]
        raws.update(zip(missing, reth.call_many("eth_getRawTransactionByHash", [[h] for h in missing])))
        out, stopped, tx_bytes, hex_chars = [], set(), 0, 0
        for t in chosen:
            raw = raws[t["hash"]]
            if raw:
                t = with_frame_sender(t, raw)
            if t["from"] in stopped:
                continue
            size = (len(raw) - 2) // 2 if raw else 0
            if not raw or (out and (tx_bytes + size > cfg.max_block_tx_bytes or hex_chars + len(raw) > WS_REQUEST_BYTES)):
                stopped.add(t["from"])
                continue
            out.append((t, raw))
            tx_bytes += size
            hex_chars += len(raw)
        return out

    # Offer reth every transaction that could fit if each one before it used the least gas a transaction can. reth runs them in this order and
    # leaves out any it cannot run (a gas limit over what the block has left, a wrong nonce, too little balance, a fee under the base fee) with
    # its sender's later ones: the block is full by gas used.
    offered = [] if only is not None else fetch(choose_txs(pending, budget, exclude, used_each=MIN_TX_GAS))
    try:
        if only is not None:   # the pre-check's prefix: exactly these, in this order
            pairs = list(only)
            built = build_exactly(reth, head, attributes, [raw for _, raw in pairs], cap)
            reth.packed = {"packed": "prefix", "offered": len(pairs)}
        else:
            built, pairs = build_listed(offered)
            reth.packed = {"packed": "gas_used", "offered": len(offered)}
    except BuilderError as e:
        if only is not None:
            raise
        # Not what was asked for, or reth cannot build it (it was started without --testing.skip-invalid-transactions): this block is
        # packed by gas limits, as it was before, and never over the cap.
        pairs = fetch(choose_txs(pending, budget, exclude))
        built = build_exactly(reth, head, attributes, [raw for _, raw in pairs], cap)
        reth.packed = {"packed": "gas_limits", "offered": len(offered), "pack_reason": str(e)[:300]}
    keep(pairs)
    payload = built["executionPayload"]
    how = {"gas_used": "gas used", "gas_limits": "gas limits", "prefix": "the pre-check's prefix"}[reth.packed["packed"]]
    try:  # a closed pipe to a log collector must not stop the chain, as in Producer.emit
        print(f"block {n}: {len(pairs)} transactions, gas used {int(payload['gasUsed'], 16)} of {cap}, packed by {how}"
              + (f" ({reth.packed['pack_reason']})" if "pack_reason" in reth.packed else ""), file=sys.stderr, flush=True)
    except OSError:
        pass
    status = reth.engine("engine_newPayloadV4", [payload, [], ZERO32, built["executionRequests"]])["status"]
    if status != "VALID":
        raise BuilderError(f"engine_newPayloadV4 answered {status}")
    final = settled() if settled else head
    reth.forkchoice(payload["blockHash"], final, final)
    return payload, pairs


@dataclass
class Built:
    """What the build stage hands on: the block reth built, its legs, the gateway's proofs, and the input folder the prover reads."""
    n: int
    chain: dict
    head: str
    payload: dict
    block_hash: str
    header: bytes
    txs: bytes
    legs: list
    leg_txs: list
    left_out: list
    chosen: list
    pairs: list
    lost: list
    work: Path           # the block's folder: `out` (the accepted proof) and `advance.json` end up here
    attempt_dir: Path    # this attempt's own folder, for the files the prover's tools read and write
    account_nodes: list
    storage_nodes: list
    checked_input: bool = False   # the pre-check already made input.bin of this very block in `attempt_dir`
    disclosed: list = field(default_factory=list)   # the allocations of the venue trades in `legs`, passed with Advance next to --disclosed
    extra_gateways: list = field(default_factory=list)   # Advance's extraGateways: an entry (address, accountNodes, storageNodes, legs) for each registered gateway
    deposit_deadline: datetime | None = None   # the earliest settle-before time among the allocations the block's deposit legs use; None when it has none
    leg_parties: dict = field(default_factory=dict)   # transaction hash -> the parties, other than the chain's own, whose participants must confirm the legs it recorded
    held_legs: list = field(default_factory=list)   # a HeldInfo for each held-deposit leg of the block: the transfer it accepts, its sender, instrument and end, and the transaction that recorded it
    custody: list = field(default_factory=list)   # the custody check the block needs: [{"instrument", "withdrawn", "deposits"}] for each expiring instrument it withdraws
    matched_at: float = 0.0   # time.monotonic() when the block's legs were matched: the second look (`recheck_legs`) is made only when that was RECHECK_AFTER seconds ago or more
    events: list = field(default_factory=list)   # the Leg events of the block, in the order of its legs: matched again just before the Advance is sent (`recheck_legs`); empty: nothing to match
    leg_contracts: dict = field(default_factory=dict)   # contract id a leg uses up and its own parties control (`Canton.leg_owned`) -> the parties, other than the chain's own, of that leg: a refusal that names the contract is held against them
    seen: list = field(default_factory=list)   # a LegSeen for each leg, in the order of `events`: what the second look (`recheck_legs`) compares the legs it finds then with


@dataclass
class Proven:
    """What the prove stage hands on: the wrapped proof, as lowercase hex, and how long the prover took. A STARK block has no hex: `proof` is empty
    (Advance's `proofHex`), and `sha256` is the proof's SHA-256, which Advance carries as `proofSha256`; the proof itself is in the archive."""
    proof: str
    seconds: float
    kind: str = "plonk"
    sha256: str | None = None
    facts: dict | None = None        # what the archive put and the push did (archive.Archive.publish), for the journal


PROOF_CHECK_TIMEOUT = 120.0   # seconds the proof check command may take


def proof_kind(cfg: Config, chain: dict, n: int) -> str:
    """The kind of proof block `n` gets: "stark" when the chain record has `hashChain` (Daml refuses a block with no proof hash from then on, and a
    proof in the record never comes back), or when `n` is at or above `--stark-from`; "plonk" otherwise. A chain record of a package before 0.9.0 has no `hashChain`."""
    if chain.get("hashChain"):
        return "stark"
    return "stark" if cfg.stark_from is not None and n >= cfg.stark_from else "plonk"


def pool_field(cfg: Config, kind: str) -> dict:
    """The journal field that says which pool a block's proof line is about; only with two pools (`--stark-prover`), so a run without one writes what it always did."""
    return {"pool": kind} if cfg.stark_pool is not None else {}


def pool_for(cfg: Config, kind: str):
    """The pool a block of `kind` goes to: the STARK pool for a STARK block when `--stark-prover` is set, the (PLONK) pool otherwise. The kind decides the
    pool and nothing else: a PLONK block never goes to the STARK pool and a STARK block never to the PLONK pool, whichever is down."""
    return cfg.stark_pool if kind == "stark" and cfg.stark_pool is not None else cfg.pool


def stark_proof_check(cfg: Config, block_hash: str):
    """The `check` of a STARK job: `--proof-check-cmd <file>` must print `ok <programVK> <rootC> <blockHash>` for this block. The facts go on the Stark."""
    def check(stark: Stark) -> None:
        try:
            done = subprocess.run([*cfg.proof_check_cmd.split(), str(stark.path)], capture_output=True, text=True, timeout=PROOF_CHECK_TIMEOUT)
        except (OSError, subprocess.SubprocessError) as e:
            raise JobError(f"the proof check could not run: {type(e).__name__}: {str(e)[:200]}") from None
        line = (done.stdout.strip().splitlines() or [""])[0]
        parts = line.split()
        if done.returncode != 0 or len(parts) != 4 or parts[0] != "ok":
            if parts and parts[0] == "no":   # the proof's own verdict: it does not verify, or it is another program's
                raise JobError(f"the proof check refused the proof: {line[:300]}")
            raise JobError(f"the proof check failed (exit {done.returncode}): {(line or done.stderr.strip())[:300]}")
        program_vk, root_c, committed = parts[1].lower(), parts[2].lower(), parts[3].lower()
        if not SHA256_HEX.fullmatch(program_vk) or not SHA256_HEX.fullmatch(root_c) or committed.removeprefix("0x") != block_hash.removeprefix("0x").lower():
            raise JobError(f"the proof commits to block hash {committed or 'none'}, not this block's {block_hash}", outcome="wrong_block")
        stark.facts = {"programVK": program_vk, "rootC": root_c, "blockHash": "0x" + committed.removeprefix("0x")}
    return check


def precheck_cut(cfg: Config, reth: Reth, chain: dict, head: str, exclude: set, payload: dict, pairs: list, settled, lost: list, attempt: "Attempt", work: Path,
                 reuse: dict | None = None) -> "tuple | None":
    """The pre-check of a block (precheck.py, README.md "Pre-check"). `payload` and `pairs` are the block that is reth's tip now. The block is run in the
    emulator; if it is within the budgets nothing changes and the answer is None (and `reuse`, when given, gets the folder of the checked block's
    files and its hash: the input is made once). If not, the longest prefix that fits is found by halves: each try is a block of exactly those
    transactions at the first build's time (so that a block built again from the same transactions is the same block), made reth's tip, with its
    input made and run, and then taken back. The rest wait for the next block, and a transaction over the budget alone, wherever it stands, is
    convicted, with the reason for the explorer, and left out for the cool-down (its sender's later ones wait). Returns (payload, pairs, convicted)
    of the block that is reth's tip now, which is exactly the prefix that was checked; the caller reads its legs again. `convicted` is
    [{"transaction", "reason", "overBudget": True}]. A failure of the check itself (the emulator killed or unreadable, reth broken, or the input
    tool missing, killed or failing in its setup: `InputToolUnavailable`) is a BuilderError that blames nobody. Only the input tool's own refusal of
    a block (its exit code 1) is a verdict on the block."""
    setup = cfg.precheck
    n = int(chain["headNumber"]) + 1
    for old in work.glob("precheck-*"):   # a crash leaves its folder behind (the input, up to the budget's size, and the witness)
        if re.fullmatch(r"precheck-\d+-\d+", old.name):
            shutil.rmtree(old, ignore_errors=True)
    folder = work / f"precheck-{os.getpid()}-{time.time_ns()}"
    folder.mkdir(parents=True, exist_ok=True)
    by_hash = {t["hash"]: (t, raw) for t, raw in pairs}
    state = {"tip": [t["hash"] for t, _ in pairs], "imported": True, "payload": payload}
    passed: dict = {}   # the transactions of each block that passed -> that block's hash
    moment = payload["timestamp"]
    keep_folder = False

    def rewind() -> None:
        if state["imported"]:
            final = settled() if settled else head
            reth.forkchoice(head, final, final)   # back to the block this one is built on, never below the last one Canton committed
            lost.extend(put_back(reth, n))
            state["imported"] = False

    def move_to(items: list) -> None:
        hashes = [t["hash"] for t in items]
        if state["tip"] == hashes:
            return
        rewind()
        state["tip"] = None
        state["payload"], got = build_and_import(cfg, reth, chain, head, exclude, attempt, known=pairs, settled=settled, only=[by_hash[h] for h in hashes], timestamp=moment)
        state["imported"] = True
        state["tip"] = hashes
        if passed.get(tuple(hashes), state["payload"]["blockHash"]) != state["payload"]["blockHash"]:
            raise BuilderError("the block built again for a prefix is not the block that was checked")

    def make_input() -> tuple:
        block, witness, out = folder / "block.json", folder / "witness.json", folder / "input.bin"

        def read(method: str, what: str, big_is_over_budget: bool = False):
            """What the node answers. Its answer that the reply is too big, for the witness, is a verdict on the block; nothing at all, or any other
            error of the node, is a failure of the service."""
            try:
                got = reth.call(method, [hex(n)])
            except RethError as e:
                if big_is_over_budget and e.reply_too_big():   # the witness does not fit a reply of the node: the block is too big to prove
                    raise pc.InputToolFailed(str(e)) from e
                raise InputToolUnavailable(f"the node could not give the {what}: {str(e)[-200:]}") from e
            if got is None:
                raise InputToolUnavailable(f"the node has no {what} for block {n}")
            return got

        try:
            block.write_text(json.dumps(read("debug_getRawBlock", "raw block")))   # the raw block: the JSON of eth_getBlockByNumber cannot hold a type 0x06 transaction
            witness.write_text(json.dumps(read("debug_executionWitness", "execution witness", big_is_over_budget=True)))
            run(cfg.make_input_cmd, str(block), str(witness), cfg.genesis, str(out))
        except InputToolUnavailable as e:   # the service is broken, not the block: no verdict, nobody is convicted; the block fails and is tried again
            attempt.event("precheck_failed", why="the input tool failed", detail=str(e)[-200:])
            raise
        except InputToolError as e:   # the input tool refuses the block (it ends with exit code 1): over budget
            raise pc.InputToolFailed(str(e)) from e
        return out, witness

    def check(items: list) -> "pc.Verdict":
        block = None
        try:
            move_to(items)
        except ExactBuildRefused as e:   # reth cannot build exactly these (a transaction needed one that is not in the set): not a block, over budget
            state["imported"] = True   # the failed build may have moved reth: the next move goes back first
            state["tip"] = None
            v = pc.Verdict(pc.UNBUILDABLE, detail=str(e)[:150])
        else:   # any other error (reth's engine, the parent block, the pool) is the service's, not the transactions': it propagates
            block = state["payload"]["blockHash"]
            v = pc.check_block(setup.emu, setup.budgets, make_input)
            if v.ok:
                passed[tuple(t["hash"] for t in items)] = state["payload"]["blockHash"]
        attempt.event("precheck", transactions=len(items), block=block, **v.fields(), **({"detail": v.detail} if v.detail else {}))
        return v

    items = [t for t, _ in pairs]
    try:
        # the whole block is reth's tip: its first check needs no rebuild
        try:
            sel = pc.select(items, check, setup.max_checks, dependents=lambda c, later: [t for t in later if t["from"] == c["from"]], max_seconds=setup.max_seconds)
        except pc.PrecheckFailed as e:
            raise BuilderError(f"the pre-check could not run: {e}") from e
        if not sel.convicted and not sel.waiting and not sel.exhausted:
            if reuse is not None:   # the whole block passed: the files of its check are the prover's input
                reuse.update(folder=folder, hash=payload["blockHash"])
                keep_folder = True
            return None
        convicted = [{"transaction": t["hash"], "reason": v.reason(), "overBudget": True} for t, v in sel.convicted]
        attempt.event("precheck_cut", kept=len(sel.kept), waiting=[t["hash"] for t in sel.waiting], convicted=[x["transaction"] for x in convicted],
                      checks=sel.checks, exhausted=sel.exhausted)
        move_to(sel.kept)
        return state["payload"], [by_hash[t["hash"]] for t in sel.kept], convicted
    finally:
        if not keep_folder:
            shutil.rmtree(folder, ignore_errors=True)


def build(cfg: Config, reth: Reth, chain: dict, head: str, exclude: set, prove_empty: bool = True,
          lost: list | None = None, attempt: "Attempt | None" = None, settled=None, defer_legs: bool = False) -> "Built | dict":
    """Stage one. Cuts the block: chooses its transactions, has reth build it on `head` (Canton's head; `chain` says its number) (again without any transaction whose leg has no
    Canton side), reads the gateway's proofs while the block is reth's tip, and writes the prover's input files. Returns a Built, or, for a
    block with nothing to settle when prove_empty is False, the answer {"skipped": true, ...} that ends the block. `defer_legs`: the block is built on
    a block in flight, so a leg is not recorded in it: one that has its Canton side (matched on Canton's state, as ever) is left out with the reason
    `LEG_WAITS`, and one with none is left out with its own reason, as ever. While the legs are paused on the chain contract that Canton has now, every leg is
    left out for the pause instead, and nothing waits."""
    attempt = attempt or Attempt(None, 1)
    n = int(chain["headNumber"]) + 1
    if not re.fullmatch(r"[0-9a-f]{40}", str(chain.get("gatewayAddress"))):
        raise BuilderError("the chain record's gateway address is not 40 lowercase hex digits")
    rebuilds = 0
    packing: dict = {}   # how the last build of this block chose its transactions
    left_out, pairs = [], None   # the transactions left out because a leg of theirs had no Canton side, each with the reason; the last build's transactions
    lost = [] if lost is None else lost   # the ones reth would not take back (the caller's list, so that a failure keeps them)
    checked, staged = False, None   # with the pre-check on: whether this block was checked, and the prefix it cut the block back to (reth's tip already)
    reuse: dict = {}   # the files of the pre-check of the whole block, when it passed (the prover's input is made once)
    work = Path(cfg.work_dir) / f"block-{n}"
    contexts = ChoiceContexts(cfg.registries, cfg.registry_tokens) if cfg.registries else None   # one for the block, like the twin registry's reader
    expiry = ExpiryRules(cfg, contexts or ChoiceContexts(cfg.registries, cfg.registry_tokens)) if cfg.expiring else None   # reads the open rounds once for the block
    lock_parts = twin_registry_reader(cfg.twin_registry_url) if cfg.twin_registry_url else None   # one for the block: its answers and its time budget hold across rebuilds
    lists: dict = {}   # the lists read from Canton, one cache for the block: a list is read once however many times the block is built
    while True:
        # Build the block and see which legs it records. A transaction whose leg has no Canton side is not allowed in: reth goes back to
        # Canton's head and the block is built again without it (and without its sender's later transactions). Nothing is proven until
        # every leg of the block has its Canton side, and a block with no transaction left out is the one that goes on.
        if staged is not None:
            payload, pairs, staged = staged[0], staged[1], None
        else:
            payload, pairs = build_and_import(cfg, reth, chain, head, exclude, attempt, known=pairs, settled=settled)
        packing = reth.packed   # how this build chose its transactions: the last one is the block's
        chosen = [t for t, _ in pairs]
        events = read_legs(reth, chain, payload["blockHash"])
        now = utcnow()
        # On a block in flight the legs wait for the blocks before them and are judged on Canton's head. The pause is the exception: it is read from the
        # chain contract as Canton has it now, and the legs are left out for it with nothing waiting, so that the blocks go on being cut in a row.
        paused = pause_in_force(Ledger(cfg).head() if defer_legs else chain, now) if events else None
        parent = payload["parentHash"]   # every block before the new one is final when a trade payment is judged (on Canton's head), so its state tells which claim ids are gone
        canton = Canton(Ledger(cfg), chain, now, cfg.venues, used=lambda claim_id: claim_used(reth, chain, parent, claim_id),
                        lock_parts=lock_parts, derived_ids=not cfg.unlabelled_deposits, contexts=contexts, lists=lists,
                        settle_margin=timedelta(seconds=cfg.settle_margin_seconds), hosting=cfg.hosting, blame=cfg.blame, expiry=expiry)
        if paused:   # Canton refuses a block that carries a leg: every leg of this block is left out, with nothing read from Canton
            legs, missing = [], [(event, Said(f"the Canton legs are paused until {stamp(paused)}")) for event in events]
        else:
            legs, missing = match_legs(canton, events, limits=not defer_legs) if events else ([], [])
        matched_at = time.monotonic()
        if defer_legs and events:   # a leg with a Canton side waits; one with none is left out with its own reason
            bad = {event.tx for event, _ in missing}
            missing = [*missing, *((event, LEG_WAITS) for event in events if event.tx not in bad)]
        if not missing:
            if cfg.precheck is None or checked or not pairs:
                break
            # Every leg has its Canton side. Before the block is proven it is run in the emulator and kept within the budgets (README.md, "Pre-check").
            checked = True
            cut = precheck_cut(cfg, reth, chain, head, exclude, payload, pairs, settled, lost, attempt, work, reuse)
            if cut is None:
                break
            staged = cut   # the legs of the prefix are read again, as for any block
            for x in cut[2]:
                exclude.add(x["transaction"])
                left_out.append(x)
            continue
        checked = False   # a rebuild: the block that comes of it is checked again
        for event, reason in missing:
            if event.tx not in exclude:
                exclude.add(event.tx)
                left_out.append({"transaction": event.tx, "reason": reason if isinstance(reason, Said) or reason == LEG_WAITS else f"its {KINDS[event.kind]} leg has no Canton side: {reason}"})
        rebuilds += 1
        final = settled() if settled else head
        reth.forkchoice(head, final, final)   # back to the block this one is built on, never below the last one Canton committed
        lost.extend(put_back(reth, n))   # the block's transactions are in the pool again: the next build chooses from it with the larger exclude set (each round adds an exclusion, so it ends)
    if not chosen and not prove_empty:   # nothing to settle: no proof and no commit is spent on it
        attempt.event("skipped", left_out=left_out, rebuilds=rebuilds)
        final = settled() if settled else head
        reth.forkchoice(head, final, final)
        return {"skipped": True, "number": n, "leftOut": left_out, **({"lostTransactions": lost} if lost else {})}
    block_hash = payload["blockHash"]
    leg_txs = list(dict.fromkeys(e.tx for e in events))
    again, reth.send_again = reth.send_again, {}   # refused after a move back; a block of this height is head now: one more send, but not of the block's own
    held = {t["hash"] for t in chosen}
    sent = [(h, raw) for h, raw in again.items() if h not in held]
    lost[:] = [x for x in lost if x["transaction"] not in again] + resend(reth, sent)
    attempt.event("built", block_hash=block_hash, parent_hash=head, tx_hashes=[t["hash"] for t in chosen], gas_used=int(payload["gasUsed"], 16),
                  legs=len(legs), rebuilds=rebuilds, left_out=left_out, tx_bytes=sum((len(r) - 2) // 2 for _, r in pairs),
                  max_tx_bytes=cfg.max_block_tx_bytes, **pinned(cfg), **targeting(cfg, int(chain["gasCap"])), **packing,
                  **({"put_back_retries": len(sent)} if sent else {}))

    raw_reply = reth.call("debug_getRawBlock", [payload["blockNumber"]])
    raw = bytes.fromhex(raw_reply[2:])
    header, txs = split_block(raw)
    if "0x" + keccak256(header).hex() != block_hash:
        raise BuilderError("the block's header does not hash to its block hash")
    attempt_dir = work / f"attempt-{os.getpid()}-{time.time_ns()}"   # a folder of its own: a rebuilt block at this height never overwrites what an earlier attempt's tools may still read
    attempt_dir.mkdir(parents=True, exist_ok=True)
    # Only earlier attempts' folders, named as above, are pruned: never the one just made (a clock that stepped back would sort it oldest),
    # and never a name that is not ours (it would stop every build at this height).
    others = sorted((p for p in work.glob("attempt-*") if p != attempt_dir and re.fullmatch(r"attempt-\d+-\d+", p.name)), key=lambda p: int(p.name.rsplit("-", 1)[1]))
    for old in others[:max(0, len(others) - (KEEP_ATTEMPTS - 1))]:
        shutil.rmtree(old, ignore_errors=True)
    checked_input = False
    if reuse.get("folder") is not None:   # the files of the pre-check of this very block: no second fetch of the witness, no second input tool run
        try:
            if reuse["hash"] == block_hash:
                for name in ("block.json", "witness.json", "input.bin"):
                    shutil.move(str(reuse["folder"] / name), str(attempt_dir / name))
                checked_input = True
        except OSError:
            checked_input = False
        shutil.rmtree(reuse["folder"], ignore_errors=True)
    if not checked_input:
        (attempt_dir / "block.json").write_text(json.dumps(raw_reply))   # the input tool reads reth's raw block: the same bytes the header and the transactions were cut from
        (attempt_dir / "witness.json").write_text(json.dumps(reth.call("debug_executionWitness", [payload["blockNumber"]])))
    # The gateway's proofs are read while this block is reth's tip, before the prover runs.
    account_nodes, storage_nodes = gateway_proofs(reth, chain, payload["blockNumber"])
    by_gateway: dict = {}   # the legs, by the gateway that recorded them: the events and the legs are in the same order
    for event, leg in zip(events, legs):
        by_gateway.setdefault(event.gateway, []).append(leg)
    extra = extra_gateway_blocks(reth, chain, payload["blockNumber"], by_gateway)
    leg_parties: dict = {}   # transaction hash -> the parties, other than the chain's own, whose participants must confirm its legs
    for event, leg in zip(events, legs):
        for party in canton.leg_parties.get(id(leg), ()):
            leg_parties.setdefault(event.tx, set()).add(party)
    leg_contracts: dict = {}   # contract id -> parties: the contracts a leg's own parties control and the leg uses up, for the refusal that names one
    for leg in legs:
        parties = canton.leg_parties.get(id(leg), ())
        for cid in canton.leg_owned.get(id(leg), ()) if parties else ():
            leg_contracts.setdefault(cid, set()).update(parties)
    held_legs = [dataclasses.replace(canton.held_legs[id(leg)], tx=event.tx) for event, leg in zip(events, legs) if id(leg) in canton.held_legs]
    return Built(n=n, chain=chain, head=head, payload=payload, block_hash=block_hash, header=header, txs=txs, legs=by_gateway.get("", []), leg_txs=leg_txs,
                 events=events, matched_at=matched_at, seen=[leg_seen(canton, leg) for leg in legs], leg_contracts={c: sorted(ps) for c, ps in leg_contracts.items()},
                 left_out=left_out, chosen=chosen, pairs=pairs, lost=lost, work=work, attempt_dir=attempt_dir,
                 account_nodes=account_nodes, storage_nodes=storage_nodes, checked_input=checked_input,
                 disclosed=venue_disclosed(legs, canton), extra_gateways=extra, leg_parties={tx: sorted(ps) for tx, ps in leg_parties.items()},
                 custody=custody_plan(canton, events, legs), held_legs=held_legs,
                 deposit_deadline=min((canton.deadlines[x["value"]["request"]] for x in legs if x.get("tag") == "DepositLeg"), default=None))


@dataclass
class Proving:
    """The prove stage while it runs: the job on the pool, and what the end of it needs."""
    ticket: object
    pool: Pool
    prover: str
    began: float
    kept: list
    out: Path
    kind: str = "plonk"


def prove(cfg: Config, built: Built, attempt: "Attempt | None" = None) -> Proven:
    """Stage two. Runs the prover on the block's input and checks that the proof commits to this block. A failure is a ProvingError that
    names the transactions to keep. With two or more provers (cfg.pool) the block goes to a free prover, and a failure is tried once more on
    another; with one, or none configured, the prove command runs once, as it always did."""
    return finish_proof(cfg, built, start_proof(cfg, built, attempt), attempt)


def start_proof(cfg: Config, built: Built, attempt: "Attempt | None" = None) -> Proving:
    """The first half of the prove stage: the input tool runs, and the job goes to the pool, which runs it in a thread of its own."""
    attempt = attempt or Attempt(None, 1)
    work, attempt_dir, block_hash = built.work, built.attempt_dir, built.block_hash
    prover = Path(cfg.prove_cmd).name
    kind = proof_kind(cfg, built.chain, built.n)
    pool = pool_for(cfg, kind) or new_pool([Prover(prover)], stop=cfg.stop, lock=cfg.prover_lock)
    attempt.event("proof_queued", prover=prover, **pool_field(cfg, kind))
    proving = time.monotonic()
    kept = [t["hash"] for t in built.chosen]
    # Each attempt has its own folder, output included: a prover left behind by a killed builder writes into the old one, never into this one.
    out = attempt_dir / "out"
    shutil.rmtree(work / "out", ignore_errors=True)   # the block's `out` holds only the proof of the attempt that is accepted: an earlier attempt's or run's proof of this height goes now
    def check(proof: str) -> None:
        committed = committed_hash(proof)
        if committed != block_hash:   # never submit a proof of another block
            raise JobError(f"the proof commits to block hash {committed or 'none'}, not this block's {block_hash}", outcome="wrong_block")
    publish = None
    try:
        attempt.event("proof_started", prover=prover, **pool_field(cfg, kind))
        if kind == "stark":
            if not cfg.archive_put_cmd:   # the Advance of a STARK block waits for the archive: with none set the block is never made
                raise BuilderError("the chain takes STARK proofs (its record has a hashChain, or --stark-from has been reached) and --archive-put-cmd is not set: no block can be sent")
            check, publish = stark_proof_check(cfg, block_hash), archive_publish(cfg, built)
        if not built.checked_input:
            run(cfg.make_input_cmd, str(attempt_dir / "block.json"), str(attempt_dir / "witness.json"), cfg.genesis, str(attempt_dir / "input.bin"))
        ticket = pool.submit(Job(None, cfg.prove_cmd, attempt_dir / "input.bin", out, check, cfg.prover_input_dir, kind, publish))
    except BuilderError as e:
        attempt.event("proof_ended", prover=prover, outcome="failed", seconds=round(time.monotonic() - proving, 3), reason=str(e)[:300], **pool_field(cfg, kind))
        raise ProvingError(str(e), kept) from e
    return Proving(ticket, pool, prover, proving, kept, out, kind)


def archive_of(cfg: Config) -> Archive:
    """The archive of the settings, made on first use (one object for the run: it remembers the manifests it put)."""
    if cfg.archive is None:
        cfg.archive = Archive(cfg.archive_put_cmd, cfg.proof_push_urls, cfg.proof_push_token_file)
    return cfg.archive


def archive_publish(cfg: Config, built: Built):
    """The `publish` of a STARK job: the push to the sidecars and the archive put, in the job's thread after the proof has passed its check and the
    prover is free. It returns when the proof and its manifest are stored, and gives up only for a cancel or a stop."""
    archive = archive_of(cfg)
    chain_id = int(built.chain["chainId"])
    def publish(ticket, stark: Stark) -> dict:
        def cancelled():   # a falsy answer goes on; "cancelled" a block that was dropped; "stopped" the producer's stop
            if ticket.cancelled:
                return "cancelled"
            return "stopped" if cfg.stop is not None and cfg.stop.is_set() else None
        return archive.publish(chain_id, built.n, built.block_hash, built.attempt_dir, stark, cancelled)
    return publish


def finish_proof(cfg: Config, built: Built, running: Proving, attempt: "Attempt | None" = None) -> Proven:
    """The second half: waits for the job, and checks that the proof is this block's."""
    attempt = attempt or Attempt(None, 1)
    work = built.work
    pool, prover, proving = running.pool, running.prover, running.began
    outcome, tried_on = "failed", []
    try:
        try:
            proved = running.ticket.result()
        except JobError as e:
            outcome, tried_on = e.outcome, e.tried
            raise BuilderError(str(e)) from e
        finally:
            write_prover_lines(pool, attempt)
    except BuilderError as e:
        attempt.event("proof_ended", prover=prover, outcome=outcome, seconds=round(time.monotonic() - proving, 3), reason=str(e)[:300],
                      **({"tried": tried_on} if pool.managed and tried_on else {}), **pool_field(cfg, running.kind))
        raise ProvingError(str(e), running.kept) from e
    os.replace(proved.out_dir, work / "out")   # the accepted attempt's folder is the block's `out`, where the demo and the operator look
    prove_seconds = round(time.monotonic() - proving, 3)
    # With two or more provers the end says which one proved it, and which a first try failed on; with one it says what it always did.
    attempt.event("proof_ended", prover=proved.prover if pool.managed else prover, outcome="ok", seconds=prove_seconds,
                  **({"tried_first": proved.tried} if pool.managed and proved.tried else {}), **({"lock_wait": proved.lock_wait} if pool.lock else {}),
                  **pool_field(cfg, running.kind))
    if running.kind == "stark":   # the proof is in the archive (its put exited 0) and pushed: only its hash goes to Canton
        facts = proved.published
        if not facts:   # no Advance before the put: a STARK proof that did not go through `publish` is never sent, whatever skipped it
            raise ProvingError("a STARK proof has no archive facts: it was not put in the archive, so it is not sent", running.kept)
        attempt.event("archive_put", sha256=facts.get("sha256"), bytes=facts.get("bytes"), seconds=facts.get("seconds"), tries=facts.get("tries"))
        if "push" in facts:
            attempt.event("proof_pushed", sha256=facts.get("sha256"), **facts["push"])
        return Proven("", prove_seconds, "stark", proved.proof.sha256, facts)
    return Proven(proved.proof, prove_seconds)


def write_prover_lines(pool: Pool, attempt: "Attempt") -> None:
    """A `prover` line for each change of a prover's health since the last look (only a pool of two or more has any)."""
    for change in pool.events():
        if attempt.journal is not None:
            attempt.journal.event("prover", attempt=attempt.seq, prover=change["name"], state=change["state"], reason=change["reason"])


@dataclass
class Submission:
    """An Advance that is ready to send: the argument, the command that carries it, and what was read and written down before it goes."""
    n: int
    built: Built
    proven: Proven
    attempt: Attempt
    argument: dict
    command_id: str
    report: dict
    resolve: dict       # the record that is on disk while the command is in doubt
    begin: int          # the ledger end before the command: its own completion is after it
    watch: bool         # the participant's traffic is read around the Advance
    traffic_before: dict | None
    resend: int = 0     # 0: the first send of the block; 1: the one more send after a timeout (its command id ends in -r1)


@dataclass
class Reply:
    """What the Advance got back. `send_advance` fills it from HTTP calls alone, so it can run in a thread."""
    answer: dict = field(default_factory=dict)
    reason: str | None = None
    rejected: bool = False
    not_taken: bool = False
    timed_out: bool = False            # the participant's own words say that the confirmations did not come in time
    unresponsive: list | None = None   # of a rejection that says so: the parties the mediator names as not having confirmed
    reported: bool = False             # of a rejection that says so: a participant wrote it (`reported_in`)
    written: bool = False              # of any rejection: its words may be a participant's (`written_in_body`)
    found: dict | None = None          # the command's own completion, read when the Advance got no usable answer
    advance_seconds: float = 0.0
    answered_at: float = 0.0
    traffic_after: dict | None = None


class LegSeen(NamedTuple):
    """What a matched leg stands on: its kind, its value without the registry's choice context and the gateway's inputs (what Canton is told to settle), the contracts its own
    parties control that it uses up, the inputs, and its parties."""
    tag: str
    value: str
    owned: tuple
    inputs: tuple
    parties: tuple


def leg_seen(canton: Canton, leg: dict) -> LegSeen:
    value = leg.get("value") or {}
    return LegSeen(leg["tag"], json.dumps({k: v for k, v in value.items() if k not in ("choiceContext", "inputs")}, sort_keys=True), canton.leg_owned.get(id(leg), ()),
                   tuple(value.get("inputs") or ()), canton.leg_parties.get(id(leg), ()))


def held_legs_json(built: Built) -> list:
    return [{"tx": h.tx, "sender": h.sender, "admin": h.admin, "instrument": h.instrument} for h in built.held_legs]


def named_word(contract: str, reason: str) -> bool:
    return re.search(r"(?<![0-9A-Za-z_-])" + re.escape(contract) + r"(?![0-9A-Za-z_-])", reason) is not None


# The settle choice's own sentence (`HeldDeposit_Settle`): Daml's `show` of a ContractId is "<contract-id>" on a ledger, so the words never carry the transfer's id.
SETTLE_SENTENCE = re.compile(r"the accept of the transfer \S+ did not complete the transfer")


def written_in_body(text) -> bool:
    """Whether a refusal's body (the JSON API's) may be a participant's words and not the submitting participant's own: its `context` has the keys of `reported_in`, its
    `code` is not the bare id of an error (the JSON API could not decode the status, so `code` is the whole description), or it is not a JSON object at all."""
    try:
        body = json.loads(text)
    except (TypeError, ValueError):
        return True
    return not isinstance(body, dict) or reported_in(body.get("context")) or not (isinstance(body.get("code"), str) and re.fullmatch(r"[A-Z][A-Z_]*", body["code"]))


def held_refusals(cfg: Config, built: Built, reason: str, written: bool = False) -> list:
    """What became of each held-deposit leg that Canton's refusal names, for the producer: {"instruction", "sender", "admin", "instrument", "kind"}. The words are never
    taken for the state: a contract that the refusal names is read from the ledger first (`Ledger.archived_by`), and a leg whose contract is not found archived is not
    blamed. A held deposit that is archived is the gateway's drop and holds nobody ("dropped"); a transfer that is archived is "withdrawn" when the sender took it
    back (`TransferInstruction_Withdraw`, which holds the sender) and "closed" for any other choice (Rome's own reject, an admin's update, an accept outside the block;
    nobody is held). Neither counts for the instrument, whoever wrote the words. An accept refused ("accept") is told only by the settle choice's own sentence, in the
    submitting participant's own words (`written`: a participant wrote them, or they carry a LOCAL_VERDICT_ code: not): it names no transfer, so it is the one held
    leg whose transfer is still active; a transfer whose end has come is "end" (the sender is held, the instrument is not). With several legs it could be, or one whose
    state cannot be read, no leg is blamed and the refusal is handled as any other."""
    ledger, gateway, state, found = Ledger(cfg), built.chain["gateway"], {}, []

    def archived(cid: str) -> tuple:
        if cid not in state:
            state[cid] = ledger.archived_by(gateway, cid)
        return state[cid]

    def entry(h: HeldInfo, kind: str) -> dict:
        return {"instruction": h.instruction, "sender": h.sender, "admin": h.admin, "instrument": h.instrument, "kind": kind}
    gone = "CONTRACT_NOT_FOUND" in reason
    for h in built.held_legs:
        if gone and named_word(h.held, reason):
            if archived(h.held)[0]:
                found.append(entry(h, "dropped"))
        elif named_word(h.instruction, reason):
            is_archived, choice = archived(h.instruction)
            if is_archived:
                found.append(entry(h, "withdrawn" if choice == WITHDRAW_CHOICE else "closed"))
    if found or written or not SETTLE_SENTENCE.search(reason) or confirmation_refusal(reason):
        return found
    active = []
    for h in built.held_legs:
        is_archived = archived(h.instruction)[0]
        if is_archived is None:
            return []
        if not is_archived:
            active.append(h)
    ended = [h for h in active if utcnow() + LEDGER_MARGIN >= h.end]
    return [entry(h, "end") for h in ended] if ended else [entry(active[0], "accept")] if len(active) == 1 else []


def named_leg_parties(built: Built, reason: str) -> list:
    """The parties of the legs that Canton's refusal names a contract of (as a whole word of its text), sorted."""
    named = set()
    for contract, parties in built.leg_contracts.items():
        if re.search(r"(?<![0-9A-Za-z_-])" + re.escape(contract) + r"(?![0-9A-Za-z_-])", reason):
            named.update(parties)
    return sorted(named)


RECHECK_AFTER = 5.0   # seconds: a block matched less long ago than this is sent as it is (a second look is a second read of the lists, and the Advance goes out about that soon after it anyway)


def held_sender_blamed(ledger: "Ledger", chain: dict, reason: HeldReason) -> bool:
    """Whether the sender of a held deposit whose transfer is gone, or ends, is held: for an end always, and for a transfer that is gone only when the sender took it back
    (`TransferInstruction_Withdraw`, the sender's alone). Rome's own reject, an admin's update, any other choice and a choice that cannot be read hold nobody."""
    return reason.kind == "ending" or ledger.archiving_choice(chain["gateway"], reason.instruction) == WITHDRAW_CHOICE


def recheck_legs(cfg: Config, reth: Reth, built: Built) -> None:
    """The block's legs are matched against Canton again (when RECHECK_AFTER seconds or more have passed since they were matched, which a proof takes), with the code that built them, just before the Advance is sent: a contract that its signer archived (or an allocation they
    withdrew) while the block was proven would make Canton refuse the whole Advance, and the refusal would be held against the block's transactions. A leg that has no Canton side
    now raises StaleLegs, and so does a leg that is found now on other contracts than the ones it was proven with (another request, terms or trade, another allocation, inputs that are
    no longer held): the proof is dropped and the block is built again. The parties of a leg whose own contracts changed are held back first, so that the rebuilt block leaves the
    leg out. What cannot be read says nothing: the Advance goes on as before, as the leg check does."""
    if not cfg.recheck_legs or not built.events or time.monotonic() - built.matched_at < RECHECK_AFTER:
        return
    chain, parent = built.chain, built.payload["parentHash"]
    try:
        canton = Canton(Ledger(cfg), chain, utcnow(), cfg.venues, used=lambda claim_id: claim_used(reth, chain, parent, claim_id),
                        lock_parts=twin_registry_reader(cfg.twin_registry_url) if cfg.twin_registry_url else None, derived_ids=not cfg.unlabelled_deposits,
                        contexts=ChoiceContexts(cfg.registries, cfg.registry_tokens) if cfg.registries else None, settle_margin=PROOF_MARGIN,   # as the check of the deposit's own deadline: a deposit that still outlives the Advance by that much goes
                        hosting=cfg.hosting, blame=cfg.blame,
                        expiry=ExpiryRules(cfg, ChoiceContexts(cfg.registries, cfg.registry_tokens)) if cfg.expiring else None)
        legs, missing = match_legs(canton, built.events, limits=False)
        skipped = {id(event) for event, _ in missing}   # the legs that were found again, with what the block was proven with
        later = [leg_seen(canton, leg) for leg in legs]
        earlier = [seen for event, seen in zip(built.events, built.seen) if id(event) not in skipped]
        held = {c["contractId"] for c in canton.holdings if c["owner"] == chain["gateway"] and not c.get("lock")} if any(seen.inputs for seen in earlier) else set()
    except (BuilderError, OSError, ValueError, http.client.HTTPException):
        return
    changed = [(was, now) for was, now in zip(earlier, later) if was[:3] != now[:3] or any(i not in held for i in was.inputs)]
    # A leg that is found again on other contracts is not the leg that was proven: the Advance would name contracts that are gone. The parties whose own contracts it was found on
    # are held back, so that the block built again does not prove the next spare of theirs (an id is no more than one contract's name; Daml allows a second request or terms for it).
    parties = sorted({p for was, now in changed if was.owned != now.owned for p in (*was.parties, *now.parties)})
    if parties and cfg.blame is not None:
        cfg.blame.hold(parties)
    gone = [(event, reason) for event, reason in missing if not isinstance(reason, Unread)]
    # A held deposit's sender is held for a take-back (by the choice that archived the transfer: Rome's own reject and an admin's update hold nobody) and for a transfer that ends.
    blamed = [(event, r) for event, r in gone if isinstance(r, HeldReason) and held_sender_blamed(Ledger(cfg), chain, r)]
    if cfg.blame is not None:
        cfg.blame.hold(sorted({r.sender for _, r in blamed}))
    taken_back = sorted({event.tx for event, r in blamed if r.kind == "gone"})   # a transfer that is gone and blamed was taken back by its sender
    if changed:
        was, now = changed[0]
        raise StaleLegs(f"a leg of block {built.n} is not the one that was proven: it used {', '.join(was.owned) or was.tag} and would now use {', '.join(now.owned) or now.tag}: the proof is dropped and the block is built again", taken_back)
    if gone:
        event, reason = gone[0]
        raise StaleLegs(f"a leg of block {built.n} has no Canton side now: {reason}: the proof is dropped and the block is built again", taken_back)


def prepare_submit(cfg: Config, reth: Reth, built: Built, proven: Proven, attempt: "Attempt", resend: int = 0) -> Submission:
    """The first half of the third stage, for the thread that owns reth, the journal and the files: writes the argument and the command to disk and
    the `submitted` line, and reads the traffic before. Nothing has been sent to Canton yet. A block whose earliest deposit expires within PROOF_MARGIN
    is refused first (StaleProof): a proof that came late must never carry an expired deposit to Canton. `resend`: the block is sent once more after a timeout; every check above is made again,
    and the command is a new one (`-r<resend>`) with a record and a begin offset of its own."""
    if built.deposit_deadline is not None and utcnow() + PROOF_MARGIN >= built.deposit_deadline:
        raise StaleProof(f"a deposit of block {built.n} can be settled until {built.deposit_deadline.isoformat()}, less than {PROOF_MARGIN.total_seconds():g} s from now: the proof is dropped and the block is built again")
    late = sorted({h.sender for h in built.held_legs if utcnow() + PROOF_MARGIN >= h.end})
    if late:   # the sender picks the transfer's end and may send the claim itself: a proof lost to it holds the sender
        if cfg.blame is not None:
            cfg.blame.hold(late)
        raise StaleProof(f"a held deposit's transfer of block {built.n} ends less than {PROOF_MARGIN.total_seconds():g} s from now: the proof is dropped and the block is built again")
    recheck_legs(cfg, reth, built)
    n, chain, block_hash, header, txs, legs = built.n, built.chain, built.block_hash, built.header, built.txs, built.legs
    argument = {"headerHex": header.hex(), "txsHex": "" if txs == EMPTY_LIST else txs.hex(), "proofHex": proven.proof,
                "gatewayAccountNodes": built.account_nodes, "gatewayStorageNodes": built.storage_nodes, "legs": legs}
    if proven.kind == "stark":   # only a STARK block: a PLONK block's argument is the one the packages before 0.9.0 take, and its proof is in `proofHex`
        argument["proofSha256"] = proven.sha256
    if built.extra_gateways:   # left out when none is registered, so that the argument is still the one the packages before 0.5.0 take
        argument["extraGateways"] = built.extra_gateways
    argument_text = json.dumps(argument)
    (built.work / "advance.json").write_text(argument_text)   # kept: the argument of the Advance, as it was sent
    command_id = f"ostia-{int(chain['chainId'])}-{n}-{block_hash[2:18]}-{attempt.seq}" + (f"-r{resend}" if resend else "")   # the same block hash and attempt give the same id; a send again is a command of its own
    report = {"number": n, "blockHash": block_hash, "legTransactions": built.leg_txs, "leftOut": built.left_out, "proveSeconds": proven.seconds,
              "commandId": command_id}
    if proven.kind == "stark":
        report["proofSha256"] = proven.sha256
    if built.lost:
        report["lostTransactions"] = built.lost
    if built.leg_parties:
        report["legParties"] = built.leg_parties
    if built.held_legs:   # for a timeout that names the admin of an instrument, which holds the instrument and not the senders
        report["heldLegs"] = held_legs_json(built)
    # The ledger end before the submit: the command's own completion, whenever it comes, is after it.
    begin = Ledger(cfg).end()
    if built.custody:   # on disk before the command is: whoever finds the commit afterwards (a restart too) runs the custody check, and until then Canton Coin withdrawals wait
        write_json_file(custody_check_path(cfg), {"commandId": command_id, "begin": begin, "number": n, "hash": block_hash, "gateway": chain["gateway"], "plan": built.custody, "submittedAt": time.time()})
    # The command is on disk before it is sent: a process killed during the submit, an interrupt or a failing disk then leave the record
    # that makes the next start wait for the command instead of rewinding a block that may commit. Only a definite answer clears it.
    resolve = {"number": n, "hash": block_hash, "commandId": command_id, "begin": begin, "submittedAt": time.time(), "genesis": genesis_hash(reth),
               **({"legParties": built.leg_parties} if built.leg_parties else {}), **({"heldLegs": held_legs_json(built)} if built.held_legs else {})}
    ref = {"run": attempt.journal.run_id, "attempt": attempt.seq} if attempt.journal is not None else {}   # as save_kept: an empty block has no kept file to say whose it is
    save_unresolved(cfg, {**resolve, **ref})
    attempt.event("submitted", command_id=command_id, argument_bytes=len(argument_text.encode()), **attempt.head_fields(), **pinned(cfg))
    # The participant's traffic is read around the Advance only for a block that is alone in flight: with another one, whose bytes are whose is not known.
    watch = attempt.journal is not None and attempt.in_flight == 0
    return Submission(n, built, proven, attempt, argument, command_id, report, resolve, begin, watch, read_traffic(cfg) if watch else None, resend)


def send_advance(cfg: Config, sub: Submission) -> Reply:
    """The middle of the third stage: sends the Advance and, when it got no usable answer, looks for the command's own completion. HTTP calls alone:
    this touches neither reth nor the journal and writes no file (it reads only the ledger token file), so it runs in a thread of its own."""
    reply = Reply()
    advancing = time.monotonic()
    try:
        reply.answer = Ledger(cfg).advance(sub.built.chain, sub.argument, sub.command_id, sub.built.disclosed)
    except urllib.error.HTTPError as e:
        with e:
            text = e.read().decode(errors="replace")
        reply.reason, reply.rejected, reply.not_taken = text[:600], definite_rejection(e.code, text), e.code in NEVER_TAKEN_CODES
        reply.timed_out = reply.rejected and confirmation_timeout(text)   # a proxy's or the API's own timeout page says nothing of the confirmations: the completion does
        reply.unresponsive = unresponsive_of_body(text) if reply.timed_out else None
        reply.reported = reply.timed_out and reported_in_body(text)
        reply.written = written_in_body(text)
    except (OSError, ValueError, http.client.HTTPException) as e:   # a dropped connection, a timeout, a reply that is not HTTP or not JSON: the reply is lost
        reply.reason = f"no usable reply from Canton: {e}"
        reply.not_taken = isinstance(e, ConnectionRefusedError) or isinstance(getattr(e, "reason", None), ConnectionRefusedError)
    reply.advance_seconds = round(time.monotonic() - advancing, 3)
    reply.answered_at = sub.attempt.now()   # when Canton answered: the reads below take time that is not part of the answer
    reply.traffic_after = read_traffic(cfg) if sub.watch else None
    if reply.reason is not None and not reply.rejected and not reply.not_taken:
        # No answer: the command may still commit, so neither Canton's head nor reth's own head says anything yet. Its own completion
        # does, and until that shows (or the window it can commit in has passed) nothing is built and reth stays where it is.
        try:
            reply.found = Ledger(cfg).completion(sub.command_id, sub.begin)
        except (OSError, ValueError, http.client.HTTPException) as e:
            reply.found, reply.reason = None, f"{reply.reason}; and the completion of the command could not be read ({e})"
    return reply


def settle_reply(cfg: Config, reth: Reth, sub: Submission, reply: Reply, unknown_pairs: list | None = None, tip: str | None = None,
                 after_commit=None, again=None) -> dict:
    """The last half of the third stage, for the thread that owns reth, the journal and the files. Settles the answer: commit (reth's safe and
    finalized move to the block, its head to `tip`, the newest block in flight, which is the block itself when it is alone), refusal or
    not taken (reth goes back to Canton's head and the transactions return to the pool), or unknown (nothing moves).
    `after_commit(reth)` runs once a commit is booked and its record is gone, before the paid traffic is read (a read that ends at the command's completion): the
    next block's Advance can go first. The `answered` line is written before that, so the attempt is closed before the next block's record
    replaces its record; the paid traffic of such a block follows on a `paid_traffic` line of its attempt.
    `again(timed_out, unresponsive, reported)` (the Pipeline's, with CZE_RESEND_AFTER_TIMEOUT): asked once Canton's failed answer is known and before anything moves; when it says yes the
    command is dropped from the record and the answer is {"committed": None, "resend": True}: reth, the pool and the files stay as they are and the caller sends the block again.
    The one more send, when Canton refuses it, is not believed before Canton's head is read: a head that is the block means it committed."""
    attempt, n, block_hash, head, chosen, legs = sub.attempt, sub.n, sub.built.block_hash, sub.built.head, sub.built.chosen, sub.built.legs + [x for g in sub.built.extra_gateways for x in g["legs"]]
    report, command_id, answer, reason, rejected, not_taken = sub.report, sub.command_id, reply.answer, reply.reason, reply.rejected, reply.not_taken
    timed_out, unresponsive, reported, written = reply.timed_out, reply.unresponsive, reply.reported, reply.written
    report["advanceSeconds"] = reply.advance_seconds
    traffic_before, traffic_after = sub.traffic_before, reply.traffic_after
    traffic = traffic_used(traffic_before, traffic_after)

    def answered(outcome: str, **more) -> None:
        attempt.event("answered", at=reply.answered_at, outcome=outcome, seconds=report["advanceSeconds"], traffic_bytes=traffic, traffic_before=traffic_before, traffic_after=traffic_after, **more)

    if reason is not None and not rejected and not not_taken:
        found = reply.found
        if found is None:
            if unknown_pairs is not None:
                unknown_pairs.extend(reth.imported)
            answered("unknown", reason=reason[:600])
            return {"committed": None, **report, "resolve": sub.resolve,
                    "reason": f"{reason}; the command has no completion yet, so it is not known whether the block committed",
                    "keptTransactions": [t["hash"] for t in chosen]}
        if found["committed"]:
            answer, reason = found, None   # it committed: the rest is as after a normal answer
        else:
            reason = f"{reason}; {found['reason']}"
            timed_out = timed_out or confirmation_timeout(found["reason"])
            unresponsive = unresponsive or found.get("unresponsive")
            reported = reported or bool(found.get("reportedByParticipant"))
            written = written or bool(found.get("reportedByParticipant"))
    if reason is not None and sub.resend and (Ledger(cfg).head()["headHash"].lower().removeprefix("0x") == block_hash.lower().removeprefix("0x")):
        # the block is Canton's head, whatever the refusal of this command says (the contract it names is gone because the block is in): it committed, and nothing moves below it
        answer, reason = {"updateId": None, "completionOffset": None}, None
    if reason is not None and not not_taken and again is not None and again(timed_out, unresponsive, reported):
        clear_unresolved(cfg)    # a definite answer, as below: the command cannot commit any more
        custody_check_path(cfg).unlink(missing_ok=True)
        attempt.event("resent", number=n, command_id=command_id, via="completion" if reply.found is not None else "answer", cause=timeout_code(reason))
        return {"committed": None, "resend": True, **report}
    if reason is not None:   # Canton refused the command (its own answer, or its failed completion), or it never reached the service: not committed
        clear_unresolved(cfg)    # a definite answer: the command cannot commit any more
        custody_check_path(cfg).unlink(missing_ok=True)   # and nothing was taken out of custody: no check
        rewind_error = None
        try:
            reth.forkchoice(head, head, head)
        except Exception as rewind:   # Canton's answer is the one to report; the failed move back rides along as rewindError
            rewind_error = str(rewind) if isinstance(rewind, BuilderError) else f"{type(rewind).__name__}: {rewind}"
        put_back_lost = []
        if not rewind_error:   # after a failed move back reth's head is still this block, which would "have" every transaction (nonce too low):
            try:              # they stay in reth.imported and in the saved copy for the next start's recover_saved, which moves reth back first
                put_back_lost = put_back(reth, n)
            except Exception as again:
                rewind_error = str(again) if isinstance(again, BuilderError) else f"{type(again).__name__}: {again}"
        if put_back_lost:
            report["lostTransactions"] = [*report.get("lostTransactions", []), *put_back_lost]
        if rewind_error:
            report["rewindError"] = rewind_error
        # A failure on a confirmation timeout is a refusal when the block carried a leg of a party outside the chain's own: that party's participant did not
        # confirm, and it is blamed (Producer.timeout). With no such leg the timeout is the operator's own participant's and stays a failure that nobody is blamed for.
        # A definite rejection that names the timeout is the same: with no such leg it is not a refusal (the step counts a failure and nobody is held back).
        if timed_out:
            rejected = bool(report.get("legParties"))
        refused = held_refusals(cfg, sub.built, reason, written) if sub.built.held_legs else []   # what became of the held-deposit legs the refusal names
        taken_back = sorted({h.tx for h in sub.built.held_legs if any(r["instruction"] == h.instruction and r["kind"] == "withdrawn" for r in refused)})
        answered("refused" if rejected else "not_taken", reason=reason[:600], **({"held_taken_back": taken_back} if taken_back else {}))
        return {"committed": False, "rejected": rejected, **report, "reason": reason, "keptTransactions": [t["hash"] for t in chosen],
                **({"timedOut": True, "timeoutCode": timeout_code(reason), **({"unresponsive": unresponsive} if unresponsive else {}), **({"reportedByParticipant": True} if reported else {})} if timed_out else {}),
                **(gateway_evidence(cfg, sub) if GATEWAY_REFUSAL.search(reason) else {}),   # the entries the block carried and the registry as Canton holds it now, to tell a race from a forged sentence
                **({"chainContract": sub.built.chain["contractId"]} if "CONTRACT_NOT_FOUND" in reason else {}),   # which contract is gone: the Advance's own chain contract, or another
                **({"contractParties": parties} if "CONTRACT_NOT_FOUND" in reason and (parties := named_leg_parties(sub.built, reason)) else {}),   # another: the parties of the legs whose contract it is
                **({"heldRefusals": refused} if refused else {})}
    # Committed. After a lost reply the update id and offset are not known: null.
    report.update(updateId=answer.get("updateId"), completionOffset=answer.get("completionOffset"))
    # No traffic state is configured to measure from (a participant on the Canton Network has none): what the completion says it paid. With a state
    # configured and this block's delta unknown, traffic stays null: one run does not mix two measures.
    paid = traffic is None and not cfg.traffic_url and command_id and type(report["completionOffset"]) is int
    late = bool(paid and after_commit is not None)   # the read waits for the next block's Advance to start
    if paid and not late:
        traffic = Ledger(cfg).paid_traffic(command_id, report["completionOffset"])
    if traffic is not None:
        report["trafficBytes"] = traffic
    answered("committed", update_id=report["updateId"], completion_offset=report["completionOffset"])   # the attempt's last line, before the next block's record can replace this one's
    reth.imported = []   # Canton committed them: never send them to the pool again
    reth.forkchoice(tip or block_hash, block_hash, block_hash)
    attempt.event("final_seen", number=n)
    clear_saved(cfg, n)
    clear_unresolved(cfg)   # last: should reth's move above fail, the record stays and the next start settles the block as committed
    if after_commit is not None:
        after_commit(reth)
    if sub.built.custody:   # a Canton Coin withdrawal: custody must have fallen by exactly what it took out
        report["custodyCheck"] = check_after_commit(cfg, command_id, report["completionOffset"], report["updateId"])
    if late:
        traffic = Ledger(cfg).paid_traffic(command_id, report["completionOffset"])
        if traffic is not None:
            report["trafficBytes"] = traffic
            attempt.event("paid_traffic", traffic_bytes=traffic)
    if cfg.shadow is not None and sub.proven.kind == "plonk":   # after the commit is booked: the shadow is never in a block's path, and a fault of it is the shadow's
        try:
            cfg.shadow.committed(shadow_staged(sub.built))
        except Exception as e:
            print(f"shadow: block {n} not offered: {type(e).__name__}: {bounded_text(e)}", file=sys.stderr, flush=True)
    return {"committed": True, **report, "transactions": [t["hash"] for t in chosen], "legs": len(legs)}


def shadow_staged(built: Built) -> dict:
    """What the shadow job needs of a committed block: its input file, the header and transactions as `Advance` carries them, and the committed block's
    own facts, which the scratch sidecar's answer must repeat."""
    p = built.payload
    expect = {"blockHash": built.block_hash, "parent": p["parentHash"], "number": int(p["blockNumber"], 16), "timestamp": int(p["timestamp"], 16),
              "gasLimit": int(p["gasLimit"], 16), "gasUsed": int(p["gasUsed"], 16), "txCount": len(p["transactions"]), "stateRoot": p.get("stateRoot")}
    return {"number": built.n, "block_hash": built.block_hash, "input": built.attempt_dir / "input.bin", "header_hex": built.header.hex(),
            "txs_hex": "" if built.txs == EMPTY_LIST else built.txs.hex(), "expect": expect}


def submit(cfg: Config, reth: Reth, built: Built, proven: Proven, unknown_pairs: list | None = None, attempt: "Attempt | None" = None,
           tip: str | None = None) -> dict:
    """Stage three, in one thread: prepare, send, settle (see those)."""
    sub = prepare_submit(cfg, reth, built, proven, attempt or Attempt(None, 1))
    return settle_reply(cfg, reth, sub, send_advance(cfg, sub), unknown_pairs, tip)


def _build(cfg: Config, reth: Reth, chain: dict, head: str, exclude: set, prove_empty: bool = True, unknown_pairs: list | None = None,
           lost: list | None = None, attempt: "Attempt | None" = None) -> dict:
    """One block through the three stages: build, prove, submit."""
    attempt = attempt or Attempt(None, 1)
    built = build(cfg, reth, chain, head, exclude, prove_empty, lost, attempt)
    if isinstance(built, dict):   # skipped: nothing to prove or submit
        return built
    return submit(cfg, reth, built, prove(cfg, built, attempt), unknown_pairs, attempt)


PUBLIC_AT = 832   # the proof (768), the program key (32) and the release root (32) come before the public values


def committed_hash(proof: str) -> str | None:
    """The block hash a wrapped proof's public values commit to (the layout the sidecar accepts: 64 slots of 8 bytes, each a 4-byte word and
    four zero bytes; the words together are 0x20, the 32-byte hash and zeros), or None when they do not have that layout."""
    public = bytes.fromhex(proof)[PUBLIC_AT:]
    words = bytearray()
    for slot in range(64):
        chunk = public[slot * 8:slot * 8 + 8]
        if len(chunk) != 8 or any(chunk[4:]):
            return None
        words += chunk[:4]
    if words[0] != 0x20 or any(words[33:]):
        return None
    return "0x" + bytes(words[1:33]).hex()


NEVER_TAKEN_CODES = (401, 403, 429)   # the token, or back-pressure, refused the call before the participant took the command: no completion will ever come


def definite_rejection(code: int, body: str) -> bool:
    """Whether an HTTP error from submit-and-wait is Canton rejecting the command (a 4xx that carries an error code). A 5xx, a 408
    or an answer with no error code is the service failing: the block may be fine and its completion says. A 429 (back-pressure), a 401 or 403
    (token) is no rejection of the command either, but the command was not taken (see NEVER_TAKEN_CODES). A command id
    that Canton already knows (DUPLICATE_COMMAND: committed or in progress; SUBMISSION_ALREADY_IN_FLIGHT) is no refusal either: the same
    command is, or may be, committed, and its own completion says which."""
    if not 400 <= code < 500 or code in (401, 403, 408, 429):
        return False
    try:
        error = json.loads(body).get("code")
    except (ValueError, AttributeError):
        return False
    return isinstance(error, str) and error not in ("DUPLICATE_COMMAND", "SUBMISSION_ALREADY_IN_FLIGHT")


def move_aside(path: Path, label: str) -> Path:
    """Moves `path` to a name of its own, `<name>.<label>-<time>` (with a counter when that name is taken), and never over a file that is
    there: the file is linked to the new name, which fails when the name exists, and only then is the old name removed."""
    stamp = time.time_ns()
    for i in itertools.count():
        aside = path.with_name(f"{path.name}.{label}-{stamp}" + (f"-{i}" if i else ""))
        try:
            os.link(path, aside)
        except FileExistsError:
            continue
        path.unlink()
        return aside


def read_saved_entries(cfg: Config) -> list | None:
    """The entries of the kept file, checked, or None when there is no file. Raises when the file cannot be read (it stays where it is) or
    is damaged (it is moved aside to a name of its own, never over an earlier copy)."""
    path = saved_path(cfg)
    try:
        return load_saved(path)
    except OSError as e:
        raise BuilderError(f"cannot read {path}: {e}") from e
    except ValueError as e:
        try:
            aside = move_aside(path, "unreadable")
        except OSError as oe:   # it stays where it is, whole
            raise BuilderError(f"{path} could not be read ({e}) and could not be moved aside: {oe}") from oe
        raise BuilderError(f"{path} could not be read ({e}); it was moved to {aside.name}") from e


def read_saved_or_none(cfg: Config) -> list:
    """The entries of the kept file for a settle that needs them before it moves reth: [] when there is no file, or when a damaged one was
    moved aside (what was given is all there is). A file that exists and cannot be read raises: it is not removed, and nothing is moved
    until it can be read."""
    try:
        return read_saved_entries(cfg) or []
    except BuilderError:
        if saved_path(cfg).exists():
            raise
        return []


def read_saved(cfg: Config) -> list | None:
    """The (hash, raw transaction) pairs saved for the blocks being made, in the order they were kept, or None when there is no file.
    Raises when the file is unreadable."""
    entries = read_saved_entries(cfg)
    return None if entries is None else [(e["hash"], e["raw"]) for e in entries]


def attempt_refs(entries: list, skip: tuple | None = None) -> list:
    """The attempts (run and attempt number) the entries name, each once, in the order of the entries, without `skip`."""
    refs = []
    for e in entries:
        ref = (e["run"], e["attempt"]) if isinstance(e.get("run"), str) and type(e.get("attempt")) is int else None
        if ref and ref != skip and ref not in refs:
            refs.append(ref)
    return refs


def builder_now() -> float:
    """The builder's clock, epoch seconds; the window of an unknown outcome starts on it."""
    return time.time()


def in_block_order(entries: list, default: int) -> list:
    """The kept entries by block number, each block's own order kept; an entry with no number (an older file) counts as block `default`."""
    return sorted(entries, key=lambda e: e["number"] if isinstance(e.get("number"), int) else default)


def resolve_unknown(cfg: Config, u: dict, pairs: list, close=None, keep=None) -> tuple:
    """Settles an Advance whose answer did not arrive, by its own command id. Reads the builder user's completions from the ledger end
    recorded before the submit. A completion that succeeded: the block committed, reth's head is made final. One that failed: it did not
    commit, reth goes back to Canton's head and the block's transactions are sent to its pool again. No completion: Canton's head says
    committed when it is this block's hash (it cannot be anything else then). Otherwise the command may still commit, and `Unresolved` is
    raised, until the read has reached an OffsetCheckpoint whose record time is at or past `u["since"]` + cfg.resolve_seconds: that is
    Canton's own time, so a participant that lags or reconnects after it confirmed the command cannot commit it later by our clock being
    ahead. Then it is settled as not committed and the head is where reth goes, unless Canton's time is more than 30 s ahead of the builder's
    clock: that is a skew, the window cannot be judged, and `Unresolved` names it. Raises too while the head cannot be read. Returns
    (committed, the transactions reth refused, how it was settled, {"updateId", "completionOffset"} when known).
    Several blocks can be kept at once. Committed: reth's head stays at `u["tip"]` when there is one (else the block), the block is
    final, and only its entries go from the kept file; the blocks above it are for `recover_saved` to send again. Not committed: the
    whole kept file is sent in block order after `pairs`, the attempts of the other blocks are given to `close` (their records are
    closed), and then the file is cleared. With `u["parent"]` (the block this one was built on, which the caller saw committed), a head that is
    not that block moves nothing and raises `HeadMismatch`: reth never goes below a block that committed.
    `keep(found, how, chain)` (the Pipeline's, with CZE_RESEND_AFTER_TIMEOUT): asked once the command is known not to have committed, with its failed completion (None: the window passed),
    how it was settled and the chain contract as Canton shows it, before reth moves. When it says yes the record is dropped and nothing else moves or clears: the result is
    (False, [], how, {"resend": True}) and the caller sends the block again."""
    bound = u["since"] + cfg.resolve_seconds
    with connect(cfg.ws_url, max_size=None) as ws:
        reth = Reth(cfg, ws)
        check_chain(reth, u)
        try:
            found, reached = Ledger(cfg).completion_and_time(u["commandId"], u["begin"])
        except (OSError, ValueError, http.client.HTTPException) as e:
            found, reached, unread = None, None, e   # the head can still show the block
        else:
            unread = None
        if found is not None and found["committed"]:
            committed, how = True, "completion"
        else:
            chain = Ledger(cfg).head()
            head = "0x" + chain["headHash"]
            committed = head == u["hash"]
            how = "completion" if found else "head" if committed else "window"
            if found is None and not committed and (reached is None or reached < bound):
                if unread is not None:
                    raise Unresolved(f"the completion of command {u['commandId']} cannot be read yet: {unread}")
                raise Unresolved(f"command {u['commandId']} has no completion yet and Canton's time has not passed the last moment it can commit")
            if found is None and not committed and reached > builder_now() + SKEW_SECONDS:
                raise Unresolved(f"command {u['commandId']} has no completion, and Canton's clock is ahead of the builder's by {reached - builder_now():.0f} s "
                                 f"(more than {SKEW_SECONDS:g}): the window cannot be judged until the clocks agree, so it is not settled as not committed")
        if committed:
            reth.forkchoice(u.get("tip") or u["hash"], u["hash"], u["hash"])
            clear_saved(cfg, u["number"] if isinstance(u.get("number"), int) else None)
            clear_unresolved(cfg)
            done = found if found is not None and found["committed"] else None   # a failed completion has no update id: the block is in because Canton's head is it
            return True, [], how, {"updateId": done and done["updateId"], "completionOffset": done and done["completionOffset"]}
        if u.get("parent") and head.lower() != u["parent"].lower():
            back = u["number"] - 1 if isinstance(u.get("number"), int) else "?"
            raise HeadMismatch(f"Canton's head is block {chain['headNumber']} ({head[2:]}), not block {back} ({u['parent'][2:]}), the block reth goes back to", head[2:])
        if keep is not None and keep(found, how, chain):
            clear_unresolved(cfg)   # the command cannot commit any more; the kept file and reth stay, for the block that is sent again and the blocks above it
            return False, [], how, {"resend": True}
        kept = read_saved_or_none(cfg)   # before reth moves: a file that cannot be read stays, and the loop backs off
        number = u["number"] if isinstance(u.get("number"), int) else 0
        kept = in_block_order(kept, number)
        in_file = {e["hash"] for e in kept}
        union = [*(p for p in pairs if p[0] not in in_file), *((e["hash"], e["raw"]) for e in kept)]   # what was given and the file lacks goes first
        reth.forkchoice(head, head, head)
        lost = resend(reth, union)
        if close is not None:
            close(attempt_refs(kept, skip=(u.get("attempt_run") or u.get("run"), u.get("attempt"))))   # closed before the file that names them goes
        clear_saved(cfg)
        clear_unresolved(cfg)
        # Only a failed completion with MEDIATOR_SAYS_TX_TIMED_OUT or LOCAL_VERDICT_TIMEOUT sets `timedOut`, which lets the loop blame the parties of the command's
        # legs (Producer.settle_unknown). No completion for the whole window is a plain failure that nobody is blamed for. The record carries `legParties` whenever the block had a leg of a party
        # outside the chain's own; settle_unknown ignores them without `timedOut`.
        timed = found is not None and confirmation_timeout(found.get("reason"))
        return False, lost, how, {"timedOut": True, "timeoutCode": timeout_code(found["reason"]), **({"unresponsive": found["unresponsive"]} if found.get("unresponsive") else {}),
                              **({"reportedByParticipant": True} if found.get("reportedByParticipant") else {})} if timed else {}


def recover_saved(cfg: Config, wait=None, close=None, canton_head: dict | None = None) -> dict | None:
    """After a crash or a restart in the middle of a block: reth goes to Canton's head, and the transactions that block was made from
    (saved before the block was) are sent to reth's pool again. Whether Canton took the block does not matter: a transaction of a
    committed block has a used nonce, and reth says so. An Advance with no answer comes first: it is settled by its command id (and
    raises `Unresolved` while it cannot be), because Canton's head says nothing until the command can no longer commit. Returns
    None when nothing was saved and nothing settled, else {"recovered": how many, "lostTransactions": [{transaction, error}]} for the
    ones reth refused for another reason, and "settled": {"number", "blockHash", "commandId", "committed", "resolved", ...} when an earlier
    block's command was settled here. `canton_head`: the head the caller has read and checked already (what `Ledger.head()` answers); it is used
    instead of a new read, unless a command was settled here, which may have moved the head."""
    u = load_unresolved(cfg)
    settled = None
    while u:   # with `wait` (the `once` command) this waits for the command; without it (the loop) it raises and the loop tries again
        try:
            pairs = [(e["hash"], e["raw"]) for e in read_saved_or_none(cfg)]   # damaged and moved aside: the command is settled all the same; unreadable: it stays and this raises
            committed, lost, how, info = resolve_unknown(cfg, {**u, "since": u["submittedAt"], "tip": None}, pairs, close)
            settled = {"number": u.get("number"), "blockHash": u["hash"], "commandId": u["commandId"], "committed": committed, "resolved": how, **info}
            settled["lostTransactions"] = lost
            break
        except Unresolved:
            if wait is None:
                raise
            wait(2)
    entries = read_saved_entries(cfg)
    if entries is not None:
        entries = in_block_order(entries, 0)
    if entries is None:
        return {"recovered": 0, "lostTransactions": settled.pop("lostTransactions", []), "settled": settled} if settled else None
    pairs = [(e["hash"], e["raw"]) for e in entries]
    with connect(cfg.ws_url, max_size=None) as ws:
        reth = Reth(cfg, ws)
        head = "0x" + (canton_head if canton_head is not None and not settled else Ledger(cfg).head())["headHash"]
        reth.forkchoice(head, head, head)
        lost = resend(reth, pairs)
    refs = attempt_refs(entries)
    if close is not None:
        close(refs)   # every abandoned attempt is closed before the file that names them is cleared
    clear_saved(cfg)
    out = {"recovered": len(pairs), "lostTransactions": lost, "attempts": [{"run": r, "attempt": a} for r, a in refs]}
    if settled:
        out["lostTransactions"] = [*settled.pop("lostTransactions", []), *lost]
        out["settled"] = settled
    return out


@contextlib.contextmanager
def work_lock(work_dir: str):
    """One builder per work folder: two would both move the same reth and race with their blocks."""
    Path(work_dir).mkdir(parents=True, exist_ok=True)
    with open(Path(work_dir) / "builder.lock", "w") as f:
        try:
            fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError as e:
            raise BuilderError(f"another builder is running with the work folder {work_dir} (it holds builder.lock); only one may drive a reth") from e
        yield


def pinned(cfg: Config) -> dict:
    """The journal field that names the package version Advance is pinned to; nothing when it is not pinned."""
    return {"package_id": cfg.package_id} if cfg.package_id else {}


def target_for(cfg: Config, cap: int) -> "int | None":
    """The gas limit to ask reth for in a block's attributes: --target-gas-limit, or the chain's gasCap if that is lower (a header over the cap
    is refused by check_built, so a larger ask would stop the chain). None when no target was set."""
    return min(cfg.target_gas_limit, cap) if cfg.target_gas_limit else None


def budget_for(cfg: Config, cap: int, parent_limit: int) -> int:
    """The gas limit of the block reth will build, as far as the builder can tell: the budget its transactions are chosen under. With no target
    it is the parent's limit, held at the cap, as it always was. With a target, reth moves the limit toward it by at most parent // 1024 - 1
    a block, so when the target is under the parent's limit (a soft brake) the child's limit is a little lower than the parent's, and the
    gas limits of a block packed by gas limits must fit under that."""
    budget = min(cap, parent_limit)
    target = target_for(cfg, cap)
    if target is None:
        return budget
    return min(budget, max(target, parent_limit - max(parent_limit // 1024 - 1, 0)))


def targeting(cfg: Config, cap: int) -> dict:
    """The journal fields of a block's target: what was sent, and, when the chain's cap held it down, what was asked. Nothing when none is set."""
    target = target_for(cfg, cap)
    if target is None:
        return {}
    return {"target_gas_limit": target, **({"target_gas_limit_asked": cfg.target_gas_limit, "target_gas_limit_clamped_to_cap": True} if target < cfg.target_gas_limit else {})}


def check_package_id(value: str) -> str:
    """A package id is the SHA-256 of its package, in 64 hex digits."""
    if not re.fullmatch(r"[0-9a-f]{64}", value):
        raise BuilderError("bad arguments: --package-id must be a package id: 64 lowercase hex digits")
    return value


def registry_token(path: str) -> str:
    """The bearer token in the file, read now (a token that is renewed in its file needs no restart); a file that cannot be read or does not hold one token
    is a NoCantonSide, which leaves the leg out, never a failed build. The token is never printed."""
    try:
        token = Path(path).read_text().strip()
    except (OSError, ValueError) as e:
        raise NoCantonSide("the token registry's token cannot be read") from e
    if not token or any(c in token for c in "\r\n\0"):
        raise NoCantonSide("the token registry's token file does not hold one token")
    return token


def on_this_machine(url) -> bool:
    """Whether a registry URL's host is this machine: localhost, 127.0.0.1 or ::1, or a name under .localhost (RFC 6761) whose every address is loopback.
    A name that does not resolve, or resolves to any other address, is not."""
    host = url.hostname
    if host in ("localhost", "127.0.0.1", "::1"):
        return True
    if not host or not host.endswith(".localhost"):
        return False
    try:
        found = {a[4][0] for a in socket.getaddrinfo(host, url.port or 80)}
        return bool(found) and all(is_loopback_address(a) for a in found)
    except (OSError, ValueError):
        return False


def read_registry_tokens(items, registries: dict) -> dict:
    """{admin: token file} from `ADMIN=FILE` items, each for an admin that has a registry that is https or on this machine (a token is not sent in the
    clear); the file is checked to hold one token now, and read again for each request. The token is never printed."""
    found = {}
    for item in items:
        admin, _, path = item.strip().partition("=")
        if admin not in registries:
            raise BuilderError(f"a registry token for {admin}, which has no token registry (--registry)")
        url = urllib.parse.urlsplit(registries[admin])
        if url.scheme != "https" and not on_this_machine(url):
            raise BuilderError(f"a registry token for {admin}, whose token registry is not https (a token is not sent in the clear, except to this machine)")
        try:
            registry_token(path)
        except NoCantonSide as e:
            raise BuilderError(f"the registry token file {path} must hold one token that can be read") from e
        found[admin] = path
    return found


def read_disclosed(path: str) -> list:
    try:
        found = json.loads(Path(path).read_text())
    except (OSError, ValueError) as e:
        raise BuilderError(f"cannot read the disclosed contracts {path}: {e}") from e
    if not isinstance(found, list) or not all(isinstance(c, dict) for c in found):
        raise BuilderError(f"the disclosed contracts {path} must be a JSON list of objects")
    return found


# ---- the loop --------------------------------------------------------------------------------------------------

STATUS_TICK_SECONDS = 5.0   # how often the status file is rewritten while a block is in flight
STATUS_STALL_SECONDS = 300.0   # the ticker stops refreshing when the loop itself has written nothing for this long: a stuck step must show
BACKOFF_CAP = 30.0    # the longest pause after a failed or refused block, in seconds
RECHECK_BASE = 2.0    # how soon a pool that held nothing includable is looked at again, and the least between two looks
KEEP_ATTEMPTS = 3     # the newest attempt folders of a block that are kept (the failed ones are what an operator looks at)
KEEP_BLOCKS = 10      # the work folders of this many of the newest committed blocks are kept
MIN_IDLE_MS = 50


def pool_pending(cfg: Config) -> int:
    """How many transactions reth's pool holds that could go into the next block (`txpool_status`'s pending count)."""
    with connect(cfg.ws_url, max_size=None) as ws:
        return int(Reth(cfg, ws).call("txpool_status", [])["pending"], 16)


def prune_work(work_dir: str, number: int, keep: int = KEEP_BLOCKS) -> None:
    """Removes the work folders of committed blocks more than `keep` behind `number`. A folder of a block that was not committed has a
    higher number and is made again by the next try."""
    try:
        names = os.listdir(work_dir)
    except OSError:
        return
    for name in names:
        found = re.fullmatch(r"block-(\d+)", name)
        if found and int(found[1]) <= number - keep:
            shutil.rmtree(Path(work_dir) / name, ignore_errors=True)


def failure_kind(e: BaseException) -> str:
    """What failed, in one fixed word, for the status file: the explorer shows a fixed sentence for it and never the text of the error."""
    if isinstance(e, InputToolError) or isinstance(e.__cause__, InputToolError):
        return "input_tool"
    if isinstance(e, ProvingError):
        return "proof"
    if isinstance(e, HeadMismatch):
        return "head"
    return "other"


def failure_report(e: Exception, number: int | None = None) -> dict:
    report = {"committed": False, "kind": failure_kind(e), "error": str(e) if isinstance(e, BuilderError) else f"{type(e).__name__}: {e}"}
    if number is not None:
        report["number"] = number
    if getattr(e, "lost_transactions", None):
        report["lostTransactions"] = e.lost_transactions
    if getattr(e, "rewind_error", None):   # moving reth back after the failure failed too: the original stays in "error"
        report["rewindError"] = e.rewind_error
    return report


def read_traffic(cfg: Config) -> dict | None:
    """The builder's participant's traffic state, or None (see journal.read_traffic). The headers are looked up inside its guard."""
    return journal_read_traffic(cfg.traffic_url, lambda: Ledger(cfg).auth)


def check_strategy(*args, **kw) -> None:
    """Refuses a setting that cannot keep up or that this producer cannot do, and says why (journal.check_settings)."""
    try:
        check_settings(*args, **kw)
    except ValueError as e:
        raise BuilderError(str(e)) from e


class Producer:
    """Makes a block whenever the pool has transactions that can go in (and, if asked, every so often when it has none), one block at a
    time, each by `build_block`, the code `once` runs. See README.md, "Running it all the time"."""

    fatal: str | None = None   # why the producer ended on its own (only `Pipeline` has such a fault)

    def __init__(self, cfg: Config, stop: threading.Event, idle: float = 0.5, empty_every: float = 0, status_file: str | None = None,
                 cooldown: float = 600, emit=None, clock=time.time, build=build_block, pending=pool_pending,
                 resolve=resolve_unknown, recover=recover_saved, wait=None, gather_ms: float = 0, journal: Journal | None = None, test: bool = False,
                 source_commit: str = "unknown", status_tick: float = STATUS_TICK_SECONDS,
                 status_stall: float = STATUS_STALL_SECONDS, max_in_flight: int = 1, no_blame_limit: int = 3):
        self.cfg, self.stop, self.idle, self.empty_every, self.cooldown = cfg, stop, idle, empty_every, cooldown
        self.no_blame_limit = no_blame_limit
        self.gather_ms = gather_ms
        self.journal = journal or Journal(Path(cfg.work_dir) / "journal", clock=clock)
        self.source_commit = source_commit
        self.settings = {"strategy": "on_demand", "gather_ms": gather_ms, "heartbeat_seconds": empty_every, "max_in_flight": max_in_flight,
                         "idle_ms": round(idle * 1000), "exclude_cooldown_seconds": cooldown, "timeout_no_blame_limit": no_blame_limit, "test": test, "traffic_read": bool(cfg.traffic_url),
                         **({"target_gas_limit": cfg.target_gas_limit} if cfg.target_gas_limit else {}),
                         **({"receipts": True} if cfg.receipts else {}),
                         **({"stark_from": cfg.stark_from} if cfg.stark_from is not None else {}),
                         **({"pause_at": cfg.pause_at} if cfg.pause_at is not None else {}),
                         **({"archive": True, "proof_pushes": len(cfg.proof_push_urls)} if cfg.archive_put_cmd else {}),
                         **({"stark_provers": [p.name for p in cfg.stark_pool.provers], "stark_prove_timeout_seconds": cfg.stark_pool.timeout} if cfg.stark_pool else {}),
                         **({"shadow": {"prover": cfg.shadow.prover.name, "every": cfg.shadow.every, "active": cfg.shadow.stark_from is None}} if cfg.shadow else {}),
                         **({"held_deposits": True} if cfg.held_deposits else {}),
                         **({"payout_offers": True} if cfg.payout_offers else {}),
                         **({"expiring_instruments": list(cfg.expiring), "custody_floor_days": cfg.custody_floor_days, "custody_due_days": cfg.custody_due_days,
                             "custody_alert_days": cfg.custody_alert_days, "max_transfer_inputs": cfg.max_transfer_inputs} if cfg.expiring else {}),
                         **({"provers": [p.name for p in cfg.pool.provers], "prove_timeout_seconds": cfg.pool.timeout} if cfg.pool and cfg.pool.managed else {})}
        self.status_tick, self.status_stall = status_tick, status_stall
        self.status_lock = threading.Lock()   # the loop's and the ticker's writes of the status file never interleave
        self.status_last = None               # what the loop last wrote: the ticker repeats it with a fresh updatedAt
        self.status_final = False             # the last write was made: the ticker writes no more
        self.status_warned = False            # the "cannot write" line is printed once
        self.ticker_warned = False            # so is the line for any other failure of the ticker
        self.attempt_seq = 0
        self.attempt = None               # the Attempt whose lines the block now being made writes
        self.pool_sampled = None          # (the time, the count) of the last `pool` line
        self.waiting_since = None         # when the pool first held a transaction that no block has been cut for
        self.pause = 0.0                  # how long the loop waits at most before it looks again: the end of a gather
        self.last_trigger = None
        self.status_file = status_file or str(Path(cfg.work_dir) / "status.json")
        self._emit = emit or (lambda report: print(json.dumps(report), flush=True))
        self.clock, self.build, self.pending, self.resolve, self.recover, self.wait = clock, build, pending, resolve, recover, wait or stop.wait
        self.excluded: dict = {}          # transaction hash -> the time its cool-down ends
        self.previous_kept: set = set()   # the transactions of the last block Canton refused, when it was the one before
        self.limit_kept: set = set()      # the transactions of the last block Canton refused for the legs pause or a quota ...
        self.gateways_named: set = set()  # the gateway addresses that registry-race refusals named since the last commit: a real race cannot name one twice
        self.limit_legs: set = set()      # ... and its leg transactions: a second such refusal that carries one of them again is theirs
        self.suspects: list = []          # transactions that were in two refused blocks together: tried one block each before any is left out
        self.blame = PartyBlame(cooldown, clock)   # the parties of legs held back after a block failed on a confirmation timeout (the builder reads it through cfg)
        cfg.blame = self.blame
        self.probe = None                 # the suspect the next block may hold
        self.held = None                  # the pool holds nothing that can go in: {"count", "last", "next", "delay"}
        self.pool_was_empty = True        # the last look at the pool found it empty (or there has been none): a gather starts only then
        self.snapshot = 0                 # how many transactions the pool held when the block now being made was decided on
        self.proof_kept: set = set()      # the transactions of the last block the input tool or the prover failed on, when it was the one before
        self.hunt = None                  # looking for the transaction that cannot be proven: {"live", "probe", "parked"}
        self.excluded_why: dict = {}      # transaction hash -> why it is held back, for the ones held back because they could not be proven
        self.convictions: dict = {}       # transaction hash -> how many times it was held back as unprovable: each time the cool-down doubles
        self.passes = 0                   # blocks that passed the input tool and the prover: the proof that the service works
        self.mark = 0                     # `passes` when the failures now being counted began
        self.control = None               # a conviction waiting for a block without the candidates to pass the prover: {"tx", "why"}
        self.pause_released = False       # --pause-at: the release file has been seen: no more look for it
        self.paused: dict | None = None   # --pause-at: {"at", "release"} while the producer holds back the block numbered `at`
        self.reported_left = set()        # the left-out transactions the last "skipped" line named
        self.unresolved = None            # the block whose outcome was not known: {"number", "hash", "pairs"}
        self.lost: list = []              # transactions that could not be put back in reth's pool after such a block
        self.custody: dict = {}           # instrument admin -> its custody row as last read (the status file's `custody`), for --expiring-instrument
        self.custody_read = None          # when the rows were last read (or tried); None: not yet
        self.custody_dirty = False        # a block with legs committed since: the rows are read again at the next step
        self.custody_retry_at = 0.0       # a kept custody check that could not be settled is not tried again before this time
        self.custody_warned = False       # the "cannot read" line is printed once until a read works
        self.open: dict | None = None     # the status file's `open` as last read (open_rows); None: not yet
        self.open_read = None             # when it was last read (or tried); None: not yet
        self.open_dirty = False           # a block with legs committed since: it is read again at the next step
        self.open_warned = False          # the "cannot read" line is printed once until a read works
        self.pool_kind: tuple | None = None   # (`pool_marker`, the kind of the next block) as last read with nothing in flight; see `next_pool`
        self.started = self.last_block_at = self.last_written = self.clock()
        self.committed = self.refused = self.unknown = self.failures = self.refusals_in_row = 0
        self.last_committed = self.last_error = None
        self.timed, self.prove_total, self.advance_total = 0, 0.0, 0.0

    def next_number(self) -> int:
        """The number of the block that would be cut next: Canton's head plus one."""
        return int(Ledger(self.cfg).head()["headNumber"]) + 1

    def pause_hold(self) -> str | None:
        """--pause-at N: why no block is cut now, or None. No block numbered N or above is cut (so none is sent) until the release file
        `pause-at-<N>.release` is in the work folder; blocks below N go on as usual. Once the file is seen the pause is over for good."""
        n = self.cfg.pause_at
        if n is None or self.pause_released:
            return None
        release = Path(self.cfg.work_dir) / f"pause-at-{n}.release"
        if release.exists():
            self.pause_released, self.paused = True, None
            self.journal.event("pause_released", number=n)
            return None
        if self.next_number() < n:
            return None
        if self.paused is None:
            self.paused = {"at": n, "release": str(release)}
            self.journal.event("paused", number=n, release=release.name)
        return f"paused before block {n}: waiting for {release.name}"

    def custody_step(self) -> None:
        """For --expiring-instrument. A kept custody check whose Advance is settled runs here (after a restart, or a read that failed after the commit), and
        the status file's custody rows are read again when they are due, also while an Advance is in flight. Nothing here fails the step."""
        if not self.cfg.expiring:
            return
        now = self.clock()
        try:
            # An Advance in its thread has its record on disk: its commit runs its own check, so the kept record is left alone while it is in flight.
            if getattr(self, "sending", None) is None and now >= self.custody_retry_at and custody_check_path(self.cfg).exists():
                self.custody_retry_at = now + CUSTODY_RETRY_SECONDS   # also when the record cannot be read: it is looked at again in a minute, not at every step
                settled = settle_custody(self.cfg)
                if settled != "pending":
                    self.custody_retry_at = 0.0
                if settled in ("ok", "stopped", "dropped"):
                    self.custody_dirty = True
            if self.custody_dirty or self.custody_read is None or now - self.custody_read >= CUSTODY_ROWS_SECONDS:
                self.custody_read, self.custody_dirty = now, False
                try:
                    self.custody = custody_rows(self.cfg, now)
                    self.custody_warned = False
                except Exception:
                    self.custody_read = now - CUSTODY_ROWS_SECONDS + 60   # tried again in a minute; the rows keep their old readAt, which the watch sees
                    raise
        except Exception as e:
            if not self.custody_warned:
                self.custody_warned = True
                print(f"custody: {type(e).__name__}: {bounded_text(e)}", file=sys.stderr, flush=True)

    def open_step(self) -> None:
        """The status file's `open` is read again when it is due (every CUSTODY_ROWS_SECONDS, and after a block with legs). Nothing here fails the step."""
        if not (self.cfg.receipts or self.cfg.payout_offers):
            return
        now = self.clock()
        if self.open_read is not None and not self.open_dirty and now - self.open_read < CUSTODY_ROWS_SECONDS:
            return
        self.open_read, self.open_dirty = now, False
        try:
            ledger = Ledger(self.cfg)
            self.open = open_rows(ledger, ledger.head(), now)
            self.open_warned = False
        except Exception as e:
            self.open_read = now - CUSTODY_ROWS_SECONDS + 60   # tried again in a minute
            if not self.open_warned:
                self.open_warned = True
                print(f"open receipts and payouts: {type(e).__name__}: {bounded_text(e)}", file=sys.stderr, flush=True)

    def custody_status(self) -> dict:
        """The status file's `custody`: a row for each expiring instrument (empty until the first read), with `stopped` read from the stop file now."""
        stopped = read_custody_stop(self.cfg)
        empty = {"readAt": None, "floor": None, "floorDays": self.cfg.custody_floor_days, "dueDays": self.cfg.custody_due_days, "alertDays": self.cfg.custody_alert_days,
                 "maxInputs": None, "holdings": []}
        return {admin: {**self.custody.get(admin, empty), "stopped": stopped} for admin in self.cfg.expiring}

    def emit(self, report: dict) -> None:
        try:
            self._emit(report)
        except Exception:   # a closed pipe to a log collector must not stop the chain
            pass

    # -- the loop
    def run(self) -> None:
        state = "crashed"   # what the status says if anything but a stop ends this
        ticker_stop = threading.Event()   # set when the run ends (not when `stop` is set: the block in progress still needs a fresh status)
        ticker = threading.Thread(target=self.tick_status, args=(ticker_stop,), name="status-ticker", daemon=True)
        try:
            self.journal.event("run_started", strategy="on_demand", settings=self.settings, source_commit=self.source_commit)
            self.load_unresolved()
            self.write_status()
            ticker.start()
            while not self.stop.is_set():
                try:
                    self.step()
                except Exception as e:   # a fault of the loop's own: the chain goes on
                    self.fail(failure_report(e))
            self.abandon()
            self.drain_shadow()
            state = "crashed" if self.fatal else "stopped"   # a signal stops it; a fatal fault ends it as any other crash
        finally:
            ticker_stop.set()
            if ticker.is_alive():
                ticker.join(timeout=10)
            self.journal.event("run_stopped", state=state)
            self.write_status(state, final=True)

    def drain_shadow(self) -> None:
        """The shadow jobs' results go to the journal from this thread, as the prover pool's changes do: a job thread never writes a line."""
        if self.cfg.shadow is None:
            return
        for line in self.cfg.shadow.drain():
            self.journal.event(line.pop("event"), **line)

    def pool_marker(self):
        """What the next block's number and chain record depend on while nothing is in flight: the last block this process saw Canton commit."""
        c = self.last_committed
        return (c["number"], c["hash"]) if c else None

    def next_pool(self):
        """The pool the next block would go to (`pool_for`): with `--stark-prover` it depends on the block's kind, which is read from the chain record and the
        number the block would get. Without it, the pool, with no look at Canton. A block in flight gives both; with nothing in flight the answer matters
        only when a pool has two or more provers (the gate counts up provers), and then Canton's head is read once and kept until this process sees
        a block commit, so an idle loop reads nothing."""
        cfg = self.cfg
        if cfg.stark_pool is None:
            return cfg.pool
        flight = getattr(self, "flight", None)
        if flight:
            return pool_for(cfg, proof_kind(cfg, flight[-1].built.chain, flight[-1].number + 1))
        if not any(p is not None and p.managed for p in (cfg.pool, cfg.stark_pool)):
            return cfg.pool   # one prover each, and the gate has nothing in flight to count: both pools answer the same
        marker = self.pool_marker()
        if self.pool_kind is None or self.pool_kind[0] != marker:
            try:
                chain = Ledger(cfg).head()
                self.pool_kind = (marker, proof_kind(cfg, chain, int(chain["headNumber"]) + 1))
            except Exception:   # a read that fails is the cut's own to report; the gate only asks which pool, and the number decides when the record is not known
                return cfg.pool
        return pool_for(cfg, self.pool_kind[1])

    def abandon(self) -> None:
        """What the run leaves behind when it ends: nothing at one block at a time (the block in progress finished)."""

    def load_unresolved(self) -> None:
        """An Advance with no answer from before a restart is settled by its command id first, as in the run that submitted it."""
        try:
            u = load_unresolved(self.cfg)
            if not u:
                return
            try:
                entries = read_saved_entries(self.cfg) or []
                pairs = [(e["hash"], e["raw"]) for e in entries]
                own = [e for e in entries if "number" not in e or e["number"] == u.get("number")]   # this block's attempt first
                refs = attempt_refs(own) or attempt_refs(entries)
                ref = {"attempt_run": refs[0][0], "attempt": refs[0][1]} if refs else {}
            except BuilderError as e:   # the kept transactions are damaged: the command is still in doubt, and it is still waited for
                print(f"cannot read the kept transactions of the unresolved command: {e}", file=sys.stderr)
                pairs, ref = [], {}
            if isinstance(u.get("run"), str) and type(u.get("attempt")) is int:   # the record names its attempt, also for a block with no transactions
                ref = {"attempt_run": u["run"], "attempt": u["attempt"]}
            self.unresolved = {"pairs": pairs, **u, "since": u["submittedAt"], "number": u.get("number"), **ref}
        except Exception as e:   # the record cannot be read: step() builds nothing while it exists, and reads it again
            print(f"cannot read the unresolved command: {e}", file=sys.stderr)

    def due(self, now: float) -> str | None:
        """Only reth's count of waiting transactions is read here (the block's own build reads the transactions). While the pool holds
        only what was left out last time, the count is not read for RECHECK_BASE after the last look, and afterwards the pool is built
        from only when the count has changed or the pause, which grows up to BACKOFF_CAP, is over."""
        h = self.held
        if h is None or now >= h["last"] + RECHECK_BASE:   # within RECHECK_BASE of the last look the pool is not even counted
            n = self.pending(self.cfg)
            self.sample_pool(n, now)
            self.snapshot = n   # before the block is made: whatever arrives while it is made is seen as a change; 0 for an empty pool
            if n == 0:
                self.held, self.reported_left, self.waiting_since = None, set(), None
                self.pool_was_empty = True
            else:
                if self.waiting_since is None:
                    self.waiting_since = now
                if h is None or now >= h["next"] or n != h["count"]:
                    left = self.waiting_since + self.gather_ms / 1000 - now
                    gathering = self.pool_was_empty   # only a transaction that reached an empty pool waits: a busy pool batches by itself
                    if gathering and left > 0:   # an idle pool got its first transaction: wait a little for more to batch with it
                        self.pause = left
                    else:
                        self.pool_was_empty = False
                        return "gather" if gathering and self.gather_ms > 0 else "pool"
        if self.empty_every > 0 and now - self.last_block_at >= self.empty_every:
            return "heartbeat"
        return None

    def sample_pool(self, n: int, now: float) -> None:
        """A `pool` line when reth's count of waiting transactions has changed, at most once a second."""
        last = self.pool_sampled
        if last is None or (n != last[1] and now - last[0] >= 1):
            self.pool_sampled = (now, n)
            self.journal.event("pool", waiting=n)

    def cut_reason(self, trigger: str, now: float) -> tuple:
        """(why this block is cut, how long it waited with nothing in flight): the journal's `cut_reason` and `idle_before_cut_ms`."""
        if trigger == "heartbeat":
            reason, since = ("probe" if self.control else "heartbeat"), self.last_block_at
        else:
            reason, since = ("probe" if self.probe is not None else "retry" if self.failures or self.refusals_in_row else trigger), self.waiting_since
        return reason, round(max(0.0, now - since) * 1000) if since is not None else 0

    def step(self) -> None:
        self.drain_shadow()
        now = self.clock()
        attempt = None
        for h in [h for h, until in self.excluded.items() if until <= now]:
            del self.excluded[h]
            self.excluded_why.pop(h, None)
            if self.held:
                self.held["next"] = 0   # a transaction that was held back may go in now
        try:
            if self.unresolved is None and unresolved_path(self.cfg).exists():   # a command in doubt that this process does not know yet
                self.load_unresolved()                                           # (cut short in this process, or its record was unreadable)
                if self.unresolved is None:   # not readable: nothing is built while it exists
                    self.write_status()
                    self.wait(max(self.idle, 1.0))
                    return
            if self.unresolved:
                return self.settle_unknown()
            self.custody_step()
            self.open_step()
            if saved_path(self.cfg).exists():   # a block cut short by a restart or a fault: its transactions go back to reth first
                self.restore()
            gate = self.next_pool()
            if gate and gate.managed and not gate.any_up():   # every prover that the next block would go to is down: nothing is cut until one is due to be tried again
                if now - self.last_written >= 5:
                    self.write_status()
                self.wait(min(self.idle, 1.0) if self.idle > 0 else 1.0)
                return
            if self.pause_hold():   # --pause-at: the block that would be cut is numbered at or above it: nothing is cut until the release file is there
                if now - self.last_written >= 5:
                    self.write_status()
                self.wait(max(self.idle, 0.5))
                return
            self.pause = 0.0
            trigger = "heartbeat" if self.control else self.due(now)   # a waiting conviction needs its control block whatever the pool holds
            if trigger is None:
                if now - self.last_written >= 5:   # tells a monitor the loop is alive
                    self.write_status()
                self.wait(min(self.idle, self.pause) if self.pause > 0 else self.idle)
                return
            exclude = set(self.excluded) | {h for h in self.suspects if h != self.probe} | self.hunt_out()
            if self.control:   # the control block: without the candidates, and made even when it holds nothing, to see the prover work
                exclude |= {self.control["tx"]}
            pairs: list = []
            reason, idle_ms = self.cut_reason(trigger, now)
            self.attempt_seq += 1
            attempt = self.attempt = Attempt(self.journal, self.attempt_seq, {
                "strategy": "on_demand", "cut_reason": reason, "pool_waiting": self.snapshot, "idle_before_cut_ms": idle_ms, "in_flight_at_cut": 0})
            self.waiting_since = None
            result = self.build(self.cfg, exclude, prove_empty=trigger == "heartbeat", unknown_pairs=pairs, journal=attempt)
        except Exception as e:   # not a block Canton answered: reth, the ledger, the prover or the pending check failed
            if attempt:
                attempt.failed(failure_report(e)["error"], e)
            if isinstance(e, ProvingError):
                self.proof_failed(e, now)
            if isinstance(e, ReaderMissing):   # a wrong --read-as: retrying cannot help, so the producer ends, with its status naming why
                self.fatal = str(e)
                self.stop.set()
            self.fail(failure_report(e, attempt.number if attempt else None))
            return
        failing = not result.get("skipped") and result["committed"] is False and not result.get("rejected")
        if not failing:
            self.note_lost(result.get("lostTransactions"), now)   # `fail` notes its own
        self.hold_over_budget(result.get("leftOut") or [], now)
        if "proveSeconds" in result:
            self.proof_passed([h.lower() for h in result.get("transactions", result.get("keptTransactions", []))], now)
        if result.get("skipped"):
            self.skipped(result, now)
        elif failing:
            self.fail(result)   # Canton did not take it, but did not refuse it either: the service failed, the block may be fine
        else:
            self.record(result, pairs)

    def fail(self, report: dict) -> None:
        self.note_lost(report.get("lostTransactions"), self.clock())
        self.failures += 1
        self.previous_kept = set()
        self.limit_kept = set()
        self.limit_legs = set()
        self.last_error = {"time": iso(self.clock()), "kind": report.get("kind") or "canton_not_taken", "error": report.get("error") or report.get("reason", "")}
        if report.get("number") is not None:
            self.last_error["number"] = report["number"]
        if report.get("rewindError"):
            self.last_error["rewindError"] = report["rewindError"]
        self.emit(report)
        self.write_status()
        self.wait(min(BACKOFF_CAP, 2.0 ** min(self.failures - 1, 5)))   # the exponent is capped: it never overflows

    def skipped(self, result: dict, now: float) -> None:
        """The pool holds transactions but none can go in (each is held back, does not fit, or has a leg with no Canton side). No block is
        made. The pool is looked at again when it changes, and otherwise with a growing pause."""
        self.failures = 0
        self.suspects, self.probe = [], None
        self.proof_kept, self.hunt = set(), None   # a hunt that finds nothing of its transactions in the pool is over
        h = self.held
        delay = min(BACKOFF_CAP, h["delay"] * 2) if h and self.snapshot == h["count"] else RECHECK_BASE
        self.held = {"count": self.snapshot, "last": now, "next": now + delay, "delay": delay}
        left = {x["transaction"] for x in result["leftOut"]}
        if left != getattr(self, "reported_left", set()):   # said once for each change, not at every look
            self.reported_left = left
            self.emit({"skipped": True, "number": result["number"], "leftOut": result["leftOut"],
                       **({"lostTransactions": result["lostTransactions"]} if result.get("lostTransactions") else {})})
        self.write_status()
        self.wait(self.idle)

    def note_lost(self, lost: list | None, now: float) -> None:
        """Transactions reth would not take back are kept in the status (the newest 100)."""
        if lost:
            self.lost = (self.lost + [{**x, "time": iso(now)} for x in lost])[-100:]
            self.journal.event("lost", transactions=lost)

    def hold_over_budget(self, left_out: list, now: float) -> None:
        """A transaction the pre-check found over the proving budget on its own is left out for the cool-down, with the reason the explorer shows."""
        for x in left_out:
            if x.get("overBudget") and x["transaction"] not in self.excluded:
                tx = x["transaction"]
                self.convictions[tx] = self.convictions.get(tx, 0) + 1   # convicted again: held back twice as long as the last time (up to a day)
                self.hold(tx, now, x["reason"], min(self.cooldown * 2 ** (self.convictions[tx] - 1), max(self.cooldown, 86400)))
                self.excluded_why[tx] = x["reason"]

    def hold(self, tx: str, now: float, why: str, cooldown: float | None = None) -> None:
        """Leaves a transaction out of the blocks for the cool-down (`cooldown` seconds, the flat one by default)."""
        cooldown = self.cooldown if cooldown is None else cooldown
        self.excluded[tx] = now + cooldown
        self.journal.event("excluded", transaction=tx, until=iso(now + cooldown), reason=why)

    def close_attempts(self, refs: list) -> None:
        """The attempts of an earlier run that never got their last line (their blocks were cut short by a restart): this run closes them."""
        for run, attempt in refs:
            self.journal.event("resolved", attempt=attempt, attempt_run=run, outcome="restarted")

    def restore(self, close: bool = True, canton_head: dict | None = None) -> None:
        """Sends the transactions a cut-short block was made from back to reth (see `recover_saved`). Raises while reth or Canton cannot be
        reached: the file stays and the loop backs off. The attempts the file names are closed as restarted, unless `close` is false (their
        blocks were answered or cancelled in this run, and have their last line). `canton_head`: a head read and checked by the caller."""
        found = self.recover(self.cfg, close=self.close_attempts if close else None, **({"canton_head": canton_head} if canton_head is not None else {}))
        if found:
            found.pop("attempts", None)   # closed by `recover`, each before the kept file that names it was cleared
            self.emit(found)
            self.note_lost(found["lostTransactions"], self.clock())
            self.held = None
            self.write_status()

    # -- a transaction the prover cannot finish
    def hunt_out(self) -> set:
        """The transactions the next block must not hold while the hunt is on: the parked ones and the half of the candidates not under test."""
        h = self.hunt
        return set(h["parked"]) | (set(h["live"]) - set(h["probe"])) if h else set()

    def proof_failed(self, e: ProvingError, now: float) -> None:
        """The prove stage of a block failed. A broken input tool (missing, killed, its setup failing) says nothing of any transaction: nobody is blamed."""
        if isinstance(e.__cause__, InputToolUnavailable):
            return
        if self.control:   # the prover failed without the candidates too: the service is not shown to work, so nobody is blamed
            self.control, self.hunt, self.proof_kept = None, None, set()
        else:
            self.proving_failed(e, now)

    def proving_failed(self, e: ProvingError, now: float) -> None:
        """The input tool or the prover failed on a block. Once is a failure of the service. Twice with a transaction in common, the
        culprit is one of the common ones: one alone is held back for the cool-down; several are narrowed down by half, each half in a
        block of its own, so that an honest transaction beside a bad one is not held back with it."""
        kept = list(dict.fromkeys(e.kept))
        if not self.proof_kept and not self.hunt:
            self.mark = self.passes   # the failures begin here: a pass after this is the proof that the service works
        h = self.hunt
        if h:
            under_test = [x for x in h["probe"] if x in kept]
            if under_test:   # the block held part of the half under test and failed: the culprit is among those
                if len(under_test) == 1:
                    return self.unprovable(under_test[0], now, str(e))
                h["parked"] = [*h["parked"], *(x for x in h["live"] if x not in under_test)]
                h["live"] = under_test
                return self.narrow()
            self.hunt = None   # the failure has other transactions in it: say nothing of the candidates, count afresh
        again = [x for x in kept if x in self.proof_kept]
        self.proof_kept = set(kept) - set(again)
        if len(again) == 1:
            self.unprovable(again[0], now, str(e))
        elif again:
            self.hunt = {"live": again, "probe": [], "parked": []}
            self.narrow()

    def narrow(self) -> None:
        h = self.hunt
        h["probe"] = h["live"] if len(h["live"]) == 1 else h["live"][:len(h["live"]) // 2]   # a lone candidate is tried alone, to be sure

    def hunt_passed(self, held: list) -> None:
        """A block went past the input tool and the prover. The candidates it held are cleared."""
        h = self.hunt
        if not h:
            return
        cleared = [x for x in h["probe"] if x in held]
        h["live"] = [x for x in h["live"] if x not in cleared]
        if not cleared or not h["live"]:
            self.hunt = None   # none of the half under test was in the block, or all are cleared: the failure was the service's, nobody is to blame
            return
        self.narrow()

    def proof_passed(self, held: list, now: float) -> None:
        """A block went past the input tool and the prover: the service works, and what the block held is cleared of blame. A conviction
        that waited for this is made now."""
        self.passes += 1
        self.proof_kept -= set(held)
        if self.control:
            tx, why = self.control["tx"], self.control["why"]
            self.control = None
            self.unprovable(tx, now, why, shown=True)

    def unprovable(self, tx: str, now: float, why: str, shown: bool = False) -> None:
        """Holds a transaction back. Not before a block has passed the prover since the failures began: a service that is down fails every
        block, and the transactions waiting would be blamed. Until one has, a block without the candidates is made first. A transaction
        convicted again is held back twice as long as the last time (up to a day)."""
        if not shown and self.passes <= self.mark:
            self.control = {"tx": tx, "why": why}
            return
        remaining = [x for x in (self.hunt["live"] + self.hunt["parked"] if self.hunt else []) if x != tx]
        self.hunt, self.proof_kept = None, set(remaining)   # the others the failures named stay counted: one more failure and the hunt goes on
        self.convictions[tx] = self.convictions.get(tx, 0) + 1
        cooldown = min(self.cooldown * 2 ** (self.convictions[tx] - 1), max(self.cooldown, 86400))
        self.excluded[tx] = now + cooldown
        self.excluded_why[tx] = f"it could not be proven: {why[:200]}"
        # The tool's own text stays in the log and the status file here; the journal, which the explorer serves from, carries the fixed sentence.
        self.journal.event("excluded", transaction=tx, until=iso(now + cooldown), reason="it could not be proven")
        self.emit({"excluded": tx, "until": iso(now + cooldown), "reason": self.excluded_why[tx]})

    def settle_unknown(self) -> None:
        """After a block whose Advance had no answer: find out by the command's own completion. If it committed, it counts as committed.
        If it failed, reth goes back to Canton's head and gets the block's transactions again. While there is no completion (and the
        window the command can still commit in is not over), nothing is built, reth is not moved and the status says the block is waiting."""
        u = self.unresolved
        try:
            committed, lost, how, info = self.resolve_in_doubt(u)   # raises while it cannot be read: backoff
        except Unresolved as why:
            u["why"] = str(why)   # the status says what it waits for (no completion yet, a clock skew, ...)
            self.write_status()
            self.wait(max(self.idle, 1.0))
            return
        if info.get("resend"):   # only a producer that was asked to (`Pipeline.may_resend`) gets this: nothing was moved, and the block goes again
            return self.resend_block(u, how)
        now = self.clock()
        self.failures = 0
        self.unresolved = None
        report = {"resolved": "committed" if committed else "not committed", "number": u["number"], "blockHash": u["hash"]}
        if committed:
            report.update(updateId=info.get("updateId"), completionOffset=info.get("completionOffset"))
            self.committed += 1
            self.last_block_at = now
            self.limit_kept = set()
            self.limit_legs = set()
            self.last_committed = {"number": u["number"], "hash": u["hash"], "time": iso(now)}
            carried = {p for ps in (u.get("legParties") or {}).values() if isinstance(ps, list) for p in ps if isinstance(p, str)}
            if carried:
                self.blame.answered(carried)   # Canton answered it: the parties of its legs that were on trial are cleared, as for a block whose answer came at once
        extra = {"attempt_run": u["attempt_run"]} if u.get("attempt_run") else {}
        if not committed and info.get("timedOut"):   # the command did not get its confirmations: the parties of its legs are blamed as after an answered timeout
            carried = {p for ps in (u.get("legParties") or {}).values() if isinstance(ps, list) for p in ps if isinstance(p, str)}
            if carried:
                self.timeout({**info, "heldLegs": u.get("heldLegs")}, carried)
        known = {"update_id": info.get("updateId"), "completion_offset": info.get("completionOffset")} if committed else {}
        self.journal.event("resolved", attempt=u.get("attempt"), outcome=report["resolved"], via=how, **known, **extra)
        if committed:
            self.journal.event("final_seen", attempt=u.get("attempt"), number=u["number"], **extra)
        if lost:
            report["lostTransactions"] = lost
            self.note_lost(lost, now)
        self.held = None
        self.emit(report)
        self.write_status()

    def resolve_in_doubt(self, u: dict) -> tuple:
        """`resolve_unknown` for the command in doubt: (committed, the transactions reth refused, how it was settled, update id and offset)."""
        return self.resolve(self.cfg, u, u["pairs"], close=lambda refs: self.close_attempts([r for r in refs if r != (self.journal.run_id, u.get("attempt"))]))

    def record(self, result: dict, pairs: list) -> None:
        now = self.clock()
        self.failures = 0
        if "proveSeconds" in result:
            self.timed += 1
            self.prove_total += result["proveSeconds"]
            self.advance_total += result.get("advanceSeconds", 0)
        self.hunt_passed([h.lower() for h in result.get("transactions", result.get("keptTransactions", []))])
        carried = {p for ps in (result.get("legParties") or {}).values() for p in ps}
        if carried and (result["committed"] or (result["committed"] is False and not result.get("timedOut") and confirmation_refusal(result.get("reason")))):
            # The confirmations came: the block committed, or Canton's own words say a participant refused in the confirmation phase. A refusal that came before
            # any confirmation was asked for (the submitting participant's own reading) clears nobody; a trial that learns nothing ends by itself.
            self.blame.answered(carried)   # the parties of its legs that were on trial are cleared
        if result["committed"]:
            self.committed += 1
            self.custody_dirty = self.custody_dirty or bool(result.get("legs"))   # a leg may have moved custody: the status rows are read again
            self.open_dirty = self.open_dirty or bool(result.get("legs"))
            self.refusals_in_row = 0
            self.previous_kept = set()
            self.gateways_named = set()
            self.limit_kept = set()
            self.limit_legs = set()
            self.proof_kept = set()
            self.held = None
            self.last_block_at = now
            self.last_committed = {"number": result["number"], "hash": result["blockHash"], "time": iso(now)}
            if self.probe is not None:   # the suspect had its block (or was not in the pool): next one
                self.suspects.remove(self.probe)
                self.probe = self.suspects[0] if self.suspects else None
            prune_work(self.cfg.work_dir, result["number"])
        else:
            self.last_error = {"time": iso(now), "kind": "canton_refused" if result["committed"] is False else "canton_unresolved", "error": result.get("reason", "")}
            if result.get("number") is not None:
                self.last_error["number"] = result["number"]
            if result.get("rewindError"):
                self.last_error["rewindError"] = result["rewindError"]
            if result["committed"] is False:
                self.refused += 1
                self.refusals_in_row += 1
                if result.get("timedOut") and carried:
                    self.timeout(result, carried)
                else:
                    self.refusal(result, now)
            else:
                self.unknown += 1
                self.previous_kept = set()
                self.unresolved = {"number": result["number"], "hash": result["blockHash"], "pairs": pairs, **(result.get("resolve") or {}),
                                   "since": (result.get("resolve") or {}).get("submittedAt", now), "attempt": self.attempt.seq if self.attempt else None}   # the next step finds out
        self.emit(result)
        self.write_status()
        if result["committed"] is False:
            self.wait(max(self.idle, min(BACKOFF_CAP, 2.0 ** min(self.refusals_in_row - 1, 5))))

    def timeout(self, result: dict, carried: set) -> None:
        """The block failed on a confirmation timeout and carried legs of parties outside the chain's own: one of their participants did not confirm. No
        transaction is blamed (a transaction of the block that has no such leg cannot be the cause). The parties are: those the mediator names (`PartyBlame.named`: only
        when every party it names has a leg in the block, so a timeout on the operator's own participant, which names the chain's own parties, holds no user),
        none for LOCAL_VERDICT_TIMEOUT, and the parties on trial (`PartyBlame.timed_out`) when the rejection names nobody, when a participant wrote it (it may be
        forged: `reported_in`), and when `no_blame_limit` timeouts in a row held nobody back. A timeout that holds nobody back is journaled (`timeout_no_blame`).
        The legs of a party that is held back are left out of the next blocks, with the reason."""
        self.previous_kept = set()   # a timeout is not one of "two refused blocks in a row": the transactions are not suspects
        self.limit_kept, self.limit_legs = set(), set()
        code = result.get("timeoutCode")
        trusted = not result.get("reportedByParticipant")   # a participant that rejects chooses its words: they name nobody to blame
        named = result.get("unresponsive") if trusted else None
        by_admin = {}   # the held-deposit legs of the block, by the instrument of each
        for h in result.get("heldLegs") or []:
            by_admin.setdefault((h["admin"], h["instrument"]), []).append(h)
        admins = {key for key in by_admin if named and key[0] in named}
        if admins:
            # The admin's participant did not confirm: the instrument is held (flat, never doubling) and no user is tried for it, since a sender cannot make the admin's participant
            # late. The senders of those legs are left out of what follows unless the mediator names them too.
            for key in sorted(admins):
                if self.blame.hold_instrument(key):
                    self.journal.event("instrument_held", admin=key[0], instrument=key[1], until=iso(self.blame.instruments[key]),
                                       reason="Canton's mediator names the instrument's admin among the parties that did not confirm in time")
            quiet = {h["sender"] for key in admins for h in by_admin[key]} - set(named)
            carried = carried - quiet
            named = [p for p in named if all(p != key[0] for key in admins)]
            if not named:
                return
        held = self.blame.named(carried, named) if named else []   # the mediator says which parties did not confirm: only those of the block's legs are held back
        because = "Canton's mediator names it among the parties that did not confirm in time"
        if not held:
            if (named or (trusted and code == LOCAL_TIMEOUT)) and self.blame.no_blame(self.no_blame_limit):
                nobody = (("the mediator names a party that has no leg in the block (the chain's own, an instrument's admin): the users it names are not blamed with it"
                           if set(named) & carried else "none of the parties the mediator names has a leg in the block")
                          if named else "LOCAL_VERDICT_TIMEOUT names no party and points at the synchronizer's side")
            else:   # the parties of the block are put on trial, as before
                held, because = self.blame.timed_out(carried, self.cfg.hosting), "a block that carried its leg did not get Canton's confirmations in time"
                if not trusted:
                    nobody = "the words are a participant's own, so they name nobody: the parties of the block are on trial"
                elif named or code == LOCAL_TIMEOUT:
                    nobody = f"{self.no_blame_limit} timeouts in a row held nobody back: the parties of the block are on trial"
                else:
                    nobody = "the rejection names no party: the parties of the block are on trial"
        for party in held:
            self.journal.event("party_held", party=party, until=iso(self.blame.until[party]), strikes=self.blame.strikes[party], reason=because)
        if not held:
            self.journal.event("timeout_no_blame", code=code, unresponsive=(named or [])[:20], legParties=len(carried), reason=nobody)

    def refusal(self, result: dict, now: float) -> None:
        """Canton refused the block. A transaction in two refused blocks in a row is suspected. A lone suspect is held back for the
        cool-down. Several are tried one block each (the others kept out of it) before any is held back, so an honest transaction that
        was only next to a bad one is not held back with it."""
        why = no_fault_refusal(result)
        named = GATEWAY_REFUSAL.search(result.get("reason") or "")
        if why == "changed" and named:
            # The next block is cut on the registry that has this entry, so a refusal that names the same address again is no race: normal handling.
            why = None if named.group(1) in self.gateways_named else why
            self.gateways_named.add(named.group(1))
        kept = {h.lower() for h in result.get("keptTransactions", [])}
        legs = {h.lower() for h in result.get("legTransactions", [])}
        if why == "limit" and legs & self.limit_legs:
            # A real race never repeats: the next block reads the chain contract as it is now and leaves the leg out. A leg that is refused for the
            # pause or the quota a second time in a row is refused for something else, whatever the words say: normal handling, against the block before.
            self.previous_kept = self.limit_kept
        elif why:
            # The chain contract changed after it was read (a pause, a quota or another choice archives it), or this clock ran ahead of Canton's: nothing in the block is at fault.
            # The next block is cut on the chain contract as Canton shows it now, and leaves the legs out if it says so.
            self.previous_kept = set()
            self.limit_kept, self.limit_legs = (kept, legs) if why == "limit" else (set(), set())
            return
        held = result.get("heldRefusals") if why is None else None
        if held:
            # Canton names the transfer of a held deposit (or the deposit): what it says of the transfer decides who is held, and no transaction is a suspect.
            # A take-back, a refused accept and a transfer that ended hold the sender; a reject, an update and the gateway's own drop hold nobody. The accepts of two
            # different senders that the registry refused within one cool-down hold their instrument.
            self.previous_kept, self.limit_kept, self.limit_legs = set(), set(), set()
            for r in held:
                reasons = {"withdrawn": "the sender took the transfer back while its block was proven", "accept": "the registry refused the accept of its transfer",
                           "end": "its transfer ended before the accept"}
                if r["kind"] in reasons:
                    for party in self.blame.hold([r["sender"]]):
                        self.journal.event("party_held", party=party, until=iso(self.blame.until[party]), strikes=self.blame.strikes[party], reason=reasons[r["kind"]])
                if r["kind"] == "accept" and self.blame.accept_refused((r["admin"], r["instrument"]), r["sender"]):
                    self.journal.event("instrument_held", admin=r["admin"], instrument=r["instrument"], until=iso(self.blame.instruments[(r["admin"], r["instrument"])]),
                                       reason="the registry refused the accepts of two different senders")
            return
        blamed = result.get("contractParties") if why is None else None
        if blamed:
            # Canton names a contract of a leg of the block as gone: the legs' signers can archive it at will, so those parties are held back and the transactions are not suspects.
            self.previous_kept, self.limit_kept, self.limit_legs = set(), set(), set()
            for party in self.blame.hold(blamed):
                self.journal.event("party_held", party=party, until=iso(self.blame.until[party]), strikes=self.blame.strikes[party],
                                   reason="Canton refused a block because a contract of its leg is gone")
            return
        self.limit_kept, self.limit_legs = set(), set()
        if self.probe is not None:   # the block held this suspect and no other: it is the one
            if self.probe in kept:
                self.hold(self.probe, now, "it was alone in a block Canton refused")
            self.suspects.remove(self.probe)
            self.probe = self.suspects[0] if self.suspects else None
            self.previous_kept = set()
            return
        again = kept & self.previous_kept
        if len(again) == 1:
            self.hold(next(iter(again)), now, "it was in two blocks in a row that Canton refused")
        elif again:
            self.suspects = sorted(again)
            self.probe = self.suspects[0]
        self.previous_kept = kept - again

    # -- the status file
    def status(self, state: str = "running") -> dict:
        avg = lambda total: round(total / self.timed, 3) if self.timed else None
        return {"state": state, "runId": self.journal.run_id, "journalError": self.journal.error, "startedAt": iso(self.started), "updatedAt": iso(self.clock()),
                "lastCommitted": self.last_committed, "blocksCommitted": self.committed, "blocksRefused": self.refused,
                "blocksUnknown": self.unknown, "consecutiveFailures": self.failures, "lastError": self.last_error,
                "excluded": [{"transaction": h, "until": iso(u), **({"reason": self.excluded_why[h]} if h in self.excluded_why else {})}
                             for h, u in sorted(self.excluded.items())],
                "searchingForUnprovable": self.hunt and {"candidates": self.hunt["live"]},
                "heldParties": self.blame.held(),
                "heldInstruments": self.blame.held_instruments(),
                "waitingToBeResolved": self.unresolved and {"number": self.unresolved["number"], "hash": self.unresolved["hash"],
                                                            "commandId": self.unresolved.get("commandId"), "why": self.unresolved.get("why")},
                "lostTransactions": self.lost,
                "averageProveSeconds": avg(self.prove_total), "averageAdvanceSeconds": avg(self.advance_total),
                **({"custody": self.custody_status()} if self.cfg.expiring else {}),
                **({"paused": self.paused} if self.paused else {}),
                **({"open": self.open} if self.cfg.receipts or self.cfg.payout_offers else {}),
                **({"provers": pool_status} if (pool_status := self.cfg.pool.status() if self.cfg.pool else None) else {}),
                **({"starkProvers": stark_status} if (stark_status := self.cfg.stark_pool.status() if self.cfg.stark_pool else None) else {}),
                **({"shadow": self.cfg.shadow.status()} if self.cfg.shadow else {})}

    def write_status(self, state: str = "running", final: bool = False) -> None:
        """Atomic: a reader sees the old file or the new one. A file that cannot be written never stops the chain."""
        with self.status_lock:
            self.last_written = self.clock()
            self.status_last = json.loads(json.dumps(self.status(state)))   # a copy: it shares nothing with the loop's objects
            self.status_final = final
            self.put_status(self.status_last)

    def tick_status(self, done: threading.Event) -> None:
        """Runs beside the loop: every `status_tick` seconds it writes the loop's last status again with a fresh `updatedAt`, so a block that
        takes long (a proof, an Advance) does not make a monitor think the producer is dead. Only the `provers` list is read again, so a prover that went down
        while the loop waits for its proof shows at once. It stops
        refreshing once the loop itself has written nothing for `status_stall` seconds, so a step that never returns shows as a stale file."""
        while not done.wait(self.status_tick):
            try:
                with self.status_lock:
                    if self.status_final or self.status_last is None:
                        return
                    now = self.clock()
                    if now - self.last_written > self.status_stall:
                        continue
                    fresh = {**self.status_last, "updatedAt": iso(now)}
                    fresh.pop("provers", None)
                    fresh.pop("starkProvers", None)
                    if pool_status := self.cfg.pool.status() if self.cfg.pool else None:
                        fresh["provers"] = pool_status
                    if stark_status := self.cfg.stark_pool.status() if self.cfg.stark_pool else None:
                        fresh["starkProvers"] = stark_status
                    if self.cfg.shadow:
                        fresh["shadow"] = self.cfg.shadow.status()
                    self.put_status(fresh)
            except Exception as e:   # the ticker must not die while the run goes on
                if not self.ticker_warned:
                    self.ticker_warned = True
                    try:
                        print(f"the status ticker failed, it keeps running: {e!r}", file=sys.stderr)
                    except OSError:
                        pass

    def put_status(self, status: dict) -> None:
        tmp = self.status_file + ".tmp"
        try:
            Path(self.status_file).parent.mkdir(parents=True, exist_ok=True)
            Path(tmp).write_text(json.dumps(status, indent=1) + "\n")
            os.replace(tmp, self.status_file)
            self.status_warned = False
        except OSError as e:
            if self.status_warned:
                return
            self.status_warned = True
            try:
                print(f"cannot write the status file {self.status_file}: {e}", file=sys.stderr)
            except OSError:
                pass


def each_once(lost: list) -> list:
    """The same transactions, each once, in the order of their last mention."""
    return list({x["transaction"]: x for x in reversed(lost)}.values())[::-1]


class Sending:
    """The oldest block's Advance on its way: its own thread sends it and reads the answer (HTTP only), and hands the answer back through `reply` and
    `done`. The thread never touches reth or the journal and writes no file (it reads only the ledger token file): the producer's thread does, when it has seen `done`."""

    def __init__(self, cfg: Config, entry: "InFlight", sub: Submission):
        self.cfg, self.entry, self.sub = cfg, entry, sub
        self.reply: "Reply | None" = None
        self.error: "BaseException | None" = None
        self.done = threading.Event()
        self.thread = threading.Thread(target=self.run, name=f"advance-{sub.n}", daemon=True)

    def run(self) -> None:
        try:
            self.reply = send_advance(self.cfg, self.sub)
        except BaseException as e:   # not an HTTP failure: the producer's thread raises it where it settles the answer
            self.error = e
        finally:
            self.done.set()


class Pipeline(Producer):
    """The producer that keeps up to `max_in_flight` blocks in flight: a block is cut while earlier ones prove, built on the newest of them, and
    only the oldest is submitted. At `max_in_flight` 1 it makes the same calls and the same bytes as `Producer` on the golden scenarios (tests/test_golden_pipeline.py). It differs
    only on fault paths and on a stop: after a move back that failed, the next step finishes it (after a read of Canton's head, with no `resolved restarted`
    line) and the block is cut a step later; a head that lags the last block it saw committed is never gone below (a restore, the parent check
    of a settle that found the command not committed, and `finish_unwind`, the step that finishes a move back, each read the head first and move nothing on a head that
    does not fit); and a stop (SIGTERM) at depth 1 gives up the block in flight (its transactions stay kept for the next start) where `Producer` finishes it.
    tests/test_pipeline_edges.py pins the fault-path differences. See README.md, "Provers".

    `self.last` is the last block this process saw Canton commit, as (number, hash): reth's head never goes below it, and its safe and
    finalized blocks are never any other."""

    def __init__(self, *args, **kw):
        super().__init__(*args, **kw)
        self.k = self.settings["max_in_flight"]
        self.flight: list = []   # the blocks built and not final, oldest first
        self.last = None
        self.commit_seen: "tuple | None" = None   # the last commit this process saw: (number, hash, completion offset, update id); the next chain contract is read from it
        self.head_fault: str | None = None   # why the last head check failed: nothing is cut or submitted until one passes
        self.unwind_pending = False   # reth could not be taken back to `last`, or its transactions could not be sent again: the next step does both first
        self.leg_wait = False   # a block built on a block in flight left a leg out for it: nothing is cut until nothing is in flight, and then the leg goes in on Canton's head
        self.back_pending: "tuple | None" = None   # a block built on the tip failed and reth could not be taken back to the tip, or its transactions not be sent again: (tip hash, number)
        self.send_fault: "Exception | None" = None   # the next block's Advance could not be written down after a commit
        self.given_up = False   # `abandon` has run: the status no longer lists the blocks it gave up
        self.sending: "Sending | None" = None   # the oldest block's Advance, in its thread, until the producer's own thread has settled the answer
        self.doubt: "InFlight | None" = None   # the block whose Advance had no answer, while its command is in doubt: what is needed to send it again

    def provers(self, pool=None) -> int:
        pool = pool or self.cfg.pool
        return len(pool.provers) if pool else 1

    def kind_of(self, e: "InFlight") -> str:
        return proof_kind(self.cfg, e.built.chain, e.number)

    def next_number(self) -> int:
        return self.flight[-1].number + 1 if self.flight else super().next_number()

    def pool_marker(self):
        return self.last

    def cut_blocked(self) -> str | None:
        if self.head_fault:
            return "Canton's head is not the parent of the next block to submit"
        if held := self.pause_hold():   # --pause-at: with block N-1 in flight the next block is numbered N and is not cut
            return held
        pool, same = self.next_pool(), None
        if self.cfg.stark_pool is not None:   # two pools: the next block waits for a free prover of its own pool, whatever the other pool is doing
            kind = "stark" if pool is self.cfg.stark_pool else "plonk"
            same = [e for e in self.flight if self.kind_of(e) == kind]
        return why_not_cut(self.k, self.flight, self.provers(pool), any_up=not (pool and pool.managed) or pool.any_up(), in_doubt=self.unresolved is not None,
                           one_at_a_time=self.one_at_a_time(), same_pool=same)

    def one_at_a_time(self) -> str | None:
        """Why the producer cuts only with nothing in flight now, or None. Each of these reasons about "the last block", and at depth 1 that logic
        is today's: a control block or a hunt for a transaction that cannot be proven, a probe or a suspect after refusals, the retries after a
        refusal or a failure until the next commit, and a leg that waits."""
        if self.control or self.hunt:
            return "a transaction that cannot be proven is being looked for"
        if self.probe is not None or self.suspects:
            return "a transaction that was in refused blocks is being tried alone"
        if self.failures or self.refusals_in_row:
            return "the block after a failure or a refusal is made alone"
        if self.leg_wait:
            return "a leg waits until the blocks before it are final"
        return None

    def settled(self) -> str:
        return self.last[1]

    def skipped(self, result: dict, now: float) -> None:
        """`Producer.skipped`; a block that held only a leg that waits is not looked at again after a pause: the leg goes in when nothing is in flight."""
        super().skipped(result, now)
        if waiting_legs(result["leftOut"]):
            self.held = None

    def resolve_in_doubt(self, u: dict) -> tuple:
        """The command in doubt is the oldest block, and the blocks in flight were built on it. Committed: it is the last block this process saw
        committed, reth's head stays on the newest block in flight and only this block becomes final, and the next block in flight is submitted
        next. Not committed: Canton's head must be this block's parent (anything else moves nothing), reth goes back to it, the transactions of
        every block in flight are sent again with this one's, and each of those blocks is cancelled (a last line of its own, not a restart)."""
        flight = list(self.flight)
        me = (self.journal.run_id, u.get("attempt"))
        own = {(self.journal.run_id, e.attempt.seq) for e in flight}
        def close(refs: list) -> None:   # before the kept file that names them is cleared
            for entry in flight:
                self.cancel(entry, u.get("attempt"))
            self.close_attempts([r for r in refs if r != me and r not in own])
        asked = {**u, "tip": flight[-1].hash if flight else None, **({"parent": self.last[1]} if self.last else {})}
        again = {"keep": lambda found, how, chain: self.may_resend_found(u, found, how, chain)} if self.cfg.resend_after_timeout else {}   # a resolve that was swapped in does not know it
        try:
            committed, lost, how, info = self.resolve(self.cfg, asked, [*u["pairs"], *(x for entry in flight for x in entry.pairs)], close=close, **again)
        except HeadMismatch as e:
            if e.got:
                self.refuse_foreign(e.got)
            self.head_fault = str(e)
            raise
        self.head_fault = None
        if info.get("resend"):   # nothing moved and the flight is as it was: `resend_block` puts the block back at its head
            return committed, lost, how, info
        self.doubt = None
        if committed:
            self.last = (u["number"], u["hash"])
        else:
            lost = each_once([*lost, *(x for entry in flight for x in entry.built.lost)])
            self.flight = []
        return committed, lost, how, info

    # -- a block that is sent once more
    def may_resend(self, entry: "InFlight | None", sub_hash: str | None, timed_out: bool, unresponsive, reported, legs, chain: dict, held: list | None = None) -> bool:
        """Whether the oldest block, whose command is known not to have committed, is sent once more as it is (the same block, proof and arguments, a new command). All of these must
        hold, and the first that does not leaves today's undo: it is the block in doubt and has not been sent again; the cause is a timeout (`timed_out`: Canton's own words for the
        confirmations that did not come, or no completion in the whole window) that no participant wrote; the block has no leg of an outside party, or the mediator names only parties with
        no leg in it (a timeout that names nobody, in a block with such a leg, puts its parties on trial, and the block is undone); Canton's head is the block's parent and the chain contract
        is the one the first send named; a block with legs is not sent again when the second look at them is off; and the mediator does not name the admin of a held deposit's instrument
        in `held` (the held legs' admins and instruments: the timeout holds the instrument and the block is undone, as without the setting). The deadlines and the legs are looked at again when it goes (`prepare_submit`)."""
        if not self.cfg.resend_after_timeout or entry is None or entry.resends or self.stop.is_set() or entry.hash != sub_hash:
            return False
        carried = {p for ps in (legs or {}).values() if isinstance(ps, list) for p in ps if isinstance(p, str)}
        if not timed_out or reported:
            return False
        if entry.built.events and not self.cfg.recheck_legs:   # the second look at the legs is part of sending again
            return False
        if unresponsive and any(h.get("admin") in unresponsive for h in held or []):   # `timeout` holds the instrument of that admin: the block is undone
            return False
        if carried and not (unresponsive and not carried & set(unresponsive)):
            return False
        same = chain.get("contractId") == entry.built.chain["contractId"] and chain["headHash"].lower().removeprefix("0x") == entry.built.head.lower().removeprefix("0x")
        return bool(same)

    def may_resend_found(self, u: dict, found: dict | None, how: str, chain: dict) -> bool:
        """`may_resend` for a command that was in doubt: its failed completion, or no completion for the whole window (nobody is blamed for that one)."""
        timed = found is None or confirmation_timeout(found.get("reason"))
        return self.may_resend(self.doubt, u["hash"], timed, (found or {}).get("unresponsive"), bool(found and found.get("reportedByParticipant")),
                               None if found is None else u.get("legParties"), chain, u.get("heldLegs"))

    def may_resend_answered(self, entry: "InFlight", sub: Submission, timed_out: bool, unresponsive, reported) -> bool:
        """`may_resend` for an Advance whose failed answer came at once (a rejection, or no reply and then its failed completion): the head is read now."""
        if not self.cfg.resend_after_timeout or not timed_out or entry.resends or self.stop.is_set():
            return False
        try:
            chain = Ledger(self.cfg).head()
        except Exception:   # nothing is known of Canton now: the block is undone, as before
            return False
        return self.may_resend(entry, sub.built.block_hash, timed_out, unresponsive, reported, sub.report.get("legParties"), chain, sub.report.get("heldLegs"))

    def resend_block(self, u: dict, how: str) -> None:
        """The command in doubt failed on a timeout and `may_resend` said yes: the block goes back to the head of the flight, proven, and the next step sends it again. Its command is
        dropped from the record already, so a crash from here on is settled by the next start's `restore` (reth on Canton's head, every transaction in the pool)."""
        entry, self.doubt = self.doubt, None
        self.failures = 0
        self.unresolved = None
        entry.resends += 1
        entry.state = PROVEN
        self.flight.insert(0, entry)
        self.journal.event("resent", attempt=u.get("attempt"), number=u["number"], command_id=u["commandId"], via=how)
        self.held = None
        self.emit({"resend": True, "number": u["number"], "blockHash": u["hash"], "commandId": u["commandId"], "via": how})
        self.write_status()

    def abandon(self) -> None:
        """A stop (SIGTERM) cuts nothing more, and the step in progress, a submit included, has finished. The blocks still in flight are given up: their
        proofs are given up (one not yet on a prover is never sent; one already running finishes on its own and its result is dropped), and their transactions stay in the kept file: the
        next start sends them to reth's pool again, in block order, and cuts them on Canton's head (it closes their attempts as restarted; an empty block has nothing kept, so its attempt is closed here).
        An Advance in its thread is never given up mid-call: it is waited for and its answer booked, and what cannot be booked stays in the record for
        the next start. No further block is submitted."""
        if self.sending is not None:
            self.sending.thread.join()
            try:
                self.finish_send(self.clock())
            except Exception as e:   # the record stays: the next start settles the command by its id
                print(f"the answer of the last Advance could not be booked, the next start will settle it: {e}", file=sys.stderr)
        for entry in self.flight:
            if entry.proving is not None:
                entry.proving.ticket.cancel()
            if not entry.pairs and not entry.attempt.closed:   # an empty block (a heartbeat) has no kept entry for the next start to close it by
                entry.attempt.closed = True
                self.close_attempts([(self.journal.run_id, entry.attempt.seq)])
        self.given_up = True

    def status(self, state: str = "running") -> dict:
        found = super().status(state)
        found["inFlight"] = [] if self.given_up else [
            {"number": e.number, "hash": e.hash, "attempt": e.attempt.seq, "state": e.state,
             "prover": e.proving.ticket.prover if e.proving is not None else None}
            for e in self.flight]
        if self.head_fault:
            found["headFault"] = self.head_fault
        if self.sending is not None:
            found["submitting"] = self.sending.entry.number
        return found

    # -- the loop
    def step(self) -> None:
        self.drain_shadow()
        now = self.clock()
        attempt = fault = None   # `fault`: (error, attempt) of a cut that failed while blocks were in flight
        for h in [h for h, until in self.excluded.items() if until <= now]:
            del self.excluded[h]
            self.excluded_why.pop(h, None)
            if self.held:
                self.held["next"] = 0   # a transaction that was held back may go in now
        try:
            # While an Advance is in its thread the record is on disk and says nothing about doubt: "in progress" and "in doubt" are held in memory
            # (`self.sending`, `self.unresolved`). A record is read only when none of this process's own is in progress: at the start, or after
            # a settle that failed before it cleared it.
            if self.unresolved is None and self.sending is None and unresolved_path(self.cfg).exists():   # a command in doubt that this process does not know yet
                self.load_unresolved()
                if self.unresolved is None:   # not readable: nothing is built while it exists
                    self.write_status()
                    self.wait(max(self.idle, 1.0))
                    return
            if self.unresolved:
                return self.settle_unknown()
            self.custody_step()
            self.open_step()
            if self.back_pending:   # nothing is cut, submitted or cleared until the failed block's transactions are back in the pool
                return self.finish_back()
            if self.unwind_pending:   # nothing is cut, submitted, sent again or cleared until reth is on `last` and its transactions are back in the pool
                return self.finish_unwind()   # that is all this step does
            elif not self.flight and saved_path(self.cfg).exists():   # a block cut short by a restart or a fault: its transactions go back to reth first
                self.restore()
            if self.sending is not None and self.sending.done.is_set():   # Canton has answered: booked before anything is cut
                attempt = self.sending.entry.attempt
                return self.finish_send(now)
            self.collect()
            if self.flight and self.flight[0].state == PROVEN and self.sending is None and not self.stop.is_set():
                # A block whose proof is in goes to Canton before the next block is cut: the cut and the build of the next block take their own time
                # (the pool is read, the block is built and prechecked), and the proven block must not wait for them. Same head check, same send,
                # same unwinds as below; only the order changes. The step goes on to the cut decision, with this block as the one being submitted.
                oldest = self.flight[0]
                self.check_head(oldest)   # fails closed: nothing is submitted, and the step ends in the failure back-off
                attempt = oldest.attempt
                self.start_send(oldest)
                attempt = None   # the Advance is out in its thread and answers for itself: a failure in the cut decision below is not this attempt's
                if self.k > 1:
                    self.write_status()   # the block is shown as submitting while its Advance is out
            blocked, cut, trigger = self.cut_blocked(), False, None
            if self.stop.is_set():   # a signal: nothing more is cut
                blocked = "stopping"
            if blocked is None:
                self.pause = 0.0
                trigger = "heartbeat" if self.control else self.due(now)   # a waiting conviction needs its control block whatever the pool holds
                if trigger == "heartbeat" and self.flight:   # an empty block above blocks in flight shows nothing new: the heartbeat waits for nothing in flight
                    trigger = None
                if trigger is not None:
                    cut = True
                    attempt = self.new_attempt(trigger, now)
                    try:
                        result = self.cut(attempt, trigger)
                    except Exception as e:
                        if not self.flight or self.unresolved is not None or self.back_pending or self.unwind_pending:
                            raise
                        # A block that fails while it is cut affects that block only: the failure is reported after the oldest block has had its turn
                        fault, attempt, cut = (e, attempt), None, False
                        result = None
                    else:
                        if result is not None:   # nothing to settle
                            return self.settle_result(result, [], now)
                        attempt = None   # the block is in flight: a later fault in this step is not its own
                        if self.k > 1:
                            self.write_status()   # the status lists the new block now, not at the next idle write
            if not self.flight:
                if now - self.last_written >= 5:   # tells a monitor the loop is alive
                    self.write_status()
                self.wait(min(self.idle, 1.0) if blocked == "no prover is up" and self.idle > 0 else 1.0 if blocked == "no prover is up"
                          else min(self.idle, self.pause) if self.pause > 0 else self.idle)
                return
            if self.stop.is_set():   # a signal, in this step or before it: no proof is waited for and no submit begins; the blocks in flight are given up (`abandon`)
                if fault:
                    self.tell_cut_failed(fault)
                return
            oldest = self.flight[0]
            full = len(self.flight) >= self.k
            if oldest.state == SUBMITTING:   # its Advance is in its thread
                attempt = oldest.attempt
                if cut and not full:   # the next step may cut another
                    return
                if fault and not full:
                    return self.cut_failed(fault)
                return self.wait_send(now, full)
            if oldest.state == PROVING:
                if cut and not full:   # the next step may cut another
                    return
                if not full:
                    if fault:   # the failed cut ends the step in the failure back-off
                        return self.cut_failed(fault)
                    if now - self.last_written >= 5:
                        self.write_status()
                    self.wait(self.idle)
                    return
                while not oldest.proving.ticket.done.wait(0.2):   # nothing more can be cut: the oldest is what everything waits for, and a signal ends the wait
                    if self.stop.is_set():
                        if fault:
                            self.tell_cut_failed(fault)
                        return
                self.collect()
                if self.stop.is_set():   # the signal came as the proof did: the proof is not sent
                    if fault:
                        self.tell_cut_failed(fault)
                    return
            if oldest.state == FAILED:
                attempt = self.attempt = oldest.attempt
                self.unwind(oldest.error, oldest)
                raise oldest.error
            if oldest.state == PROVEN:   # only the oldest is ever submitted; a later block that is proven waits here for its turn
                self.check_head(oldest)   # fails closed: nothing is submitted, and the step ends in the failure back-off
                attempt = oldest.attempt
                self.start_send(oldest)
                if self.k > 1:
                    self.write_status()   # the block is shown as submitting while its Advance is out
                if fault:   # the failed cut ends the step in the failure back-off, while the Advance is on its way
                    return self.cut_failed(fault)
                return self.wait_send(now, full)
            if fault:
                return self.cut_failed(fault)
            self.wait(self.idle)   # the oldest is not finished with its proof
        except Exception as e:   # not a block Canton answered: reth, the ledger, the prover or the pending check failed
            if fault:   # the failed cut is told first; this failure ends the step in the back-off
                self.tell_cut_failed(fault)
            if attempt:
                attempt.failed(failure_report(e)["error"], e)
            if isinstance(e, ProvingError):
                self.proof_failed(e, now)
            if isinstance(e, (ForeignHead, ReaderMissing)):   # nothing here knows what to build on, or the --read-as is wrong: the producer ends, with its status naming why
                self.fatal = str(e)
                self.stop.set()
            self.fail(failure_report(e, attempt.number if attempt else None))

    def cut_failed(self, fault: tuple, wait: bool = True) -> None:
        """A block that failed while it was cut, with blocks in flight: reported, and the step ends in the failure back-off (`wait` False: one
        was taken already for another failure of the step)."""
        if wait:
            fault[1].failed(failure_report(fault[0])["error"], fault[0])
            self.fail(failure_report(fault[0], fault[1].number))
        else:
            self.tell_cut_failed(fault)

    def tell_cut_failed(self, fault: tuple) -> None:
        """The report of a failed cut, with no back-off of its own."""
        report = failure_report(fault[0], fault[1].number)
        fault[1].failed(report["error"], fault[0])
        self.note_lost(report.get("lostTransactions"), self.clock())
        self.emit(report)

    def settle_result(self, result: dict, pairs: list, now: float) -> None:
        """What `Producer.step` does with the answer of a block."""
        failing = not result.get("skipped") and result["committed"] is False and not result.get("rejected")
        if not failing:
            self.note_lost(result.get("lostTransactions"), now)   # `fail` notes its own
        if "proveSeconds" in result:
            self.proof_passed([h.lower() for h in result.get("transactions", result.get("keptTransactions", []))], now)
        if result.get("skipped"):
            self.skipped(result, now)
        elif failing:
            self.fail(result)   # Canton did not take it, but did not refuse it either: the service failed, the block may be fine
        else:
            self.record(result, pairs)

    def new_attempt(self, trigger: str, now: float) -> "Attempt":
        exclude_reason, idle_ms = self.cut_reason(trigger, now)
        self.attempt_seq += 1
        attempt = self.attempt = Attempt(self.journal, self.attempt_seq, {
            "strategy": "on_demand", "cut_reason": exclude_reason, "pool_waiting": self.snapshot, "idle_before_cut_ms": idle_ms,
            "in_flight_at_cut": len(self.flight)}, in_flight=len(self.flight))
        self.waiting_since = None
        return attempt

    # -- cutting
    def cut(self, attempt: "Attempt", trigger: str) -> "dict | None":
        """Cuts a block, builds it on the newest block in flight (on Canton's head with none) and sends it to a prover. Returns the answer
        {"skipped": true, ...} for a block with nothing to settle, and None for a block that is now in flight."""
        exclude = set(self.excluded) | {h for h in self.suspects if h != self.probe} | self.hunt_out()
        if self.control:   # the control block: without the candidates, and made even when it holds nothing, to see the prover work
            exclude |= {self.control["tx"]}
        with connect(self.cfg.ws_url, max_size=None) as ws:
            reth = Reth(self.cfg, ws)
            if self.flight:
                tip = self.flight[-1]
                chain = {**tip.built.chain, "headNumber": tip.number, "headHash": tip.hash[2:]}   # the contract it names is the one Canton had before the tip
                base = tip.hash
            else:
                self.leg_wait = False   # on Canton's head the leg that waited goes in, with today's checks
                chain = self.read_head(attempt)
                if self.last and int(chain["headNumber"]) < self.last[0]:   # a read that lags this process's own last commit: reth never goes below it
                    raise HeadMismatch(f"Canton's head is block {chain['headNumber']}, below block {self.last[0]}, the last block this producer saw committed")
                base = "0x" + chain["headHash"]
                self.last = (int(chain["headNumber"]), base)
            n = int(chain["headNumber"]) + 1
            attempt.cut(n)
            if not self.flight:
                # reth's head, safe and finalized are Canton's head before anything is built (also after a crash).
                reth.forkchoice(base, base, base)
            lost_so_far: list = []
            try:
                built = build(self.cfg, reth, chain, base, exclude, prove_empty=trigger == "heartbeat", lost=lost_so_far, attempt=attempt, settled=self.settled,
                              defer_legs=bool(self.flight))
            except BaseException as e:
                self.back_to(reth, e, base, n, lost_so_far)
                raise
            pairs = list(reth.imported)
        self.hold_over_budget(built["leftOut"] if isinstance(built, dict) else built.left_out, self.clock())
        if waiting_legs(built["leftOut"] if isinstance(built, dict) else built.left_out):
            self.leg_wait = True
        if isinstance(built, dict):   # skipped: nothing to prove or submit
            return built
        entry = InFlight(attempt, built, pairs, on_tip=bool(self.flight))
        self.flight.append(entry)
        try:
            entry.proving, entry.state = start_proof(self.cfg, built, attempt), PROVING
        except Exception as e:   # a ProvingError, or the input or prove command that could not be run at all: handled when it is the oldest
            entry.error, entry.state = e, FAILED   # the step goes on to the oldest block: if this is it, it is unwound there, once
        return None

    def back_to(self, reth: Reth, e: BaseException, base: str, n: int, lost_so_far: list) -> None:
        """A block that was being built failed: reth goes back to the block it was built on, and only its own transactions go back to the pool."""
        try:
            reth.forkchoice(base, self.settled(), self.settled())
        except Exception as rewind:   # the error that brought us here is the one to report; the failed move back rides along as rewindError
            e.rewind_error = str(rewind) if isinstance(rewind, BuilderError) else f"{type(rewind).__name__}: {rewind}"
        e.lost_transactions = [*lost_so_far, *getattr(e, "lost_transactions", [])]
        moved = True
        # After a failed move back reth's head is still the failed block and says "nonce too low" for its transactions: they stay in the saved copy.
        if not getattr(e, "rewind_error", None):
            try:
                e.lost_transactions += put_back(reth, n)
                e.lost_transactions = list({x["transaction"]: x for x in reversed(e.lost_transactions)}.values())[::-1]   # each once
            except Exception:   # the saved copy stays: the next step sends it again
                moved = False
        else:
            moved = False
        if not moved and self.flight:   # with nothing in flight the next step restores from the saved copy
            self.back_pending = (base, n)
        if e.lost_transactions:
            e.lost_transactions = each_once(e.lost_transactions)
        else:
            del e.lost_transactions

    def finish_back(self) -> None:
        """The step after a build on the tip failed and reth was not taken back: reth goes to the tip, and the failed block's own saved
        transactions are sent again and cleared (the blocks in flight keep theirs)."""
        base, n = self.back_pending
        entries = [x for x in read_saved_entries(self.cfg) or [] if x.get("number") == n]
        with connect(self.cfg.ws_url, max_size=None) as ws:
            reth = Reth(self.cfg, ws)
            reth.forkchoice(base, self.settled(), self.settled())
            lost = resend(reth, [(x["hash"], x["raw"]) for x in entries])
        clear_saved(self.cfg, n)
        self.back_pending = None
        if lost:
            self.note_lost(lost, self.clock())
            self.emit({"recovered": len(entries), "lostTransactions": lost})

    # -- the proofs
    def collect(self) -> None:
        """A block whose proof has come back is proven, or failed."""
        for entry in self.flight:
            if entry.state == PROVING and entry.proving.ticket.done.is_set():
                try:
                    entry.proven, entry.state = finish_proof(self.cfg, entry.built, entry.proving, entry.attempt), PROVEN
                except Exception as e:   # a ProvingError, or a fault that is not the prover's (a proof file that cannot be read)
                    entry.error, entry.state = e, FAILED

    # -- the end of a block
    def refuse_foreign(self, got: str) -> None:
        """A head that is a block reth does not have ends the producer: nothing can be built or submitted on it."""
        with connect(self.cfg.ws_url, max_size=None) as ws:
            known = Reth(self.cfg, ws).call("eth_getBlockByHash", ["0x" + got, False])
        if not known:
            self.head_fault = f"Canton's head {got} is not a block reth has"
            raise ForeignHead(f"Canton's head is {got}, a block reth does not have: nothing can be built or submitted on it")

    def check_head(self, entry: "InFlight") -> None:
        """Before the Advance of a block that was built on another block in flight: Canton's head must be this block's parent. The block was cut on
        a contract that Canton has since replaced, so the Advance names the contract the head read now shows. A head that is not the parent is a
        read that lags the commit before it, or another writer on the chain. Nothing moves in either case, for going below a block that
        committed would build a different block at its height: the head is read again after the failure back-off, and nothing is cut meanwhile.
        A head that is a block reth does not have ends the producer."""
        if not entry.on_tip:   # cut with nothing in flight: its head was read at its cut
            return
        started = time.monotonic()
        chain = self.chain_after_commit(entry.number - 1, entry.built.head)
        if chain is not None:   # N's own ZkChain, its head the parent and still active: nothing to search
            entry.attempt.head_read = (round(time.monotonic() - started, 3), "commit")
            self.head_fault = None
            entry.built = dataclasses.replace(entry.built, chain=chain)
            return
        chain = Ledger(self.cfg).head()
        entry.attempt.head_read = (round(time.monotonic() - started, 3), "search")
        got, want = chain["headHash"].lower().removeprefix("0x"), entry.built.head.lower().removeprefix("0x")
        if got != want:
            self.refuse_foreign(got)
            self.head_fault = f"Canton's head is block {chain['headNumber']} ({got}), not block {entry.number - 1} ({want}), the parent of the block next to be submitted"
            raise HeadMismatch(self.head_fault)
        self.head_fault = None
        entry.built = dataclasses.replace(entry.built, chain=chain)

    def chain_after_commit(self, number: int, head_hash: str) -> dict | None:
        """The chain contract that the commit of block `number` (hash `head_hash`) created, when this process saw that commit and the contract is
        still the active one (`Ledger.chain_of_commit`); None otherwise, and then the head is read by the search."""
        seen = self.commit_seen
        if not self.cfg.head_from_commit or seen is None or seen[0] != number or seen[1].lower().removeprefix("0x") != head_hash.lower().removeprefix("0x"):
            return None
        try:
            return Ledger(self.cfg).chain_of_commit(number, head_hash, seen[2], seen[3])
        except Exception:   # whatever goes wrong here is the search's to answer
            return None

    def read_head(self, attempt: "Attempt") -> dict:
        """Canton's head for a block cut with nothing in flight: from the last commit this process saw when that contract is still the active one, else by the search."""
        started = time.monotonic()
        chain = self.chain_after_commit(*self.commit_seen[:2]) if self.commit_seen is not None else None
        source = "commit"
        if chain is None:
            chain, source = Ledger(self.cfg).head(), "search"
        attempt.head_read = (round(time.monotonic() - started, 3), source)
        return chain

    def note_commit(self, entry: "InFlight", report: dict) -> None:
        """A commit this process has seen: the next chain contract is read from its own transaction."""
        self.commit_seen = (entry.number, entry.hash, report.get("completionOffset"), report.get("updateId"))

    def wait_send(self, now: float, full: bool) -> None:
        """The Advance of the oldest block is in its thread. With every slot taken nothing else can be done, so the step waits for the answer (a
        signal ends the wait: `abandon` settles it); with a free slot it waits a moment for it, and the next step cuts if it can."""
        if full:
            while not self.sending.done.wait(0.2):
                if self.stop.is_set():
                    return
        else:
            self.sending.done.wait(min(self.idle, 0.2) if self.idle > 0 else 0.0)
        if self.sending.done.is_set():
            return self.finish_send(now)

    def start_send(self, entry: "InFlight") -> None:
        """Writes the oldest block's Advance down (the record, the `submitted` line) and sends it from a thread of its own. The thread makes HTTP
        calls and nothing else: reth, the journal and the files stay with this thread, which settles the answer in `finish_send`."""
        entry.state = SUBMITTING
        self.attempt = attempt = entry.attempt
        attempt.in_flight = len(self.flight) - 1
        try:
            with connect(self.cfg.ws_url, max_size=None) as ws:
                sub = prepare_submit(self.cfg, Reth(self.cfg, ws), entry.built, entry.proven, attempt, **({"resend": entry.resends} if entry.resends else {}))
        except BaseException as e:
            sent = unresolved_path(self.cfg).exists()   # the record is written before anything else can fail: it says whether the command may be out
            if entry.resends and not sent and attempt.closed and not isinstance(e, (KeyboardInterrupt, SystemExit)):   # the first send's last line is `answered`, so the block's end is told here: it did not commit
                self.journal.event("resolved", attempt=attempt.seq, outcome="not committed", via="resend")
            self.unwind(e, entry, sent=sent)
            raise
        self.sending = Sending(self.cfg, entry, sub)
        self.sending.thread.start()

    def finish_send(self, now: float) -> None:
        """Settles the answer of the Advance in its thread, in this thread, and books it. Then the next block is submitted if it is proven, and
        only then is the paid traffic of a commit read."""
        sending, self.sending = self.sending, None   # a settle that fails leaves the record on disk, and the next step reads it
        entry = sending.entry
        sending.thread.join()
        pairs: list = []
        self.attempt = entry.attempt
        try:
            if sending.error is not None:
                raise sending.error
            if not self.stop.is_set():
                self.collect()   # a proof that finished during the commit is not seen otherwise: the block would go a step late
            with connect(self.cfg.ws_url, max_size=None) as ws:
                reth = Reth(self.cfg, ws)
                reth.imported = list(entry.pairs)
                # Only a block that is proven and next in line gives a commit something to start before the paid traffic is read.
                follows = len(self.flight) > 1 and self.flight[1].state == PROVEN and not self.stop.is_set()
                result = settle_reply(self.cfg, reth, sending.sub, sending.reply, pairs, tip=self.flight[-1].hash,
                                      after_commit=(lambda reth: self.after_commit(entry, reth, sending.sub.report)) if follows else None,
                                      **({"again": lambda timed_out, unresponsive, reported: self.may_resend_answered(entry, sending.sub, timed_out, unresponsive, reported)} if self.cfg.resend_after_timeout else {}))
        except BaseException as e:
            self.unwind(e, entry, sent=True)
            raise
        if result.get("resend"):   # Canton did not answer in time and nothing was moved: the block stays at the head of the flight and the next step sends it again
            entry.resends += 1
            entry.state = PROVEN
            self.emit({"resend": True, "number": entry.number, "blockHash": entry.hash, "commandId": result["commandId"]})
            self.write_status()
            return
        if entry in self.flight:   # a commit has taken it out already (`after_commit`)
            self.flight.remove(entry)
            if result["committed"]:
                self.last = (entry.number, entry.hash)
                self.note_commit(entry, result)
        if result["committed"] is None:
            self.doubt = entry   # its command is in doubt: what is needed to send it again (`may_resend_found`)
        if result["committed"] is False:   # refused or not taken: reth is back at the block's parent, and the blocks above it are cancelled
            self.cancel_later(entry, result)
        self.settle_result(result, pairs, now)
        if self.send_fault is not None:   # the next block could not be submitted: the step ends in the failure back-off
            fault, self.send_fault = self.send_fault, None
            raise fault

    def after_commit(self, entry: "InFlight", reth: Reth, report: dict) -> None:
        """A commit is booked in reth and its record is gone: the block leaves the flight, and the next one is submitted if it is proven and Canton's
        head is its parent. Nothing here may fail the commit: a block that cannot go now goes at the next step, which says why."""
        self.flight.remove(entry)
        self.last = (entry.number, entry.hash)
        self.note_commit(entry, report)
        if self.stop.is_set() or self.unresolved is not None or self.back_pending or self.unwind_pending or not self.flight:
            return
        nxt = self.flight[0]
        if nxt.state != PROVEN:
            return
        try:
            self.check_head(nxt)   # a head that does not fit (or lags) is checked again, and said, by the next step
        except Exception:
            return
        try:
            self.start_send(nxt)   # a failure here has unwound the flight already: it is reported once the commit is booked
        except Exception as e:
            nxt.attempt.failed(failure_report(e)["error"], e)
            self.send_fault = e

    def cancel_later(self, culprit: "InFlight", result: dict) -> None:
        """The oldest block was not committed and `submit` has moved reth back to its parent: every later block is cancelled, and its transactions
        go back to the pool, in block order. After a failed move back reth is still on the tip, so nothing is sent and the copies stay."""
        later, self.flight = self.flight, []
        for entry in later:
            self.cancel(entry, culprit.attempt.seq)
        lost: list = [x for entry in later for x in entry.built.lost]   # what these blocks' own builds could not put back is reported too
        if result.get("rewindError"):   # reth is still on the tip: the next step moves it back and sends the copies
            self.unwind_pending = True
        if not later or result.get("rewindError"):
            if lost:
                result["lostTransactions"] = each_once([*result.get("lostTransactions", []), *lost])
            return
        self.unwind_pending = True   # until every transaction is sent again
        try:
            with connect(self.cfg.ws_url, max_size=None) as ws:
                reth = Reth(self.cfg, ws)
                for entry in later:
                    reth.imported = list(entry.pairs)
                    lost += put_back(reth, entry.number)
            self.unwind_pending = False
        except Exception as e:   # reth cannot be reached or the copies cannot be sent: they stay for the next step, and the answer is booked all the same
            result["rewindError"] = str(e) if isinstance(e, BuilderError) else f"{type(e).__name__}: {e}"
        if lost:
            result["lostTransactions"] = each_once([*result.get("lostTransactions", []), *lost])

    def restore(self, close: bool = True, canton_head: dict | None = None) -> None:
        """`Producer.restore`, after a check that Canton's head is not below the last block this process saw committed: reth never goes below it.
        A head below it is a read that lags, and nothing moves. The head that was read is the one `recover_saved` moves reth to."""
        chain = canton_head if canton_head is not None else Ledger(self.cfg).head()
        if self.last and int(chain["headNumber"]) < self.last[0]:
            raise HeadMismatch(f"Canton's head is block {chain['headNumber']}, below block {self.last[0]}, the last block this producer saw committed")
        super().restore(close, canton_head=chain)

    def finish_unwind(self) -> None:
        """The step after an unwind that did not finish. Canton's head must still be `last` (a head that is not is the fault of `check_head`, and
        nothing moves); then reth goes to it and the kept transactions are sent again, and only then is the file cleared."""
        chain = Ledger(self.cfg).head()
        got = chain["headHash"].lower().removeprefix("0x")
        want = self.last[1].lower().removeprefix("0x")
        if got != want:
            self.refuse_foreign(got)   # a head reth does not have is not waited out
            self.head_fault = f"Canton's head is block {chain['headNumber']} ({got}), not block {self.last[0]} ({want}), the block reth goes back to"
            raise HeadMismatch(self.head_fault)
        self.head_fault = None
        self.restore(close=False, canton_head=chain)
        self.unwind_pending = False

    def cancel(self, entry: "InFlight", depends_on: int | None) -> None:
        """A block in flight that an earlier block's failure takes down: its proof is dropped and its attempt gets its last line (`depends_on`: the
        earlier block's attempt)."""
        if entry.proving is not None:
            entry.proving.ticket.cancel()
        entry.attempt.closed = True
        self.journal.event("cancelled", attempt=entry.attempt.seq, number=entry.number, depends_on=depends_on,
                           reason="an earlier block did not commit")

    def unwind(self, e: BaseException, culprit: "InFlight", sent: bool = False) -> None:
        """The oldest block failed: reth goes back to the last block Canton committed, every transaction of the blocks in flight goes back to
        the pool in block order, and the blocks above the failed one are cancelled. `sent`: its Advance went out (or may have), and the record that
        is on disk makes the next step settle it, so reth does not move."""
        if sent:
            if culprit in self.flight:
                self.flight.remove(culprit)
            return
        blocks, self.flight = self.flight, []
        for entry in blocks:
            if entry is not culprit:
                self.cancel(entry, culprit.attempt.seq)
        last = self.settled()
        e.lost_transactions = [*culprit.built.lost, *(x for entry in blocks if entry is not culprit for x in entry.built.lost), *getattr(e, "lost_transactions", [])]
        self.unwind_pending = True   # until reth is on `last` and every transaction is sent again
        try:
            with connect(self.cfg.ws_url, max_size=None) as ws:
                reth = Reth(self.cfg, ws)
                try:
                    reth.forkchoice(last, last, last)
                except Exception as rewind:   # the error that brought us here is the one to report; the failed move back rides along as rewindError
                    e.rewind_error = str(rewind) if isinstance(rewind, BuilderError) else f"{type(rewind).__name__}: {rewind}"
                if not getattr(e, "rewind_error", None):
                    try:
                        for entry in blocks:
                            reth.imported = list(entry.pairs)
                            e.lost_transactions += put_back(reth, entry.number)
                        e.lost_transactions = each_once(e.lost_transactions)
                        self.unwind_pending = False
                    except Exception:   # the saved copy stays for the next step
                        pass
        except Exception as down:   # reth cannot be reached: the next step does it all
            e.rewind_error = str(down) if isinstance(down, BuilderError) else f"{type(down).__name__}: {down}"
        if e.lost_transactions:
            e.lost_transactions = each_once(e.lost_transactions)
        else:
            del e.lost_transactions


def settle_once(cfg: Config, result: dict, sleep=time.sleep) -> dict:
    """`once` after a block whose Advance had no answer: waits, in this process, for the command's own outcome (its completion, or the end of
    the window it can commit in, then Canton's head) and returns the result as if Canton had answered: committed, or not committed
    (the block's transactions are back in reth's pool and reth is on Canton's head). If it cannot be settled, the result stays unknown."""
    u = {**result["resolve"], "since": result["resolve"]["submittedAt"]}
    pairs = read_saved(cfg) or []
    while True:
        try:
            committed, lost, how, info = resolve_unknown(cfg, u, pairs)
        except Unresolved:
            sleep(2)
            continue
        except Exception as e:   # Canton's head or reth cannot be reached: still not known, and reth is left where it is
            return {**result, "reason": f"{result['reason']}; and it could not be settled ({e})"}
        break
    settled = {k: v for k, v in result.items() if k not in ("resolve", "reason")}
    if lost:
        settled["lostTransactions"] = [*result.get("lostTransactions", []), *lost]
    if committed:
        return {**settled, "committed": True, "resolved": how, **info, "transactions": result["keptTransactions"]}
    return {**settled, "committed": False, "rejected": False, "resolved": how,
            "reason": f"{result['reason']}; settled as not committed ({how})"}


def produce(cfg: Config, args) -> int:
    stop = threading.Event()
    def on_signal(signum, frame):   # the block in progress finishes; a second signal acts as usual
        stop.set()
        signal.signal(signal.SIGTERM, signal.SIG_DFL)
        signal.signal(signal.SIGINT, signal.SIG_DFL)
    signal.signal(signal.SIGTERM, on_signal)
    signal.signal(signal.SIGINT, on_signal)
    cfg.stop = stop
    for pool in (cfg.pool, cfg.stark_pool):
        if pool is not None:
            pool.stop = stop
    if cfg.shadow is not None:
        cfg.shadow.stop = stop
    engine = Pipeline if args.max_in_flight > 1 else Producer   # one block at a time keeps the code path it has always had
    producer = engine(cfg, stop, args.idle_ms / 1000, args.heartbeat_seconds, args.status_file, args.exclude_cooldown_seconds,
           gather_ms=args.gather_ms, no_blame_limit=args.timeout_no_blame_limit, test=args.test, source_commit=source_commit(), max_in_flight=args.max_in_flight)
    checking = None
    if args.leg_check_port:   # the leg check: a service of its own threads beside the loop, on this machine only
        checking = LegCheckServer(cfg, args.leg_check_port)
        threading.Thread(target=checking.serve_forever, name="leg-check", daemon=True).start()
    try:
        producer.run()
    finally:
        if checking is not None:
            checking.shutdown()
            checking.server_close()
    return 1 if getattr(producer, "fatal", None) else 0


def source_commit() -> str:
    """The commit this code was started from, for the journal's `run_started` line: CZE_SOURCE_COMMIT, else git's, else "unknown"."""
    if os.environ.get("CZE_SOURCE_COMMIT"):
        return os.environ["CZE_SOURCE_COMMIT"]
    try:
        done = subprocess.run(["git", "-C", str(ROOT), "rev-parse", "HEAD"], capture_output=True, text=True, timeout=5)
        return done.stdout.strip() or "unknown" if done.returncode == 0 else "unknown"
    except (OSError, subprocess.SubprocessError):
        return "unknown"


class Arguments(argparse.ArgumentParser):
    def error(self, message):
        raise BuilderError(f"bad arguments: {message}")


def parser() -> argparse.ArgumentParser:
    ap = Arguments(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("command", choices=["once", "run", "custody-clear"])
    ap.add_argument("mode", nargs="?", choices=["dry-run", "run"], help="custody-clear only: dry-run shows the stop it would clear, run clears it")
    ap.add_argument("--exclude", action="append", default=[], metavar="TX_HASH", help="once only: leave this transaction (and its sender's later ones) out")
    ap.add_argument("--read-as", action="append", default=[], metavar="PARTY", help="also read the contracts this party sees (repeatable); the builder still acts only as itself")
    ap.add_argument("--venue", action="append", default=[], metavar="PARTY", help="a venue the builder trusts (repeatable): the allocation of that venue's trade may be one the builder cannot see and only a disclosed contract shows. For any other venue the allocation must be visible to the builder and is checked")
    ap.add_argument("--twin-registry-url", metavar="URL", default=os.environ.get("CZE_TWIN_REGISTRY_URL", ""), help="the twin registry service (apps/twin/registry) that gives the parts of a lock's id, so that a payment into a registered vault gets its lock leg (also CZE_TWIN_REGISTRY_URL; empty: no lock leg is attached)")
    ap.add_argument("--registry", action="append", default=[x for x in os.environ.get("CZE_TOKEN_REGISTRIES", "").split(",") if x.strip()], metavar="ADMIN=URL",
                    help="the token registry (the root of its CIP-0056 off-ledger API; for Canton Coin the validator's scan proxy) of the instruments of the party ADMIN (repeatable, also CZE_TOKEN_REGISTRIES, comma separated): a deposit, withdrawal, payment or trade leg of such an instrument gets the registry's choice context, and the contracts it names are disclosed with the Advance. An instrument with no registry here gets none")
    ap.add_argument("--registry-token-file", action="append", default=[x for x in os.environ.get("CZE_TOKEN_REGISTRY_TOKEN_FILES", "").split(",") if x.strip()], metavar="ADMIN=FILE",
                    help="a file with the bearer token that the registry of ADMIN wants (repeatable, also CZE_TOKEN_REGISTRY_TOKEN_FILES, comma separated); sent to that registry only")
    ap.add_argument("--expiring-instrument", action="append", default=[], metavar="ADMIN",
                    help="an instrument whose holdings run out (for Canton Coin its admin, the DSO party; repeatable) needs a --registry and --registry-token-file of its own, which the builder asks for the open rounds. A deposit of it must have "
                         "--custody-floor-days of holding life, a withdrawal leaves zero or at least that in the bridge and takes its inputs nearest expiry first, and every withdrawal's effect on custody is checked. Default: none")
    ap.add_argument("--receipts", action="store_true", default=os.environ.get("CZE_RECEIPTS", "") == "1",
                    help="a deposit may be settled by a Receipt, a transfer to the gateway that it accepted (also CZE_RECEIPTS=1), and the status file counts the open receipts and payouts. Needs package 0.6.0, pinned with --package-id. Default: off")
    ap.add_argument("--held-deposits", action="store_true", default=os.environ.get("CZE_HELD_DEPOSITS", "") == "1",
                    help="a deposit may be settled by a HeldLeg, which accepts the transfer to the gateway that the gateway noted (a HeldDeposit) inside the Advance (also CZE_HELD_DEPOSITS=1). "
                         "The builder reads the held deposits and the pending transfers as the gateway (--read-as), asks the coin's registry for the accept's choice context, holds a sender that takes its "
                         "transfer back or lets it end while the block is proven, and holds an instrument whose admin does not confirm. Needs package 0.8.0, pinned with --package-id. Default: off")
    ap.add_argument("--payout-offers", action="store_true", default=os.environ.get("CZE_PAYOUT_OFFERS", "") == "1",
                    help="a withdrawal is a payout leg (also CZE_PAYOUT_OFFERS=1): the gateway records a Payout that Rome pays after the block as a token standard transfer offer, so the receiver needs no standing acceptance "
                         "and no holdings or choice context are named. Needs package 0.6.0, pinned with --package-id. Default: off, a withdrawal is the 0.5.0 leg")
    ap.add_argument("--custody-floor-days", type=float, default=30, metavar="DAYS", help="days of holding life, at the newest open round's rate, a deposit of an --expiring-instrument must have (default 30); a withdrawal leaves custody at zero or at least this much")
    ap.add_argument("--custody-due-days", type=float, default=7, metavar="DAYS", help="a custody holding with less life than this left shows as due in the status file (default 7)")
    ap.add_argument("--custody-alert-days", type=float, default=3, metavar="DAYS", help="... and as alert with less than this (default 3); alert < due < floor")
    ap.add_argument("--max-transfer-inputs", type=int, default=50, metavar="N", help="the most holdings one transfer of an --expiring-instrument takes (default 50); the open round's maxNumInputs is the other limit")
    ap.add_argument("--party-token-file", metavar="FILE", default=os.environ.get("CZE_PARTY_TOKEN_FILE", ""),
                    help="no longer used (also CZE_PARTY_TOKEN_FILE): a lock's receiver is checked by its TwinAcceptance, not by a party lookup; the option is still accepted so that start scripts keep working")
    ap.add_argument("--hosted-on", action="append", default=[x for x in os.environ.get("CZE_HOSTED_ON", "").split(",") if x.strip()], metavar="PARTICIPANT_ID",
                    help="a participant the operator lists (repeatable, also CZE_HOSTED_ON, comma separated; the id as the participant names itself, PAR::name::1220...): a leg is taken only when every party whose confirmation it needs "
                         "(the depositor, the withdrawal's receiver, the parties of payment terms and of a venue trade, a lock's receiver, a redeemer) is hosted with the right to confirm on one of them, so that an outside party's "
                         "participant that does not answer cannot hold a block up. Empty (the default): where parties are hosted is not checked")
    ap.add_argument("--hosting-token-file", dest="hosting_auth_file", metavar="FILE", default=os.environ.get("CZE_HOSTING_TOKEN_FILE", ""),
                    help="a file with the bearer token the --hosted-on lookup is made with (also CZE_HOSTING_TOKEN_FILE), read again for each lookup. Empty (the default): the ledger user's token. The lookup of a party the token does not "
                         "act or read as needs the right to read as any party, or participant admin or identity-provider admin: a user that has it can be used for this lookup alone")
    ap.add_argument("--leg-check-port", type=int, default=int(os.environ.get("CZE_LEG_CHECK_PORT", 0)), metavar="PORT",
                    help="run: serve the leg check on 127.0.0.1:PORT (also CZE_LEG_CHECK_PORT; 0, the default: not served): the public RPC asks it, before it sends a transaction to reth's pool, whether a leg the transaction would record has "
                         "no Canton side, and refuses the transaction with the reason when it has none, so that it is not accepted and then never mined")
    ap.add_argument("--disclosed", metavar="FILE", help="a JSON list of disclosed contracts, passed with Advance as they are")
    ap.add_argument("--max-block-tx-bytes", type=int, default=65536, help="the most raw transaction bytes a block is offered (default 65536: about 130 KB of Advance argument, about 6 s of our participant's work; raise it when the participant's per-KB cost falls)")
    ap.add_argument("--target-gas-limit", type=int, default=None, metavar="GAS", help="ask reth to move the block gas limit toward this (it moves each block by less than 1/1024 of the parent's, and stops at the target); never more than the chain's gasCap, read from Canton for every block, and a target above it is held at it with a journal line. Default: none asked")
    ap.add_argument("--prover", action="append", default=[], metavar="NAME=URL", help="a prover: the URL of one ZisK coordinator (repeatable; also CZE_PROVERS, comma-separated). Each takes one block at a time. With two or more, a block that fails goes once to another prover and a prover that cannot be reached is left alone for a while. None, or one: the prove command alone, as ever")
    ap.add_argument("--prove-timeout", type=float, default=float(os.environ.get("CZE_PROVE_TIMEOUT", DEFAULT_TIMEOUT)), metavar="SECONDS", help=f"how long one proof may take before it is given up (default {DEFAULT_TIMEOUT:g}; also CZE_PROVE_TIMEOUT)")
    ap.add_argument("--prover-cooldown-max-seconds", type=float, default=float(os.environ.get("CZE_PROVER_COOLDOWN_MAX_SECONDS", COOLDOWN_MAX)), metavar="SECONDS", help=f"with two or more provers: the longest a prover that went down is left alone (default {COOLDOWN_MAX:g}; also CZE_PROVER_COOLDOWN_MAX_SECONDS; the cool-down starts at {COOLDOWN_START:g} and doubles after each new fault up to this; at least {COOLDOWN_START:g})")
    ap.add_argument("--no-worker-retry-seconds", type=float, default=float(os.environ.get("CZE_NO_WORKER_RETRY_SECONDS", NO_WORKER_RETRY_MAX)), metavar="SECONDS", help=f"with one prover: the longest wait before it is asked again after its coordinator said it has no ready worker (default {NO_WORKER_RETRY_MAX:g}; also CZE_NO_WORKER_RETRY_SECONDS; the waits start at 30 and double up to this)")
    ap.add_argument("--prover-input-dir", metavar="DIR", help="a folder the provers' machines also see: the input is copied there for each proof and its path is given to the prover (default: the input's own path is given)")
    ap.add_argument("--archive-put-cmd", metavar="CMD", default=os.environ.get("CZE_ARCHIVE_PUT_CMD", ""),
                    help="the command that stores a proof object in the archive (also CZE_ARCHIVE_PUT_CMD), run as `CMD <file> <class> <sha256>` with class `leaf` (the proof) or `block` (its manifest, named by CZE_ARCHIVE_NAME); it exits 0 only after the object is durably stored and read back with that SHA-256. "
                         "The Advance of a STARK block is sent only after it has exited 0 for both; a failed put is tried again with back-off. Needed before a STARK block can be sent. A PLONK block is never archived")
    ap.add_argument("--proof-push-url", action="append", default=[x for x in os.environ.get("CZE_PROOF_PUSH_URLS", "").split(",") if x.strip()], metavar="URL",
                    help="the base URL of a sidecar's proof put listener (repeatable, also CZE_PROOF_PUSH_URLS, comma separated): a STARK block's proof is put to `URL/api/v1/proof/<sha256>` before the Advance. A push that fails is no error: the sidecar pulls what it misses. Needs --proof-push-token-file")
    ap.add_argument("--proof-push-token-file", metavar="FILE", default=os.environ.get("CZE_PROOF_PUSH_TOKEN_FILE", ""), help="the file with the bearer token of those pushes (also CZE_PROOF_PUSH_TOKEN_FILE), read again for each push")
    ap.add_argument("--stark-prover", action="append", default=[x for x in os.environ.get("CZE_STARK_PROVERS", "").split(",") if x.strip()], metavar="SPEC",
                    help="a prover of the STARK pool: `name=URL` or a URL (repeatable, also CZE_STARK_PROVERS, comma separated). With it the STARK blocks go to this pool and the PLONK blocks to the one of --prover; the kind decides the pool, "
                         "and a block never goes to the other one: if this pool is down the block waits. Needs --archive-put-cmd. Not given: both kinds use the --prover pool, as before")
    ap.add_argument("--shadow-prover", default=os.environ.get("CZE_SHADOW_PROVER", "").strip() or None, metavar="SPEC",
                    help="run: the prover of the shadow job (also CZE_SHADOW_PROVER; `name=URL` or a URL): after every --shadow-every'th committed PLONK block the STARK proof of the same block is made on it, in the background, "
                         "checked, put with class `shadow`, pushed to the scratch sidecar and verified there. A job is dropped when the prover is busy; none starts once --stark-from is set. Needs --archive-put-cmd, "
                         "--shadow-sidecar-put-url, --shadow-sidecar-verify-url and --proof-push-token-file")
    ap.add_argument("--shadow-every", type=int, default=int(os.environ["CZE_SHADOW_EVERY"]) if os.environ.get("CZE_SHADOW_EVERY", "").strip() else None, metavar="K",
                    help="the shadow job takes every K'th committed PLONK block (also CZE_SHADOW_EVERY; default 1 with --shadow-prover)")
    ap.add_argument("--shadow-sidecar-put-url", default=os.environ.get("CZE_SHADOW_SIDECAR_PUT_URL", "").strip(), metavar="URL",
                    help="the base URL of the scratch sidecar's proof put listener (also CZE_SHADOW_SIDECAR_PUT_URL); the shadow proof is put to `URL/api/v1/proof/<sha256>` with the token of --proof-push-token-file")
    ap.add_argument("--shadow-sidecar-verify-url", default=os.environ.get("CZE_SHADOW_SIDECAR_VERIFY_URL", "").strip(), metavar="URL",
                    help="the scratch sidecar's extension endpoint (also CZE_SHADOW_SIDECAR_VERIFY_URL), such as http://127.0.0.1:7011/api/v1/external-call (a URL with no path gets that route): the builder sends it the verify3 line of the shadow proof")
    ap.add_argument("--stark-from", type=int, default=int(os.environ["CZE_STARK_FROM"]) if os.environ.get("CZE_STARK_FROM", "").strip() else None, metavar="N",
                    help="a block numbered N or above is proven as a STARK (also CZE_STARK_FROM): the prove command is asked for kind `stark`, the proof is put to the archive and pushed, and the Advance carries its SHA-256 and an empty proofHex. "
                         "A chain whose record has a hashChain gets STARK blocks whatever this says. Default: PLONK until the record says otherwise")
    ap.add_argument("--prover-lock", metavar="FILE", default=os.environ.get("CZE_PROVER_LOCK", "").strip(),
                    help="a file the prove command holds a flock on for each leaf job (also CZE_PROVER_LOCK): the checkpointer's folds take the same lock, so one GPU serves both and a leaf due during a fold waits for that fold only. Off by default")
    ap.add_argument("--pause-at", type=int, default=int(os.environ["CZE_PAUSE_AT"]) if os.environ.get("CZE_PAUSE_AT", "").strip() else None, metavar="N",
                    help="run: cut and send no block numbered N or above until the file pause-at-N.release is in the work folder (also CZE_PAUSE_AT); blocks below N go on. Unset in normal runs")
    ap.add_argument("--proof-check-cmd", metavar="CMD", default=os.environ.get("CZE_PROOF_CHECK_CMD", "zk-sidecar proof-facts"),
                    help="the check that a STARK proof is this block's (also CZE_PROOF_CHECK_CMD): run as `CMD <proof file>`, it prints `ok <programVK> <rootC> <blockHash>` or `no <reason>`. Default: the sidecar's `zk-sidecar proof-facts`, which needs its `--key` arguments, so it is given them here")
    ap.add_argument("--max-in-flight", type=int, default=int(os.environ.get("CZE_MAX_IN_FLIGHT", 1)), metavar="K", help="run: the most blocks made and not yet final at once (default 1; also CZE_MAX_IN_FLIGHT). At most one more than the number of provers")
    ap.add_argument("--idle-ms", type=int, default=500, help=f"run: how long to wait between looks at an empty pool (at least {MIN_IDLE_MS})")
    ap.add_argument("--strategy", default=os.environ.get("CZE_BLOCK_STRATEGY", "on_demand"), help=f"run: when a block is cut: {', '.join(STRATEGIES)} (default; also CZE_BLOCK_STRATEGY)")
    ap.add_argument("--gather-ms", type=float, default=0, help="run: after a transaction reaches an idle pool, wait this long for more before cutting (0: cut at once)")
    ap.add_argument("--heartbeat-seconds", "--empty-every-seconds", dest="heartbeat_seconds", type=float, default=0,
                    help="run: make an empty block when none was made for this long (0: never; --empty-every-seconds is the old name)")
    ap.add_argument("--precheck", action="store_true", default=os.environ.get("CZE_PRECHECK") == "1", help="before a block is proven, run it in the fast ZisK emulator and keep it within the budgets below; a block over them is cut back to the longest prefix that fits (also CZE_PRECHECK=1). Off by default: the builder is then as it was")
    ap.add_argument("--ziskemu", default=os.environ.get("CZE_ZISKEMU"), metavar="CMD", help="the emulator program for --precheck (default: $ZISK_DIR/bin/ziskemu if it is there, else ziskemu on the PATH; also CZE_ZISKEMU)")
    ap.add_argument("--guest-elf", default=os.environ.get("CZE_GUEST_ELF"), metavar="FILE", help="the guest ELF for --precheck: the file the prover uses (default: CZE_GUEST_ELF, else the one prover/build-guest.sh made)")
    ap.add_argument("--precheck-max-steps", type=int, default=pc.DEFAULT_MAX_STEPS, metavar="N", help=f"--precheck: the most emulator steps a block may take (default {pc.DEFAULT_MAX_STEPS:,})")
    ap.add_argument("--precheck-timeout", type=float, default=pc.DEFAULT_TIMEOUT, metavar="SECONDS", help=f"--precheck: the most wall time one emulator run may take (the witness fetch and the input tool are not counted); over it the emulator's process group is killed and the block is over budget (default {pc.DEFAULT_TIMEOUT:g})")
    ap.add_argument("--precheck-budget-seconds", type=float, default=pc.DEFAULT_BUDGET_SECONDS, metavar="SECONDS", help=f"--precheck: the most proof time a block may be predicted to need, from the emulator's cost figure (default {pc.DEFAULT_BUDGET_SECONDS:g})")
    ap.add_argument("--precheck-cost-per-second", type=float, default=pc.DEFAULT_COST_PER_SECOND, metavar="COST", help=f"--precheck: cost units of proof work per second, the slope of the prediction: seconds = cost_total / this + the intercept (default {pc.DEFAULT_COST_PER_SECOND:,})")
    ap.add_argument("--precheck-cost-intercept", type=float, default=pc.DEFAULT_COST_INTERCEPT, metavar="SECONDS", help=f"--precheck: the seconds of proof time every block is predicted to need besides its cost (default {pc.DEFAULT_COST_INTERCEPT:g})")
    ap.add_argument("--precheck-cut-seconds", type=float, default=pc.DEFAULT_CUT_SECONDS, metavar="SECONDS", help=f"--precheck: the most time the search for a prefix that fits may take; then the longest prefix known to fit is kept (default {pc.DEFAULT_CUT_SECONDS:g})")
    ap.add_argument("--precheck-max-input-bytes", type=int, default=pc.DEFAULT_MAX_INPUT_BYTES, metavar="BYTES", help=f"--precheck: the most bytes the block's input may have (default {pc.DEFAULT_MAX_INPUT_BYTES})")
    ap.add_argument("--precheck-max-codes", type=int, default=pc.DEFAULT_MAX_CODES, metavar="N", help=f"--precheck: the most distinct contract codes a block may load (default {pc.DEFAULT_MAX_CODES})")
    ap.add_argument("--precheck-max-code-bytes", type=int, default=pc.DEFAULT_MAX_CODE_BYTES, metavar="BYTES", help=f"--precheck: the most bytes of contract code a block may load (default {pc.DEFAULT_MAX_CODE_BYTES})")
    ap.add_argument("--unlabelled-deposits", action="store_true", help="for a builder pinned (--package-id) to a package before 0.5.0: settle a deposit request whose id is not derived from its depositor and a label, as that package does (default: such a request is turned down, as 0.5.0 refuses it)")
    ap.add_argument("--settle-margin-seconds", type=float, default=float(os.environ.get("CZE_SETTLE_MARGIN_SECONDS", SETTLE_MARGIN.total_seconds())), metavar="SECONDS",
                    help=f"leave a deposit out when its allocation's settle-before time is less than this far away (default {SETTLE_MARGIN.total_seconds():g}, 5 minutes, well above the time to prove and commit a block; also CZE_SETTLE_MARGIN_SECONDS)")
    ap.add_argument("--package-id", metavar="ID", help="submit every Advance with packageIdSelectionPreference [ID], so that it runs under that Daml package version whatever else is vetted (default: Canton picks by package name)")
    ap.add_argument("--head-from-commit", action=argparse.BooleanOptionalAction, default=os.environ.get("CZE_HEAD_FROM_COMMIT", "1") != "0",
                    help="run: take the next block's chain contract from the previous block's own commit (read by its completion offset, and checked to be still active by its id) instead of a search of the active contracts; "
                         "anything that does not fit takes the search (default on; also CZE_HEAD_FROM_COMMIT=0 to turn it off)")
    ap.add_argument("--test", action="store_true", help="run: mark this run in the journal as a flood or another test, so that the explorer's statistics can leave it out")
    ap.add_argument("--status-file", metavar="PATH", help="run: where to write the status (default: status.json in the work folder)")
    ap.add_argument("--exclude-cooldown-seconds", type=float, default=600, help="run: how long a transaction in two refused blocks in a row is left out")
    ap.add_argument("--timeout-no-blame-limit", type=int, default=3, metavar="K", help="run: after K confirmation timeouts in a row that held nobody back (the mediator named a party with no leg in the block, or the timeout is LOCAL_VERDICT_TIMEOUT), "
                    "the parties of the block are put on trial as for a timeout that names nobody (default 3; 0: always)")
    return ap


def parse_participants(items) -> tuple:
    """The participant ids of --hosted-on: each one text of at most 300 characters with no space or control character and a "::" in it, as a participant names itself."""
    found = []
    for item in items:
        item = item.strip()
        if not item or len(item) > 300 or "::" not in item or any(c.isspace() or ord(c) < 32 or ord(c) == 127 for c in item):
            raise BuilderError(f"bad arguments: --hosted-on {item[:60]!r} is not a participant id (PAR::name::1220...)")
        found.append(item)
    return tuple(dict.fromkeys(found))


def release_in_genesis(path: str) -> bool:
    """True when the genesis at `path` carries the frame transaction release: the price list of config.ostiaMlDsa, or config.ostiaFrames (network/mldsa-fields.py,
    whose release_time is the rule for "the release is there"; a genesis that holds only a part of it, or something else than that tool writes, counts too).
    A genesis that cannot be read, or has no config, has none of it: the builder reads it only when it makes an input."""
    try:
        doc = json.loads(Path(path).read_text())
    except (OSError, ValueError):
        return False
    if not isinstance(doc, dict) or not isinstance(doc.get("config"), dict):
        return False
    spec = importlib.util.spec_from_file_location("mldsa_fields", ROOT / "network" / "mldsa-fields.py")
    fields = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(fields)
    try:
        return fields.release_time(doc) is not None
    except fields.Bad:
        return True


def check_precheck_required(args, cfg: Config) -> None:
    """With the release in the genesis the pre-check is what bounds the proving work of a block (the gas of an ML-DSA call does not), so the builder does not start without it."""
    if not args.precheck and release_in_genesis(cfg.genesis):
        raise BuilderError(f"bad arguments: the genesis {cfg.genesis} carries the frame transaction release (config.ostiaFrames, config.ostiaMlDsa.prices): the builder needs "
                           "--precheck (or CZE_PRECHECK=1) there, since the pre-check, not gas, bounds the proving work of a block")


def precheck_setup(args) -> "pc.Precheck":
    """The pre-check's emulator and budgets from the arguments. A missing emulator or guest file, or a budget below 1, is a bad-arguments error at start."""
    for name in ("max_steps", "max_input_bytes", "max_codes", "max_code_bytes"):
        if getattr(args, "precheck_" + name) < 1:
            raise BuilderError(f"bad arguments: --precheck-{name.replace('_', '-')} must be at least 1")
    for name in ("timeout", "budget_seconds", "cost_per_second", "cut_seconds"):
        v = getattr(args, "precheck_" + name)
        if not math.isfinite(v) or v <= 0:
            raise BuilderError(f"bad arguments: --precheck-{name.replace('_', '-')} must be more than 0")
    if not math.isfinite(args.precheck_cost_intercept) or args.precheck_cost_intercept < 0:
        raise BuilderError("bad arguments: --precheck-cost-intercept must be 0 or more")
    zisk = os.environ.get("ZISK_DIR") or str(Path.home() / ".zisk")
    program = args.ziskemu or (str(Path(zisk) / "bin" / "ziskemu") if (Path(zisk) / "bin" / "ziskemu").exists() else "ziskemu")
    elf = args.guest_elf or str(Path(os.environ.get("CZE_PROVER_STATE") or ROOT / "state" / "prover") / "guest" / "zec-reth.elf")
    emu = pc.Emulator(program, elf)
    try:
        pc.check_start(emu)
    except pc.PrecheckError as e:
        raise BuilderError(f"bad arguments: {e}") from e
    return pc.Precheck(emu, pc.Budgets(args.precheck_max_steps, args.precheck_timeout, args.precheck_max_input_bytes, args.precheck_max_codes,
                                       args.precheck_max_code_bytes, args.precheck_budget_seconds, args.precheck_cost_per_second, args.precheck_cost_intercept),
                       max_seconds=args.precheck_cut_seconds)


def check_expiring(args, cfg: Config) -> None:
    """The settings of --expiring-instrument: alert < due < floor (days), at least one input, and a registry and its token for each instrument, which the
    builder asks for the open rounds. Nothing is checked when no instrument is named."""
    if not args.expiring_instrument:
        return
    days = (args.custody_alert_days, args.custody_due_days, args.custody_floor_days)
    if not all(math.isfinite(d) for d in days) or not 0 <= days[0] < days[1] < days[2]:
        raise BuilderError("bad arguments: --custody-alert-days, --custody-due-days and --custody-floor-days must be numbers with alert < due < floor")
    if args.max_transfer_inputs < 1:
        raise BuilderError("bad arguments: --max-transfer-inputs must be at least 1")
    for admin in args.expiring_instrument:
        if not canton_party_text(admin):
            raise BuilderError(f"bad arguments: --expiring-instrument must be an instrument admin party, not {admin!r}")
        if admin not in cfg.registries or admin not in cfg.registry_tokens:
            raise BuilderError(f"--expiring-instrument {admin} needs its token registry (--registry) and the registry's token (--registry-token-file): the builder asks it for the open rounds")
    cfg.expiring = tuple(dict.fromkeys(args.expiring_instrument))
    cfg.custody_alert_days, cfg.custody_due_days, cfg.custody_floor_days = days
    cfg.max_transfer_inputs = args.max_transfer_inputs


def custody_clear(mode: str | None) -> dict:
    """`builder.py custody-clear dry-run|run`: shows the stop that keeps Canton Coin withdrawals out, and with `run` removes it (the operator, once the cause is known)."""
    if mode is None:
        raise BuilderError("bad arguments: custody-clear needs dry-run or run")
    state = Path(os.environ.get("CZE_STATE_DIR", ROOT / "state"))
    cfg = Config(ws_url="", engine_url="", jwt_secret=b"", ledger_url="", ledger_user="", ledger_token="", party="", fee_recipient="", genesis="",
                 work_dir=os.environ.get("CZE_WORK_DIR", str(state / "builder")), make_input_cmd="", prove_cmd="")
    stop = read_custody_stop(cfg)
    if mode == "run" and stop is not None:
        custody_stop_path(cfg).unlink(missing_ok=True)
    return {"stopped": stop, "cleared": mode == "run" and stop is not None, "dryRun": mode == "dry-run"}


def main() -> int:
    """Every way this can fail prints one JSON line and exits 1; a block Canton refused exits 2."""
    try:
        args = parser().parse_args()
        if args.command == "custody-clear":
            print(json.dumps(custody_clear(args.mode)))
            return 0
        if args.mode is not None:
            raise BuilderError("bad arguments: dry-run and run are for custody-clear")
        if args.command == "run" and args.exclude:
            raise BuilderError("bad arguments: --exclude is for once; run leaves out the transactions Canton keeps refusing by itself")
        if args.exclude_cooldown_seconds < 0:
            raise BuilderError("bad arguments: --exclude-cooldown-seconds cannot be negative")
        if args.timeout_no_blame_limit < 0:
            raise BuilderError("bad arguments: --timeout-no-blame-limit cannot be negative")
        if args.command == "run":
            named = args.prover or [x for x in os.environ.get("CZE_PROVERS", "").split(",") if x.strip()]
            check_strategy(args.strategy, args.gather_ms, args.heartbeat_seconds, max_in_flight=args.max_in_flight, provers=max(1, len(named)) + len(args.stark_prover))
        if not 0 <= args.leg_check_port <= 65535:
            raise BuilderError("bad arguments: --leg-check-port is a port number")
        if args.leg_check_port and args.command != "run":
            raise BuilderError("bad arguments: --leg-check-port is for run")
        if args.idle_ms < MIN_IDLE_MS:
            raise BuilderError(f"bad arguments: --idle-ms must be at least {MIN_IDLE_MS}: a shorter wait would only keep reth busy")
        if args.max_block_tx_bytes < 1:
            raise BuilderError("bad arguments: --max-block-tx-bytes must be at least 1")
        if args.target_gas_limit is not None and args.target_gas_limit < 5000:   # the protocol's minimum gas limit: a lower target would walk the limit down until blocks are refused
            raise BuilderError("bad arguments: --target-gas-limit must be at least 5000")
        if not math.isfinite(args.prove_timeout) or args.prove_timeout < 1:   # the prove command reads whole seconds, and 0 means no limit there
            raise BuilderError("bad arguments: --prove-timeout must be at least 1")
        if not math.isfinite(args.no_worker_retry_seconds) or args.no_worker_retry_seconds < 1:
            raise BuilderError("bad arguments: --no-worker-retry-seconds must be at least 1")
        if not math.isfinite(args.prover_cooldown_max_seconds) or args.prover_cooldown_max_seconds < COOLDOWN_START:
            raise BuilderError(f"bad arguments: --prover-cooldown-max-seconds must be at least {COOLDOWN_START:g}")
        if args.stark_from is not None and args.stark_from < 0:
            raise BuilderError("bad arguments: --stark-from cannot be negative")
        if args.pause_at is not None and args.pause_at < 1:
            raise BuilderError("bad arguments: --pause-at must be at least 1")
        if args.pause_at is not None and args.command != "run":
            raise BuilderError("bad arguments: --pause-at is for run")
        if not args.proof_check_cmd.split():
            raise BuilderError("bad arguments: --proof-check-cmd is empty")
        if args.stark_from is not None and not args.archive_put_cmd.strip():
            raise BuilderError("bad arguments: --stark-from needs --archive-put-cmd: the Advance of a STARK block is sent only after its proof is in the archive")
        if args.stark_prover and not args.archive_put_cmd.strip():
            raise BuilderError("bad arguments: --stark-prover needs --archive-put-cmd: the Advance of a STARK block is sent only after its proof is in the archive")
        shadow_on = args.shadow_prover is not None
        if not shadow_on and (args.shadow_every is not None or args.shadow_sidecar_put_url or args.shadow_sidecar_verify_url):
            raise BuilderError("bad arguments: --shadow-every, --shadow-sidecar-put-url and --shadow-sidecar-verify-url are for --shadow-prover")
        if shadow_on:
            if args.command != "run":
                raise BuilderError("bad arguments: --shadow-prover is for run")
            if args.shadow_every is not None and args.shadow_every < 1:
                raise BuilderError("bad arguments: --shadow-every must be at least 1")
            for flag, given in (("--archive-put-cmd", args.archive_put_cmd.strip()), ("--shadow-sidecar-put-url", args.shadow_sidecar_put_url),
                                ("--shadow-sidecar-verify-url", args.shadow_sidecar_verify_url), ("--proof-push-token-file", args.proof_push_token_file)):
                if not given:
                    raise BuilderError(f"bad arguments: --shadow-prover needs {flag}")
            shadow_put_url = parse_url_setting("--shadow-sidecar-put-url", args.shadow_sidecar_put_url)
            shadow_verify_url = parse_url_setting("--shadow-sidecar-verify-url", args.shadow_sidecar_verify_url)
        check_words = args.proof_check_cmd.split()
        if (args.stark_from is not None or shadow_on) and "proof-facts" in check_words and "--key" not in check_words:   # the sidecar's own check, which refuses to run with no key: every STARK block would fail
            raise BuilderError("bad arguments: --proof-check-cmd runs `proof-facts` with no `--key <programVK>:<rootC>:1.4.0-stark`: give it the keys of the program")
        for flag, command, wanted in (("--archive-put-cmd", args.archive_put_cmd, bool(args.archive_put_cmd.strip())),
                                      ("--proof-check-cmd", args.proof_check_cmd, args.stark_from is not None or shadow_on or bool(args.archive_put_cmd.strip()))):
            if wanted and shutil.which(command.split()[0]) is None:   # a command that is not there would fail every STARK block, one whole proof each
                raise BuilderError(f"bad arguments: {flag} names `{command.split()[0]}`, which is not an executable file or on the PATH")
        push_urls = parse_push_urls(args.proof_push_url)
        if args.proof_push_url and not args.proof_push_token_file:
            raise BuilderError("bad arguments: --proof-push-url needs --proof-push-token-file")
        if args.proof_push_token_file and not args.proof_push_url and not shadow_on:
            raise BuilderError("bad arguments: --proof-push-token-file is for --proof-push-url")
        if args.proof_push_token_file:   # a setting to fix at start, not a push that fails every time
            try:
                if not Path(args.proof_push_token_file).read_text().strip():
                    raise BuilderError("bad arguments: --proof-push-token-file is empty")
            except (OSError, UnicodeError) as e:
                raise BuilderError(f"bad arguments: --proof-push-token-file cannot be read: {bounded_text(e)}") from None
        cfg = Config.from_env()
        cfg.stark_from, cfg.pause_at, cfg.proof_check_cmd = args.stark_from, args.pause_at, args.proof_check_cmd.strip()
        cfg.prover_lock = ProverLock(args.prover_lock) if args.prover_lock else None
        cfg.archive_put_cmd, cfg.proof_push_urls, cfg.proof_push_token_file = args.archive_put_cmd.strip(), push_urls, args.proof_push_token_file
        if cfg.archive_put_cmd:
            cfg.archive = Archive(cfg.archive_put_cmd, cfg.proof_push_urls, cfg.proof_push_token_file)
        try:
            specs = args.prover or [x for x in os.environ.get("CZE_PROVERS", "").split(",") if x.strip()]
            cfg.pool = new_pool(parse_provers(specs, Path(cfg.prove_cmd).name), args.prove_timeout, no_worker_retry_max=args.no_worker_retry_seconds,
                                 cooldown_max=args.prover_cooldown_max_seconds, lock=cfg.prover_lock)
            stark_provers = parse_pool_specs(args.stark_prover, "stark")
            if stark_provers:
                cfg.stark_pool = new_pool(stark_provers, args.prove_timeout, no_worker_retry_max=args.no_worker_retry_seconds, cooldown_max=args.prover_cooldown_max_seconds,
                                          lock=cfg.prover_lock)
            if shadow_on:
                (shadow_prover,) = parse_pool_specs([args.shadow_prover], "shadow")
                cfg.shadow = Shadow(shadow_prover, args.shadow_every or 1, cfg.prove_cmd, lambda block_hash: stark_proof_check(cfg, block_hash), cfg.archive,
                                    shadow_put_url, shadow_verify_url, args.proof_push_token_file, cfg.work_dir, args.prove_timeout, stark_from=args.stark_from,
                                    lock=cfg.prover_lock)
                if args.stark_from is not None:
                    print("the shadow job is off: --stark-from is set, so no block is shadowed (the shadow prover is the STARK pool's machine)", file=sys.stderr, flush=True)
        except ValueError as e:
            raise BuilderError(f"bad arguments: {e}") from e
        if args.prover_input_dir:
            cfg.prover_input_dir = Path(args.prover_input_dir)
        cfg.max_block_tx_bytes = args.max_block_tx_bytes
        cfg.head_from_commit = args.head_from_commit
        check_precheck_required(args, cfg)
        if args.precheck:
            cfg.precheck = precheck_setup(args)
        cfg.target_gas_limit = args.target_gas_limit or 0
        cfg.read_as = tuple(dict.fromkeys(args.read_as))
        cfg.venues = tuple(dict.fromkeys(args.venue))
        check_port(urllib.parse.urlsplit(args.twin_registry_url), args.twin_registry_url)
        cfg.twin_registry_url = args.twin_registry_url
        cfg.hosted_on = parse_participants(args.hosted_on)
        if args.hosting_auth_file and not cfg.hosted_on:
            raise BuilderError("bad arguments: --hosting-token-file is for --hosted-on")
        cfg.hosting_auth_file = args.hosting_auth_file
        cfg.hosting = Hosting(cfg, cfg.hosted_on) if cfg.hosted_on else None
        if cfg.hosting is not None:
            cfg.hosting.probe()
        cfg.registries = parse_registries(x.strip() for x in args.registry)
        if cfg.registries and args.unlabelled_deposits:
            raise BuilderError("--registry needs a package of 0.5.0 or later, which --unlabelled-deposits (a package before it) is not")
        cfg.registry_tokens = read_registry_tokens(args.registry_token_file, cfg.registries)
        check_expiring(args, cfg)
        if args.disclosed:
            cfg.disclosed = read_disclosed(args.disclosed)
        if args.package_id is not None:
            cfg.package_id = check_package_id(args.package_id)
        cfg.unlabelled_deposits = args.unlabelled_deposits
        cfg.receipts, cfg.payout_offers, cfg.held_deposits = args.receipts, args.payout_offers, args.held_deposits
        if not PROOF_MARGIN.total_seconds() <= args.settle_margin_seconds < 86400:
            raise BuilderError(f"--settle-margin-seconds is from {PROOF_MARGIN.total_seconds():g} (the check before an Advance is sent drops a proof that close to a deposit's time) to less than a day")
        cfg.settle_margin_seconds = args.settle_margin_seconds
        with work_lock(cfg.work_dir):
            if args.command == "run":
                return produce(cfg, args)
            recovered = recover_saved(cfg, wait=time.sleep)   # a block cut short earlier: its transactions go back to reth first
            if cfg.expiring:
                settle_custody(cfg)   # a Canton Coin withdrawal's custody check that was left (a restart in between): run now that its command is settled
            before = recovered["lostTransactions"] if recovered else []
            earlier = recovered.get("settled") if recovered else None   # what became of an earlier block whose Advance had no answer
            try:
                result = build_block(cfg, {h.lower() for h in args.exclude})
            except Exception as e:   # the failure names the transactions lost on the way, and the ones the recovery could not resend
                e.lost_transactions = [*before, *getattr(e, "lost_transactions", [])]
                raise
            if result["committed"] is None and "resolve" in result:   # no answer: its own completion settles it before anything else
                result = settle_once(cfg, result)
            if before:
                result["lostTransactions"] = [*before, *result.get("lostTransactions", [])]
            if earlier:
                result["settledEarlier"] = earlier
    except Exception as e:   # a BuilderError, an unreachable service, a reply that is not JSON or not what was expected, and the like
        print(json.dumps(failure_report(e)))
        return 1
    print(json.dumps(result))
    return 0 if result["committed"] else 2


if __name__ == "__main__":
    sys.exit(main())
