#!/usr/bin/env python3
"""The checkpointer: folds the committed blocks' leaf proofs into one STARK per window and submits it as a `Checkpoint` on Canton. See README.md, "Checkpoints".

  checkpoint.py run  [--fold-cmd CMD] [--archive-put-cmd CMD] [--prover-lock FILE] [--checkpoint-every SECONDS] [--checkpoint-max-leaves N]
                     [--backfill-folds-per-interval K] [--traffic-scan-url URL] [--traffic-url URL] [--block-reserve-seconds S] [--reprove-state-dir DIR] ...
  checkpoint.py once   (the same, one pass)

Its own process, never a builder thread: it reads the block records from Canton, folds each block in as it commits (`--fold-cmd <out> <a> <b>`, operands
`leaf:<sha256>` or `fold:<sha256>`), and nothing here is on a block's path. A fold runs under the prover lock the builder's leaf jobs hold, one fold at a
time, and never starts while a leaf waits for it. Windows are cut by block time, and `Checkpoint` is submitted for the oldest window only, in order."""
import argparse, hashlib, http.client, json, os, shlex, subprocess, sys, time, urllib.error, urllib.parse, urllib.request
from pathlib import Path
from types import SimpleNamespace
from typing import NamedTuple

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
sys.path.insert(0, str(HERE))
import builder as b
import journal
from archive import Archive
from freeinputs import FreeInputs, FreeInputsError
from provers import JobError, Job, Pool, Prover, ProverLock

CHECKPOINT_LOG = "#canton-zk-evm:Zk.Chain:CheckpointLog"
RECORD_SUFFIX = ":Zk.Chain:BlockRecord"
EVERY = 3600.0          # a window closes after this many seconds of block time (--checkpoint-every)
MAX_LEAVES = 2400       # ... or at this many blocks: a hard limit from Daml time and request size (--checkpoint-max-leaves)
MIN_LEAVES = 2          # a window holds at least 2 blocks: the fold has no one-leaf form
BACKFILL_K = 2          # back-fill folds started after each new block's own fold (--backfill-folds-per-interval)
RESERVE_SECONDS = 120.0  # the traffic a checkpoint leaves for the blocks, in seconds of their current rate (--block-reserve-seconds)
ASSUMED_BPS = 20000.0   # the block traffic rate when none can be measured: the validator's top-up target
RATE_WINDOW = 600.0     # seconds of the builder's journal the block traffic rate is measured over
RETRY_START = 60.0      # a window that failed is tried again after this long, doubling up to RETRY_MAX
RETRY_MAX = 1800.0
ALARM_FAILS = 2         # the second failure in a row of one window raises its alarm
FOLD_TIMEOUT = 300.0    # seconds one fold command may take; the command itself waits up to 600 s for the prover lock, so a leaf behind a stalled fold call can wait minutes
MISSING = 4             # the fold command's exit status for "an operand is not available": it prints `missing <operand>` for each
MAX_NEW = 10            # the most new blocks one pass counts toward its fold credits (a pass after a long stop is not a burst)
ALARM_WINDOWS = 2       # the alarm `uncovered`: this many windows whose retries are used up (ALARM_FAILS failures in a row each)
PROGRESS_EVERY = 600.0  # seconds between two back-fill progress lines on stderr
RATE_BLOCKS = 120       # the back-fill's finish time is estimated from the block rate over this many of the newest blocks
GATE_WAIT = 60.0        # the most a fold waits for a leaf that is waiting for the lock
UNKNOWN_WAIT = 120.0    # after a submit with no usable answer, the log is polled this long for the late commit (--unknown-wait)
UNKNOWN_POLL = 3.0      # seconds between two reads of the log in that wait
BUSY_TEXT = "insufficient ready capacity"   # the prover coordinator's refusal while its worker is busy: a retry, never a window alarm
HEX64 = "0123456789abcdef"


class Block(NamedTuple):
    number: int
    hash: str            # 64 lowercase hex, no 0x
    ts: int              # the header's timestamp, seconds
    sha: "str | None"    # the leaf proof's SHA-256 the record names
    cid: str             # the BlockRecord's contract id
    link: "str | None"   # the record's hash chain link


class Refused(Exception):
    """Canton refused the Checkpoint (or it failed before Canton took it): the text says why."""


class Unknown(Exception):
    """No usable answer: the command may still commit, so the log is read again."""


class Missing(Exception):
    """The fold command could not find these operands."""

    def __init__(self, operands: list):
        super().__init__("missing " + " ".join(operands))
        self.operands = operands


class FoldFailed(Exception):
    pass


def header_time(header: bytes) -> int:
    """The timestamp of an RLP block header (its 12th item)."""
    _, _, at = b.rlp_item(header, 0)
    for _ in range(11):
        _, at, _ = b.rlp_item(header, at)
    start, end, payload = b.rlp_item(header, at)
    return int.from_bytes(header[payload:end], "big")


def chain_link(previous: str, block_hash: str) -> str:
    """Daml's `chainLink`: SHA-256 over the ASCII of the two hex strings."""
    return hashlib.sha256((previous + block_hash).encode()).hexdigest()


def covering_key(keys: list, number: int) -> "dict | None":
    found = [k for k in keys if k["fromBlock"] <= number]
    return found[-1] if found else None


def next_switch(keys: list, number: int) -> "int | None":
    """The first fold-key start above the entry that covers `number`: no window may reach it."""
    later = [k["fromBlock"] for k in keys if k["fromBlock"] > number]
    return min(later) if later else None


def parse_fold_setups(raw) -> dict:
    """{program key (lowercase hex, at least 8 digits: a full key or its start): the environment its folds run with}. ValueError names what is wrong."""
    if not isinstance(raw, dict):
        raise ValueError("the setups must be a JSON object keyed by program key")
    fields = {"zisk_dir": "ZISK_DIR", "zisk_home": "ZISK_HOME", "agg_toml": "CZE_FOLD_AGG_TOML", "bin_dir": "PATH"}
    out = {}
    for key, setup in raw.items():
        k = str(key).lower().removeprefix("0x")
        if not 8 <= len(k) <= 64 or k.strip("0123456789abcdef"):
            raise ValueError(f"{key!r} is not a program key (8 to 64 hex digits)")
        if not isinstance(setup, dict) or not setup or set(setup) - set(fields) or not all(isinstance(v, str) and v for v in setup.values()):
            raise ValueError(f"the setup of {key!r} must be an object with some of {', '.join(fields)}, each a non-empty string")
        env = {fields[f]: v for f, v in setup.items()}
        if "ZISK_DIR" in env:
            env.setdefault("ZISK_HOME", env["ZISK_DIR"])
        out[k] = env
    return out


def load_fold_setups(path: str) -> dict:
    if not path:
        return {}
    try:
        return parse_fold_setups(json.loads(Path(path).read_text()))
    except OSError as e:
        raise ValueError(f"cannot read {path}: {e}") from None
    except ValueError as e:
        raise ValueError(f"{path}: {e}") from None


def setup_for(setups: dict, key: "dict | None") -> "dict | None":
    """The fold setup of a fold-key entry: the longest setup key that is the start of its programVK; None when none is."""
    vk = str((key or {}).get("programVK", "")).lower().removeprefix("0x")
    for k in sorted(setups, key=len, reverse=True):
        if vk.startswith(k):
            return setups[k]
    return None


def sha_of(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        while chunk := f.read(1 << 20):
            h.update(chunk)
    return h.hexdigest()


# ---- Canton ----------------------------------------------------------------------------------------------------

def int_of(x) -> int:
    return int(x)


class Canton:
    """What the checkpointer reads from and sends to Canton, as the builder party. The tests give the checkpointer a fake with the same four methods."""

    def __init__(self, ledger_url: str, user: str, party: str, bearer: str = "", bearer_file: str = "", package_id: str = "", traffic_url: str = "", scan_url: str = "",
                 member_id: str = "", domain_id: str = ""):
        self.cfg = SimpleNamespace(**{"ledger_url": ledger_url.rstrip("/"), "ledger_user": user, "party": party, "ledger_token": bearer, "ledger_token_file": bearer_file,
                                      "read_as": (), "package_id": package_id})
        self.ledger, self.traffic_url, self.scan_url = b.Ledger(self.cfg), traffic_url, scan_url.rstrip("/")
        self.reason = ""
        self.member_id, self.domain_id = member_id, domain_id   # the Scan's names for this participant and its synchronizer: given, else read from the ledger once

    def log(self) -> "dict | None":
        found = [c for c in self.ledger.active(CHECKPOINT_LOG) if c.get("builder") == self.cfg.party]
        if len(found) > 1:
            raise Refused(f"expected one active CheckpointLog built by this party, found {len(found)}")
        if not found:
            return None
        c = found[0]
        return {"cid": c["contractId"], "chainId": int(c["chainId"]), "startNumber": int(c["startNumber"]), "lastNumber": int(c["lastNumber"]),
                "lastHashChain": c["lastHashChain"], "foldKeys": [{**k, "fromBlock": int(k["fromBlock"])} for k in c.get("foldKeys") or []]}

    def records(self, offset: int, chain_id: int, page: int = 200) -> tuple:
        """(the block records of this chain created after `offset`, the offset reached): the updates stream filtered to BlockRecord, as network/replay_from_canton.py reads it."""
        end = self.ledger.end()
        flt = {"identifierFilter": {"TemplateFilter": {"value": {"templateId": "#canton-zk-evm:Zk.Chain:BlockRecord", "includeCreatedEventBlob": False}}}}
        found, begin, drained = [], offset, False
        while begin < end:
            body = {"beginExclusive": begin, "endInclusive": end, "updateFormat": {"includeTransactions": {
                "eventFormat": {"filtersByParty": {self.cfg.party: {"cumulative": [flt]}}, "verbose": False}, "transactionShape": "TRANSACTION_SHAPE_ACS_DELTA"}}}
            items = b.post_json(f"{self.cfg.ledger_url}/v2/updates?limit={page}", body, self.ledger.auth, timeout=60)
            if not isinstance(items, list) or not items:
                drained = True   # nothing after `begin` up to the end: the read has reached it
                break
            last = begin
            for item in items:
                kind, wrapped = next(iter(item["update"].items()))
                value = wrapped["value"]
                last = max(last, int(value["offset"]))
                for e in value.get("events", []) if kind == "Transaction" else []:
                    c = e.get("CreatedEvent")
                    if c and c["templateId"].endswith(RECORD_SUFFIX) and int(c["createArgument"]["chainId"]) == chain_id and c["createArgument"]["builder"] == self.cfg.party:
                        a = c["createArgument"]
                        found.append(Block(int(a["number"]), a["blockHash"].removeprefix("0x").lower(), header_time(bytes.fromhex(a["headerHex"])),
                                           a.get("proofSha256"), c["contractId"], a.get("hashChain")))
            if last <= begin:
                break
            begin = last
        return found, end if drained else begin

    def submit(self, log_cid: str, argument: dict, command_id: str) -> None:
        body = {"commands": [{"ExerciseCommand": {"templateId": CHECKPOINT_LOG, "contractId": log_cid, "choice": "Checkpoint", "choiceArgument": argument}}],
                "commandId": command_id, "userId": self.cfg.ledger_user, "actAs": [self.cfg.party], "readAs": [self.cfg.party]}
        if self.cfg.package_id:
            body["packageIdSelectionPreference"] = [self.cfg.package_id]
        try:
            b.post_json(self.cfg.ledger_url + "/v2/commands/submit-and-wait", body, self.ledger.auth, timeout=300)
        except urllib.error.HTTPError as e:
            with e:
                text = e.read().decode(errors="replace")
            if e.code in (408, 502, 503, 504):
                raise Unknown(f"HTTP {e.code}: {text[:300]}") from None
            raise Refused(f"HTTP {e.code}: {text[:600]}") from None
        except (OSError, ValueError, http.client.HTTPException) as e:
            raise Unknown(f"no usable reply from Canton: {e}") from None

    @property
    def traffic_source(self) -> str:
        """Where the balance comes from: "scan" (an SV's Scan API, the one a Canton Network participant has), "url" (the participant's own traffic state), or "" (none: the gate is off)."""
        return "scan" if self.scan_url else "url" if self.traffic_url else ""

    def ledger_get(self, path: str):
        request = urllib.request.Request(self.cfg.ledger_url + path, headers=self.ledger.auth)
        with urllib.request.urlopen(request, timeout=5) as r:
            return json.load(r)

    def scan_ids(self) -> tuple:
        """(member id, synchronizer id) as the Scan names them: `PAR::` plus the ledger's participant id (the ledger answers without the code) and the synchronizer the participant is connected to."""
        if not self.member_id:
            self.member_id = str(self.ledger_get("/v2/parties/participant-id")["participantId"])
        if not self.member_id.startswith("PAR::"):
            self.member_id = "PAR::" + self.member_id
        if not self.domain_id:
            found = [c["synchronizerId"] for c in self.ledger_get("/v2/state/connected-synchronizers")["connectedSynchronizers"]]
            if len(found) != 1:
                raise ValueError(f"the participant is connected to {len(found)} synchronizers: set --traffic-domain-id")
            self.domain_id = str(found[0])
        return self.member_id, self.domain_id

    def note(self, reason: str) -> None:
        """The reason the balance cannot be read, on stderr once each time it changes (the Scan call sends no credential)."""
        if reason != self.reason:
            self.reason = reason
            if reason:
                print(f"checkpoint: traffic: {reason}", file=sys.stderr, flush=True)

    def balance(self) -> "int | None":
        """Bytes of traffic the participant can still use. From the Scan: the extra traffic limit less consumed (the free base allowance is not in it, so this is a
        floor). From `--traffic-url`: purchased less consumed plus the base allowance left. None where no source is set or it does not answer."""
        if self.scan_url:
            try:
                member, domain = self.scan_ids()
                url = f"{self.scan_url}/api/scan/v0/domains/{urllib.parse.quote(domain, safe=':')}/members/{urllib.parse.quote(member, safe=':')}/traffic-status"
                with urllib.request.urlopen(urllib.request.Request(url), timeout=10) as r:
                    found = journal.parse_scan_traffic(json.load(r))
                self.note("" if found is not None else "the Scan answer is not a traffic status")
                return found
            except urllib.error.HTTPError as e:   # an answer that is an error: no balance
                e.close()
                self.note(f"the Scan answered HTTP {e.code} {e.reason}")
                return None
            except Exception as e:
                self.note(f"the Scan balance cannot be read: {e}")
                return None
        return read_balance(self.traffic_url, lambda: self.ledger.auth)


def read_balance(url: str, headers) -> "int | None":
    if not url:
        return None
    try:
        request = urllib.request.Request(url, headers=headers())
        with urllib.request.urlopen(request, timeout=5) as r:
            state = json.load(r)
    except Exception:
        return None
    state = state.get("trafficState", state) if isinstance(state, dict) else {}
    num = lambda k: int(state[k]) if isinstance(state.get(k), (int, str)) and str(state[k]).isdigit() else None
    bought, used, base = num("extraTrafficPurchased"), num("extraTrafficConsumed"), num("baseTrafficRemainder")
    return None if bought is None or used is None else bought - used + (base or 0)


def block_rate(journal_dir: "str | Path", now: float, window: float = RATE_WINDOW) -> "float | None":
    """Bytes a second the blocks used over the last `window` seconds, from the `traffic_bytes` of the builder's `answered` lines (read only). None: none seen."""
    total, seen = 0, False
    since = time.strftime("%Y-%m-%dT%H:%M:%S", time.gmtime(now - window))
    for day in sorted({time.strftime("%Y-%m-%d", time.gmtime(now - window)), time.strftime("%Y-%m-%d", time.gmtime(now))}):
        try:
            lines = (Path(journal_dir) / f"{day}.jsonl").read_text().splitlines()[-5000:]
        except OSError:
            continue
        for line in lines:
            try:
                e = json.loads(line)
            except ValueError:
                continue
            if e.get("event") == "answered" and type(e.get("traffic_bytes")) is int and str(e.get("time", ""))[:19] >= since:
                total, seen = total + e["traffic_bytes"], True
    return total / window if seen else None


# ---- the checkpointer ---------------------------------------------------------------------------------------------

def run_process(argv: list, env: dict, timeout: float) -> tuple:
    try:
        done = subprocess.run(argv, capture_output=True, text=True, env={**os.environ, **env}, timeout=timeout, start_new_session=True)
    except subprocess.TimeoutExpired:
        return 124, "", f"did not finish in {timeout:g} s"
    except OSError as e:
        return 127, "", str(e)
    return done.returncode, done.stdout, done.stderr


class Checkpointer:
    def __init__(self, canton, work: "str | Path", fold_cmd: str, archive: Archive, lock: "str | Path | None" = None, every: float = EVERY, cap: int = MAX_LEAVES,
                 backfill: int = BACKFILL_K, reserve_seconds: float = RESERVE_SECONDS, assumed_bps: float = ASSUMED_BPS, rate=None, reprove=None,
                 after_offset: int = 0, clock=time.time, run=run_process, sleep=time.sleep, alarm=None, free=None, free_cmd: str = "zk-fold",
                 unknown_wait: float = UNKNOWN_WAIT, fold_setups: "dict | None" = None):
        self.canton, self.work, self.fold_cmd, self.archive, self.lock = canton, Path(work), fold_cmd, archive, str(lock) if lock else None
        self.every, self.cap, self.k, self.reserve_seconds, self.assumed_bps = every, cap, backfill, reserve_seconds, assumed_bps
        self.rate, self.reprove, self.clock, self.run, self.sleep = rate or (lambda now: None), reprove, clock, run, sleep
        self.alarm_out = alarm or (lambda line: print(line, file=sys.stderr, flush=True))
        self.free = free or FreeInputs(shlex.split(free_cmd))
        self.unknown_wait, self.fold_setups = unknown_wait, fold_setups or {}
        self.work.mkdir(parents=True, exist_ok=True)
        self.state_path, self.status_path, self.blocks_path = self.work / "state.json", self.work / "status.json", self.work / "blocks.jsonl"
        self.state = {"offset": after_offset, "seen": None, "live": 0, "bf": 0, "windows": [], "reproved": {}, "alarms": {}}
        try:
            self.state.update(json.loads(self.state_path.read_text()))
        except (OSError, ValueError):
            pass
        self.blocks: dict = {}
        try:
            for line in self.blocks_path.read_text().splitlines():
                try:
                    x = Block(*json.loads(line))
                except (ValueError, TypeError):
                    continue   # a line cut short by a crash
                self.blocks[x.number] = x
        except OSError:
            pass
        self.head = max(self.blocks, default=0)
        self.progress_at = None

    # -- state

    def save(self) -> None:
        tmp = self.state_path.with_suffix(".tmp")
        tmp.write_text(json.dumps(self.state))
        os.replace(tmp, self.state_path)

    def alarm(self, name: str, text: str | None) -> None:
        """Raises the alarm `name` (once, on the first pass that has it) or, with no text, clears it."""
        alarms = self.state["alarms"]
        if text is None:
            if alarms.pop(name, None) is not None:
                self.alarm_out(f"RESOLVED {name}")
        elif name not in alarms:
            self.alarm_out(f"ALARM {name}: {text}")
        if text is not None:
            alarms[name] = text

    def write_status(self, log: "dict | None", idle: str | None = None) -> dict:
        last = log["lastNumber"] if log else None
        status = {"updatedAt": int(self.clock()), "head": self.head, "lastCovered": last, "lagBlocks": self.head - last if last is not None and self.head else None,
                  "idle": idle, "windows": [{k: w[k] for k in ("first", "last", "through", "fails")} for w in self.state["windows"]], "alarms": dict(self.state["alarms"]),
                  "backfill": self.backfill()}
        tmp = self.status_path.with_suffix(".tmp")
        tmp.write_text(json.dumps(status))
        os.replace(tmp, self.status_path)
        return status

    def backfill(self) -> "dict | None":
        """How far the back-fill is: the closed windows not yet covered, the oldest of them, the folds they still need and the time that takes at k folds a block,
        at the block rate of the newest blocks. None with no closed window. These fall as the back-fill goes; the alarm `uncovered` does not look at them."""
        closed = [w for w in self.state["windows"] if w["last"] is not None]
        if not closed:
            return None
        first = closed[0]
        left = sum(w["last"] - (w["first"] if w["acc"] is None else w["through"]) for w in closed)
        low = max(self.head - RATE_BLOCKS, first["first"])
        span = self.blocks[self.head].ts - self.blocks[low].ts if low in self.blocks and self.head in self.blocks else 0
        folds_a_second = self.k * (self.head - low) / span if span > 0 else 0
        eta = 0 if left == 0 else round(left / folds_a_second) if folds_a_second > 0 else None
        return {"windowsBehind": len(closed), "oldestUncovered": {"first": first["first"], "last": first["last"], "time": self.blocks[first["first"]].ts if first["first"] in self.blocks else None},
                "foldsLeft": left, "etaSeconds": eta}

    def progress(self, now: float) -> None:
        """The back-fill's progress line on stderr, at most once in PROGRESS_EVERY seconds."""
        back = self.backfill()
        if back is None or (self.progress_at is not None and now - self.progress_at < PROGRESS_EVERY):
            return
        self.progress_at = now
        old, eta = back["oldestUncovered"], back["etaSeconds"]
        when = time.strftime("%Y-%m-%dT%H:%MZ", time.gmtime(old["time"])) if old["time"] is not None else "?"
        finish = ("none (held)" if self.k == 0 else "unknown") if eta is None else f"{eta}s" if eta < 60 else f"{eta // 60}m" if eta < 3600 else f"{eta // 3600}h{eta % 3600 // 60:02d}m"
        print(f"checkpoint: back-fill: {back['windowsBehind']} window{'s' if back['windowsBehind'] != 1 else ''} behind, oldest {old['first']}..{old['last']} (from {when}), "
              f"{back['foldsLeft']} fold{'s' if back['foldsLeft'] != 1 else ''} left, ETA {finish}", file=sys.stderr, flush=True)

    # -- reading

    def read_blocks(self, log: dict) -> int:
        """Reads the records after the saved offset; the number of new blocks."""
        found, offset = self.canton.records(self.state["offset"], log["chainId"])
        fresh = [x for x in found if x.number not in self.blocks]
        if fresh:
            with open(self.blocks_path, "a") as f:
                for x in fresh:
                    f.write(json.dumps(list(x)) + "\n")
                    self.blocks[x.number] = x
            self.head = max(self.head, max(x.number for x in fresh))
        self.state["offset"] = offset
        return len(fresh)

    # -- windows

    def top(self, first: int, switch: "int | None") -> int:
        """The last block a window starting at `first` could hold now, by the leaf cap, the next key switch and the blocks there are."""
        return min(self.head, first + self.cap - 1, switch - 1 if switch else self.head)

    def bound(self, first: int, switch: "int | None") -> int:
        """The last block of the window by block time: the blocks of `every` seconds from the first one's time, up to `top`."""
        start, n, top = self.blocks[first].ts, first, self.top(first, switch)
        while n < top and self.blocks[n + 1].ts < start + self.every:
            n += 1
        return n

    def close_point(self, first: int, keys: list, now: float) -> "int | None":
        """The last block of the window that starts at `first`, when that window is to close now; None while it stays open."""
        if first not in self.blocks:
            return None
        switch = next_switch(keys, first)
        n = self.bound(first, switch)
        start = self.blocks[first].ts
        by_switch = switch is not None and n == switch - 1
        by_cap = n == first + self.cap - 1
        by_clock = n < self.top(first, switch) or (n == self.head and max(self.blocks[self.head].ts, now) >= start + self.every)
        if not (by_switch or by_cap or by_clock):
            return None
        if switch is not None and not by_switch and switch - 1 - n == 1:
            # A close here would leave one block before the switch, which no window could take: close one block earlier, or take it in if the window is short.
            n = n - 1 if n - first + 1 > MIN_LEAVES else n + 1
            if n > self.head:
                return None
        return n if n - first + 1 >= MIN_LEAVES else None   # a one-leaf window stays open for the next block

    def plan(self, first: int, keys: list, now: float) -> None:
        """Freezes the closes that are due and keeps one open window after them. A window keeps the folds it has."""
        old = {w["first"]: w for w in self.state["windows"]}
        windows = []
        while first <= self.head:
            w = old.get(first) or {"first": first, "last": None, "acc": None, "through": first - 1, "fails": 0, "next_try": 0}
            if w["last"] is None:
                w["last"] = self.close_point(first, keys, now)
            if w["last"] is not None and w["through"] > w["last"]:   # folded past a close that came out shorter: fold it again
                w["acc"], w["through"] = None, first - 1
            windows.append(w)
            if w["last"] is None:
                break
            first = w["last"] + 1
        self.state["windows"] = windows

    def limit(self, w: dict, keys: list) -> int:
        """The last block of a window that can be folded now."""
        return w["last"] if w["last"] is not None else self.bound(w["first"], next_switch(keys, w["first"]))

    # -- folding

    def leaf_operand(self, n: int) -> str:
        sha = self.state["reproved"].get(str(n)) or self.blocks[n].sha
        return "leaf:" + (sha or "none")

    def fail(self, w: dict, why: str) -> None:
        busy = BUSY_TEXT in why   # a busy prover is a retry: it backs off like a failure but never counts toward the alarm
        w["busy" if busy else "fails"] = w.get("busy" if busy else "fails", 0) + 1
        w["next_try"] = self.clock() + min(RETRY_START * 2 ** (w["fails"] + w.get("busy", 0) - 1), RETRY_MAX)
        print(f"checkpoint: window {w['first']} {'waits for the prover' if busy else 'failed'} ({w['busy'] if busy else w['fails']}): {why[:300]}", file=sys.stderr, flush=True)
        if not busy and w["fails"] >= ALARM_FAILS:   # a capacity refusal never rewrites the reason of a real failure
            self.alarm(f"window-{w['first']}", why[:300])

    def done(self, w: dict) -> None:
        w["fails"], w["busy"], w["next_try"] = 0, 0, 0
        self.alarm(f"window-{w['first']}", None)

    def fold_file(self, sha: str) -> Path:
        return self.work / f"fold-{sha}.bin"

    def operands(self, w: dict, upto: int) -> tuple:
        """(left, right): the accumulator and the next leaf; the first fold takes the first two leaves. `upto` is the block the fold takes in."""
        if w["acc"] is None:
            return self.leaf_operand(upto - 1), self.leaf_operand(upto)
        return w["acc"], self.leaf_operand(upto)

    def fold_one(self, w: dict, keys: list) -> bool:
        """One fold of the window, if there is a block to fold and its time has come. True when it worked."""
        upto = w["through"] + (2 if w["acc"] is None else 1)
        if upto > self.limit(w, keys) or self.clock() < w["next_try"]:
            return False
        a, c = self.operands(w, upto)
        out = self.work / f"fold-{w['first']}.tmp"
        try:
            free = self.free([self.blocks[n].hash for n in range(w["first"], upto + 1)])
            sha = self.run_fold(a, c, out, *free, setup_for(self.fold_setups, covering_key(keys, w["first"])))
            final = self.fold_file(sha)
            os.replace(out, final)
            self.archive.put(final, "fold", sha, lambda: False, max_tries=3)
        except Missing as e:
            return self.recover(w, e.operands, upto)
        except (FoldFailed, FreeInputsError, JobError, OSError) as e:
            self.fail(w, str(e))
            return False
        if w["acc"] and w["acc"].startswith("fold:"):
            self.fold_file(w["acc"][5:]).unlink(missing_ok=True)
        w["acc"], w["through"] = "fold:" + sha, upto
        self.done(w)
        return True

    def run_fold(self, a: str, c: str, out: Path, free_a: str, free_b: str, setup: "dict | None" = None) -> str:
        env = {"CZE_PROVER_LOCK": self.lock} if self.lock else {}
        if setup:   # the fold setup of the window's key; the zisk bin dir goes first on PATH
            env.update(setup)
            if "PATH" in setup:
                env["PATH"] = os.pathsep.join(x for x in (setup["PATH"], os.environ.get("PATH", "")) if x)
        if self.lock:   # a leaf that waits for the lock goes first: a fold starts only when none does
            waited = 0.0
            while ProverLock.leaf_waiting(self.lock) and waited < GATE_WAIT:
                self.sleep(0.005)
                waited += 0.005
        code, stdout, stderr = self.run([*shlex.split(self.fold_cmd), "--free-a", free_a, "--free-b", free_b, str(out), a, c], env, FOLD_TIMEOUT)
        if code == MISSING:
            raise Missing([line.split(None, 1)[1].strip() for line in stdout.splitlines() if line.startswith("missing ")])
        sha = (stdout.strip().splitlines() or [""])[-1].strip()
        if code != 0 or len(sha) != 64 or sha.strip(HEX64):
            raise FoldFailed(f"the fold command failed (exit {code}): {(stderr.strip() or stdout.strip())[-300:]}")
        if not out.is_file() or sha_of(out) != sha:
            raise FoldFailed("the fold command's output is not the file whose SHA-256 it printed")
        return sha

    def recover(self, w: dict, missing: list, upto: int) -> bool:
        """An operand is gone from every copy. A fold: the window is folded again from its first block. A leaf: the block is proved again from the ledger."""
        if any(m.startswith("fold:") for m in missing):
            w["acc"], w["through"] = None, w["first"] - 1
            return False
        wanted = {self.leaf_operand(n): n for n in ({upto, upto - 1} if w["acc"] is None else {upto})}
        lost = [wanted[m] for m in missing if m in wanted] or sorted(wanted.values())
        if self.reprove is None:
            self.fail(w, f"leaf proof of block {lost[0]} is not available and no re-prove is set")
            return False
        for n in lost:
            try:
                self.state["reproved"][str(n)] = self.reprove(n, self.blocks[n])
            except Exception as e:   # a re-prove that fails is a failed window, tried again later
                self.fail(w, f"re-proving block {n}: {e}")
                return False
        return False   # the new leaf is folded on the next pass

    # -- the pass

    def pass_(self) -> dict:
        now = self.clock()
        log = self.canton.log()
        if log is None:
            return self.write_status(None, "no checkpoint log")
        last = log["lastNumber"]
        self.read_blocks(log)
        seen = self.state["seen"]
        credit = 0 if seen is None else min(max(0, self.head - seen), MAX_NEW)   # the head moved: each new block earns its own fold and k back-fill folds
        self.state["seen"] = self.head
        self.state["live"] = min(self.state["live"] + credit, MAX_NEW)
        self.state["bf"] = min(self.state["bf"] + credit * self.k, MAX_NEW * self.k)
        keys = log["foldKeys"]
        self.clear_covered(last)
        self.state["windows"] = [w for w in self.state["windows"] if w["last"] is None or w["last"] > last]
        if self.state["windows"] and self.state["windows"][0]["first"] != last + 1:
            self.state["windows"] = []
        if self.head <= last:
            self.save()
            return self.write_status(log, "no block after the last covered one")
        if last + 1 not in self.blocks:
            self.save()
            return self.write_status(log, f"block {last + 1} is not in the block list: --after-offset starts too late")
        if covering_key(keys, last + 1) is None:
            self.save()
            return self.write_status(log, "no fold key covers block " + str(last + 1))
        self.plan(last + 1, keys, now)
        closed = [w for w in self.state["windows"] if w["last"] is not None]
        live = [w for w in self.state["windows"] if w["last"] is None]
        while live and self.state["live"] >= 1 and self.fold_one(live[0], keys):   # the live fold goes first
            self.state["live"] -= 1
        for w in closed:
            while self.state["bf"] >= 1 and w["through"] < w["last"] and self.fold_one(w, keys):
                self.state["bf"] -= 1
            if self.state["bf"] < 1:
                break
        if closed:
            self.submit(log, closed[0], now)
        self.alarms(last, now)
        self.progress(now)
        self.save()
        return self.write_status(log)

    def clear_covered(self, last: int) -> None:
        """A window alarm at or below the log's last block belongs to a window the log covers: it is over, whoever committed it."""
        for name in [n for n in self.state["alarms"] if n.startswith("window-") and n[7:].isdigit() and int(n[7:]) <= last]:
            self.alarm(name, None)

    def covered(self, w: dict, proof_file: Path) -> None:
        self.state["windows"].remove(w)
        proof_file.unlink(missing_ok=True)
        self.alarm(f"window-{w['first']}", None)
        print(f"checkpoint: blocks {w['first']}..{w['last']} covered", file=sys.stderr, flush=True)

    def wait_for_commit(self, last: int, limit: "float | None" = None) -> bool:
        """After an answer that says nothing, the command may still commit: read the log, in short sleeps up to `limit` (default `unknown_wait`), until it covers block `last`."""
        limit = self.unknown_wait if limit is None else limit
        waited, deadline = 0.0, self.clock() + limit   # slow log reads count too: the wait ends by the clock, not only by the sleeps
        while True:
            try:
                again = self.canton.log()
            except (OSError, ValueError, KeyError, Refused, b.BuilderError, http.client.HTTPException):
                again = None   # the ledger is slow too: keep waiting
            if again is not None and again["lastNumber"] >= last:
                return True
            if waited >= limit or self.clock() >= deadline:
                return False
            self.sleep(UNKNOWN_POLL)
            waited += UNKNOWN_POLL

    def submit(self, log: dict, w: dict, now: float) -> None:
        first, last = w["first"], w["last"]
        if w["through"] < last or not (w["acc"] or "").startswith("fold:") or self.clock() < w["next_try"]:
            return
        window = [self.blocks[n] for n in range(first, last + 1)]
        proof_file = self.fold_file(w["acc"][5:])
        if not proof_file.is_file():   # the file is gone: fold the window again
            w["acc"], w["through"] = None, first - 1
            return
        log = self.canton.log()   # the pass folded for minutes since it read the log: a late commit may have archived that contract
        if log is None:
            return
        if log["lastNumber"] >= last:
            self.covered(w, proof_file)
            return
        if log["lastNumber"] + 1 != first:
            return   # the log is not where the window starts: the next pass plans again
        end = log["lastHashChain"]
        for x in window:
            end = chain_link(end, x.hash)
        if end != window[-1].link:
            self.fail(w, f"the window's hashes do not make the hash chain the record of block {last} holds")
            return
        proof_hex = proof_file.read_bytes().hex()
        cost = 3 * len(proof_hex) + 128 * len(window)   # the proof may ride three times in the request: argument, external call, record
        why = self.traffic_refusal(cost, now)
        if why:
            self.fail(w, why)
            return
        argument = {"count": str(len(window)), "hashes": [x.hash for x in window], "proofHex": proof_hex, "lastRecord": window[-1].cid}
        try:
            self.canton.submit(log["cid"], argument, f"ostia-cp-{log['chainId']}-{first}-{len(window)}")
        except Refused as e:
            if not self.wait_for_commit(last, 0):   # a log that covers the window means it committed, whatever the refusal said
                self.fail(w, f"Canton refused the checkpoint: {e}")
                return
        except Unknown as e:
            if not self.wait_for_commit(last):
                self.fail(w, f"no answer for the checkpoint: {e}")
                return
        self.covered(w, proof_file)

    def traffic_refusal(self, cost: int, now: float) -> "str | None":
        """Why the traffic does not cover the checkpoint and a reserve for the blocks, or None. With no balance source configured (`traffic_source` is "") the gate is open."""
        balance = self.canton.balance()
        if balance is None:
            return "the traffic balance cannot be read" if self.canton.traffic_source else None
        rate = self.rate(now)
        reserve = int(self.reserve_seconds * (self.assumed_bps if rate is None else rate))
        if balance < cost + reserve:
            return f"traffic: {balance} bytes left, the checkpoint needs about {cost} and the blocks {reserve}"
        return None

    def alarms(self, last: int, now: float) -> None:
        """`uncovered`: ALARM_WINDOWS windows have each failed ALARM_FAILS times in a row. A window the back-fill has not reached, or one that is only slow, is not one."""
        spent = [w for w in self.state["windows"] if w["fails"] >= ALARM_FAILS]
        late = None
        if len(spent) >= ALARM_WINDOWS:
            late = f"{len(spent)} windows are uncovered after their retries (the first from block {spent[0]['first']})"
        self.alarm("uncovered", late)


# ---- re-proving a lost leaf ---------------------------------------------------------------------------------------

class Reprover:
    """Proves a block again from the ledger: a scratch reth is rebuilt to the block's parent and the block run on it by network/replay_from_canton.py (discovery off,
    started only by network/reth/launch.sh), the input is made as for a live block, and the proof goes through the prover lock, the proof check and the archive."""

    def __init__(self, state_dir: str, party: str, prove_cmd: str, make_input_cmd: str, genesis: str, proof_check_cmd: str, archive: Archive, prover_url: str,
                 lock: "ProverLock | None", work: Path, chain_id: int, timeout: float = 1800.0, run=run_process, connect=None, ports: tuple = (18545, 18546, 18551)):
        self.dir, self.party, self.prove_cmd, self.make_input_cmd, self.genesis = Path(state_dir), party, prove_cmd, make_input_cmd, genesis
        self.check_cmd, self.archive, self.url, self.lock, self.work, self.chain_id = proof_check_cmd, archive, prover_url, lock, Path(work), chain_id
        self.timeout, self.run, self.connect = timeout, run, connect
        http_port, ws_port, engine_port = ports
        self.ws_port = ws_port
        self.env = {"CZE_STATE_DIR": str(self.dir), "RETH_CONTAINER": "cze-reth-reprove", "RETH_HTTP_PORT": str(http_port), "RETH_WS_PORT": str(ws_port),
                    "RETH_ENGINE_PORT": str(engine_port), "CZE_PERSIST": "1", "CZE_GENESIS_FILE": genesis}

    def has_data(self) -> bool:
        """reth-data holds files: launch.sh resumes only on data, and refuses to start fresh on it."""
        try:
            return (self.dir / "reth-data").is_dir() and any((self.dir / "reth-data").iterdir())
        except OSError:
            return True   # a folder this user cannot list is reth's own

    def launch(self) -> None:
        resume = (self.dir / "jwt.hex").exists() and self.has_data()
        # launch.sh runs make-state.sh on a fresh start only: on a resume the folder's genesis.json is brought to the chain's copy first, as the live node's is edited at a switch
        # (the settings are not part of the genesis hash).
        for script in (["network/make-state.sh"] if resume else []) + ["network/reth/launch.sh"]:
            code, _, err = self.run(["bash", str(ROOT / script)], {**self.env, **({"CZE_RESUME": "1"} if resume else {})}, 600)
            if code != 0:
                raise JobError(f"the scratch reth did not start: {err.strip()[-300:]}")

    def stop(self, *flags: str) -> None:
        self.run(["bash", str(ROOT / "network/reth/stop.sh"), *flags], self.env, 600)

    def replay(self, number: int, report: Path) -> tuple:
        argv = [sys.executable, str(ROOT / "network/replay_from_canton.py"), "check", "--from", str(number), "--to", str(number), "--report", str(report), "--party", self.party]
        return self.run(argv, self.env, self.timeout)

    def __call__(self, number: int, block: Block) -> str:
        """The scratch reth is up only for the replay and the two reads; it keeps its data for the next block and is stopped after each one."""
        self.work.mkdir(parents=True, exist_ok=True)
        folder = self.work / f"reprove-{number}"
        folder.mkdir(parents=True, exist_ok=True)
        ws = None
        try:
            self.launch()
            code, _, err = self.replay(number, folder / "check.json")
            if code != 0 and "past block" in err:   # the scratch reth is beyond this block: it starts again from nothing
                self.stop("--wipe-persistent")
                self.launch()
                code, _, err = self.replay(number, folder / "check.json")
            if code != 0:
                raise JobError(f"the scratch reth could not replay block {number}: {err.strip()[-300:]}")
            ws = self.connect(f"ws://127.0.0.1:{self.ws_port}")
            reth = b.Reth(SimpleNamespace(), ws)
            (folder / "block.json").write_text(json.dumps(reth.call("debug_getRawBlock", [hex(number)])))   # the raw block, as the builder's own input step writes it
            (folder / "witness.json").write_text(json.dumps(reth.call("debug_executionWitness", [hex(number)])))
        finally:
            if ws is not None and hasattr(ws, "close"):
                ws.close()
            self.stop("--keep-data")
        code, _, err = self.run([*shlex.split(self.make_input_cmd), str(folder / "block.json"), str(folder / "witness.json"), self.genesis, str(folder / "input.bin")], {}, self.timeout)
        if code != 0:
            raise JobError(f"the input tool failed for block {number}: {err.strip()[-300:]}")
        block_hash = "0x" + block.hash
        check = b.stark_proof_check(SimpleNamespace(proof_check_cmd=self.check_cmd), block_hash)
        publish = lambda ticket, stark: self.archive.publish(self.chain_id, number, block_hash, self.work, stark, lambda: False)
        pool = Pool([Prover("reprove", self.url or None)], self.timeout, lock=self.lock)
        proved = pool.prove(Job(None, self.prove_cmd, folder / "input.bin", folder / "out", check, None, "stark", publish))
        return proved.proof.sha256


def live_state_dir(env=None) -> Path:
    """The folder the live node itself uses: CZE_STATE_DIR, else state/ in the checkout (the default of launch.sh and stop.sh)."""
    return Path((env if env is not None else os.environ).get("CZE_STATE_DIR") or ROOT / "state")


def reprove_dir_clash(scratch: str, live: Path) -> "str | None":
    """Why `scratch` may not be the re-prove's state folder, or None. A re-prove starts a reth on its folder and, for a block the data is past, wipes its reth-data,
    so neither the live folder nor a reth-data that is the live one (a link, a spelling) can be it."""
    folder, node = Path(scratch).resolve(), live.resolve()
    if folder == node or (folder / "reth-data").resolve() == (node / "reth-data").resolve():
        return f"--reprove-state-dir {scratch} is the live node's state folder ({live}): a re-prove would start a second reth on its data and could wipe it; use a folder of its own"
    return None


# ---- the command ---------------------------------------------------------------------------------------------------

def env_number(name: str, default, kind=float):
    return kind(os.environ[name]) if os.environ.get(name, "").strip() else default


def main(argv=None) -> int:
    e = os.environ
    ap = argparse.ArgumentParser(description="Fold the committed blocks' proofs and submit them as checkpoints.")
    ap.add_argument("command", choices=["run", "once"])
    ap.add_argument("--work-dir", default=e.get("CZE_CHECKPOINT_DIR") or str(Path(e.get("CZE_WORK_DIR", Path(e.get("CZE_STATE_DIR", ROOT / "state")) / "builder")) / "checkpoint"),
                    help="the checkpointer's own folder: state.json, status.json, the block list and the fold proofs (also CZE_CHECKPOINT_DIR)")
    ap.add_argument("--fold-cmd", default=e.get("CZE_FOLD_CMD", ""), help="`CMD --free-a <w,x,y,z> --free-b <w,x,y,z> <out> <a> <b>` (prover/fold-one.sh): folds two proofs (`leaf:<sha256>` or `fold:<sha256>`) into <out> and prints its SHA-256 (also CZE_FOLD_CMD)")
    ap.add_argument("--free-cmd", default=e.get("CZE_FREE_CMD", "zk-fold"), help="the zk-fold program, run as `CMD free-inputs chain` for the free inputs of each fold (also CZE_FREE_CMD)")
    ap.add_argument("--archive-put-cmd", default=e.get("CZE_ARCHIVE_PUT_CMD", ""), help="the builder's archive command, run as `CMD <file> fold <sha256>` (also CZE_ARCHIVE_PUT_CMD)")
    ap.add_argument("--prover-lock", default=e.get("CZE_PROVER_LOCK", ""), help="the lock file the builder's --prover-lock names (also CZE_PROVER_LOCK); given to the fold command in CZE_PROVER_LOCK")
    ap.add_argument("--checkpoint-every", type=float, default=env_number("CZE_CHECKPOINT_EVERY", EVERY), help=f"seconds of block time in a window (default {EVERY:g})")
    ap.add_argument("--checkpoint-max-leaves", type=int, default=env_number("CZE_CHECKPOINT_MAX_LEAVES", MAX_LEAVES, int), help=f"the most blocks in a window (default {MAX_LEAVES})")
    ap.add_argument("--backfill-folds-per-interval", type=int, default=env_number("CZE_BACKFILL_FOLDS_PER_INTERVAL", BACKFILL_K, int),
                    help=f"back-fill folds started after each new block's own fold; 0 holds the back-fill (default {BACKFILL_K})")
    ap.add_argument("--block-reserve-seconds", type=float, default=env_number("CZE_BLOCK_RESERVE_SECONDS", RESERVE_SECONDS), help="seconds of the blocks' traffic a checkpoint leaves in the balance")
    ap.add_argument("--traffic-url", default=e.get("CZE_TRAFFIC_URL", ""), help="the participant's own traffic state (also CZE_TRAFFIC_URL); with neither this nor --traffic-scan-url there is no traffic gate")
    ap.add_argument("--traffic-scan-url", default=e.get("CZE_TRAFFIC_SCAN_URL", ""), help="an SV's Scan API base URL (also CZE_TRAFFIC_SCAN_URL): the traffic balance is its member traffic status of this participant (the source on a Canton Network participant); goes before --traffic-url")
    ap.add_argument("--traffic-member-id", default=e.get("CZE_TRAFFIC_MEMBER_ID", ""), help="the participant's id for the Scan, PAR::name::fingerprint (also CZE_TRAFFIC_MEMBER_ID); not set: read from the ledger")
    ap.add_argument("--traffic-domain-id", default=e.get("CZE_TRAFFIC_DOMAIN_ID", ""), help="the synchronizer's id for the Scan (also CZE_TRAFFIC_DOMAIN_ID); not set: the one synchronizer the ledger says the participant is connected to")
    ap.add_argument("--journal-dir", default=e.get("CZE_JOURNAL_DIR", ""), help="the builder's journal folder, read for the blocks' traffic rate (default: journal beside the work folder)")
    ap.add_argument("--after-offset", type=int, default=env_number("CZE_CHECKPOINT_AFTER_OFFSET", 0, int), help="the ledger offset before block N: where the first read of block records starts")
    ap.add_argument("--unknown-wait", type=float, default=env_number("CZE_CHECKPOINT_UNKNOWN_WAIT", UNKNOWN_WAIT),
                    help=f"seconds the log is polled for a Checkpoint that answered 503 or nothing and may commit late, before the window counts a failure (default {UNKNOWN_WAIT:g}; also CZE_CHECKPOINT_UNKNOWN_WAIT)")
    ap.add_argument("--fold-setups", default=e.get("CZE_FOLD_SETUPS", ""),
                    help="a JSON file {program key: {zisk_dir, zisk_home, agg_toml, bin_dir}}: a window folds with the setup of the fold key that covers its first block (also CZE_FOLD_SETUPS); a key with no entry folds as the plain command")
    ap.add_argument("--package-id", default=e.get("CZE_PACKAGE_ID", ""))
    ap.add_argument("--idle-seconds", type=float, default=2.0)
    ap.add_argument("--reprove-state-dir", default=e.get("CZE_REPROVE_STATE_DIR", ""), help="the scratch reth's state folder for re-proving a lost leaf (also CZE_REPROVE_STATE_DIR); not set: no re-prove")
    ap.add_argument("--prover", default=(e.get("CZE_STARK_PROVERS", "").split(",")[0].split("=")[-1].strip()), help="the coordinator URL a re-proved leaf goes to")
    args = ap.parse_args(argv)
    for flag, value in (("--fold-cmd", args.fold_cmd), ("--archive-put-cmd", args.archive_put_cmd)):
        if not value.strip():
            print(f"bad arguments: set {flag}", file=sys.stderr)
            return 1
    if args.checkpoint_every <= 0 or not MIN_LEAVES <= args.checkpoint_max_leaves or args.backfill_folds_per_interval < 0:
        print("bad arguments: --checkpoint-every must be positive, --checkpoint-max-leaves at least 2, --backfill-folds-per-interval not negative", file=sys.stderr)
        return 1
    if args.unknown_wait < 0:
        print("bad arguments: --unknown-wait must not be negative", file=sys.stderr)
        return 1
    try:
        setups = load_fold_setups(args.fold_setups)
    except ValueError as err:
        print(f"bad arguments: --fold-setups: {err}", file=sys.stderr)
        return 1
    try:
        user, party = e["CZE_LEDGER_USER"], e["CZE_BUILDER_PARTY"]
    except KeyError as err:
        print(f"bad arguments: set {err.args[0]}", file=sys.stderr)
        return 1
    if args.reprove_state_dir and (clash := reprove_dir_clash(args.reprove_state_dir, live_state_dir(e))):
        print(f"bad arguments: {clash}", file=sys.stderr)
        return 1
    canton = Canton(e.get("CZE_LEDGER_URL", "http://127.0.0.1:7575"), user, party, e.get("CZE_LEDGER_TOKEN", ""), e.get("CZE_LEDGER_TOKEN_FILE", ""), args.package_id, args.traffic_url,
                    args.traffic_scan_url, args.traffic_member_id, args.traffic_domain_id)
    if setups:
        print(f"checkpoint: fold setups for {len(setups)} program key(s): {', '.join(k[:8] for k in sorted(setups))}", file=sys.stderr, flush=True)
    print(f"checkpoint: traffic gate: {canton.traffic_source or 'off (no --traffic-scan-url and no --traffic-url)'}", file=sys.stderr, flush=True)
    journal_dir = args.journal_dir or str(Path(args.work_dir).parent / "journal")
    archive = Archive(args.archive_put_cmd.strip())
    lock = ProverLock(args.prover_lock) if args.prover_lock else None
    reprove = None
    if args.reprove_state_dir:
        from websockets.sync.client import connect
        log = canton.log()
        reprove = Reprover(args.reprove_state_dir, party, e.get("CZE_PROVE_CMD", str(ROOT / "prover/prove-one.sh")), e.get("CZE_MAKE_INPUT_CMD", str(ROOT / "prover/make-input.sh")),
                           e.get("CZE_GENESIS", str(ROOT / "network/genesis.json")), e.get("CZE_PROOF_CHECK_CMD", "zk-sidecar proof-facts"), archive, args.prover, lock,
                           Path(args.work_dir), log["chainId"] if log else 0, connect=connect)
    cp = Checkpointer(canton, args.work_dir, args.fold_cmd, archive, args.prover_lock or None, args.checkpoint_every, args.checkpoint_max_leaves, args.backfill_folds_per_interval,
                      args.block_reserve_seconds, rate=lambda now: block_rate(journal_dir, now), reprove=reprove, after_offset=args.after_offset, free_cmd=args.free_cmd,
                      unknown_wait=args.unknown_wait, fold_setups=setups)
    while True:
        try:
            cp.pass_()
        except (OSError, ValueError, KeyError, Refused, b.BuilderError, http.client.HTTPException) as err:   # Canton or a file did not answer: the next pass tries again
            print(f"checkpoint: {type(err).__name__}: {str(err)[:300]}", file=sys.stderr, flush=True)
        if args.command == "once":
            return 0
        time.sleep(args.idle_seconds)


if __name__ == "__main__":
    sys.exit(main())
