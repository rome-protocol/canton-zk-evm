"""The shadow job: a STARK proof of a committed PLONK block, made on the shadow prover, checked, stored and verified by a scratch sidecar. See README.md, "The shadow".

It runs beside the chain and is never in a block's path. After every `--shadow-every`th committed PLONK block the producer hands the block over (`Shadow.committed`);
a thread proves it, runs the proof check, puts the proof with class `shadow`, pushes the same bytes to the scratch sidecar and sends it the `verify3` line.
It sends no `Advance` and changes nothing on the chain. A job that finds the shadow prover busy is dropped. Job threads never touch the journal: they leave
their result in an outbox that the producer's own thread writes (`Shadow.drain`), as for the prover pool."""
import hashlib, http.client, os, shutil, threading, time, urllib.parse
from pathlib import Path

from archive import PUSH_TIMEOUT, push_proof
from provers import Job, JobError, Pool, Prover

VERIFY_ROUTE = "/api/v1/external-call"      # the sidecar's extension endpoint
FUNCTION_HEADER = "X-Daml-External-Function-Id"
VERIFY_TIMEOUT = 60.0      # seconds the sidecar may take to answer a verify3 line (it may fetch the proof and checks a STARK)
PUT_TRIES = 3              # tries of the shadow put before the job fails
SHA256_HEX_LENGTH = 64
ANSWER_FIELDS = ("programVK", "rootC", "blockHash", "parent", "number", "stateRoot", "timestamp", "gasLimit", "gasUsed", "txCount")


def verify3_line(proof_sha256: str, header_hex: str, txs_hex: str) -> str:
    """The line the sidecar's `verify3` takes: the SHA-256 of the rest as 64 lowercase hex, then the proof's own SHA-256, the header behind its length (10
    decimal digits) and the transactions: what `Zk.Hex.verify3Line` writes."""
    body = proof_sha256 + f"{len(header_hex):010d}" + header_hex + txs_hex
    return hashlib.sha256(body.encode()).hexdigest() + body


def send_verify3(url: str, line: str, timeout: float = VERIFY_TIMEOUT) -> str:
    """POSTs the line to the sidecar's extension endpoint (a URL with no path gets the route) and returns the answer line: the body of the answer is its hex."""
    parts = urllib.parse.urlsplit(url)
    if parts.scheme not in ("http", "https") or not parts.hostname:
        raise ValueError("the verify URL is not an http or https URL")
    path = parts.path if parts.path not in ("", "/") else VERIFY_ROUTE
    conn = (http.client.HTTPSConnection if parts.scheme == "https" else http.client.HTTPConnection)(parts.hostname, parts.port, timeout=timeout)
    try:
        body = line.encode()
        conn.request("POST", path, body=body, headers={FUNCTION_HEADER: "verify3", "content-type": "text/plain", "content-length": str(len(body))})
        response = conn.getresponse()
        text = response.read(1 << 16)
        if response.status != 200:
            raise JobError(f"the scratch sidecar answered {response.status}: {text[:200].decode(errors='replace')}")
        try:
            return bytes.fromhex(text.decode().strip()).decode()
        except (ValueError, UnicodeError):
            raise JobError("the scratch sidecar's answer is not hex text") from None
    finally:
        conn.close()


def unlike(answer: str, expect: dict, facts: dict | None) -> str | None:
    """Why a verify3 answer is not the committed block's, or None when it is. `answer` is `ok <programVK> <rootC> <blockHash> <parent> <number> <stateRoot>
    <timestamp> <gasLimit> <gasUsed> <txCount>`; `expect` has the committed block's blockHash, parent, number, timestamp, gasLimit, gasUsed and txCount (and
    stateRoot when known); `facts` is what the proof check read from the proof (programVK, rootC), which the answer must repeat."""
    parts = answer.split()
    if not parts or parts[0] != "ok":
        return f"the scratch sidecar refused the proof: {answer[:300] or 'no answer'}"
    if len(parts) != 1 + len(ANSWER_FIELDS):
        return f"the scratch sidecar's answer has {len(parts) - 1} fields, not {len(ANSWER_FIELDS)}"
    got = dict(zip(ANSWER_FIELDS, (p.lower().removeprefix("0x") for p in parts[1:])))
    wanted = {k: str(v).lower().removeprefix("0x") for k, v in expect.items() if v is not None}
    if facts:
        wanted.update({k: str(facts[k]).lower() for k in ("programVK", "rootC") if facts.get(k)})
    for key, value in wanted.items():
        if got.get(key) != value:
            return f"the scratch sidecar's {key} is {got.get(key)}, not the block's {value}"
    return None


class Shadow:
    """One shadow prover and what it has done. `prove_cmd` is the prove command, `check_for(block_hash)` gives a job's proof check (builder.stark_proof_check),
    `archive` the archive (builder's `Archive`, whose put command takes class `shadow`). `run`, `send`, `push` and `clock` are replaceable for tests."""

    def __init__(self, prover: Prover, every: int, prove_cmd: str, check_for, archive, put_url: str, verify_url: str, token_file: str, work_dir: str,
                 timeout: float, stop: threading.Event | None = None, stark_from: int | None = None, run=None, send=send_verify3, push=push_proof,
                 clock=time.monotonic, lock=None):
        self.prover, self.every, self.prove_cmd, self.check_for, self.archive = prover, every, prove_cmd, check_for, archive
        self.put_url, self.verify_url, self.token_file, self.work_dir = put_url, verify_url, token_file, Path(work_dir)
        self.stop, self.stark_from, self.send, self.push, self.clock = stop, stark_from, send, push, clock
        self.pool = Pool([prover], timeout, **({"run": run} if run else {}))   # one prover: tried once, with no health and no retry (Pool.try_once)
        self.pool.lock = lock         # --prover-lock: one try, never a wait (Pool.try_once)
        self.lock = threading.RLock()
        self.busy = False
        self.seen = 0                 # committed PLONK blocks seen: every `every`th is shadowed
        self.outbox: list = []        # the journal lines the job threads leave: {"event", ...}
        self.counts = {"ok": 0, "failed": 0, "dropped": 0}
        self.threads: list = []
        for old in self.work_dir.glob("shadow-*"):   # a crash leaves its folder behind (a hard link of the input)
            if old.is_dir():
                shutil.rmtree(old, ignore_errors=True)

    def committed(self, staged: dict) -> None:
        """Called by the producer's thread for a committed PLONK block; never raises and never waits for the job. `staged`: number, block_hash, input (the block's
        input file), header_hex, txs_hex and expect (what the sidecar's answer must say). Nothing starts once `--stark-from` is set: the shadow prover is the STARK
        pool's machine, and a job of the last PLONK block could hold its GPU when the first STARK block arrives."""
        if self.stark_from is not None:
            return
        self.seen += 1
        if self.seen % self.every:
            return
        with self.lock:
            if self.busy:
                self._leave("shadow_dropped", staged, reason="the shadow prover is busy with an earlier block")
                return
            self.busy = True
        try:
            folder = self.work_dir / f"shadow-{staged['number']}-{os.getpid()}-{time.time_ns()}"
            folder.mkdir(parents=True, exist_ok=True)
            try:
                os.link(staged["input"], folder / "input.bin")   # the block's own attempt folder may be pruned before the job reads it
            except OSError:
                shutil.copyfile(staged["input"], folder / "input.bin")
        except Exception as e:
            with self.lock:
                self.busy = False
            self._leave("shadow_fail", staged, reason=f"the input could not be kept for the shadow: {type(e).__name__}: {str(e)[:200]}", seconds=0.0)
            return
        thread = threading.Thread(target=self._job, args=(staged, folder), daemon=True, name="shadow-job")
        self.threads = [t for t in self.threads if t.is_alive()] + [thread]
        thread.start()

    def _leave(self, event: str, staged: dict, **fields) -> None:
        with self.lock:
            self.outbox.append({"event": event, "number": staged["number"], "block_hash": staged["block_hash"], **fields})
            key = {"shadow_ok": "ok", "shadow_fail": "failed", "shadow_dropped": "dropped"}[event]
            self.counts[key] += 1

    def drain(self) -> list:
        """The journal lines the jobs have left since the last call, oldest first: [{"event", ...}]."""
        with self.lock:
            out, self.outbox = self.outbox, []
        return out

    def status(self) -> dict:
        with self.lock:
            return {"every": self.every, "running": self.busy, **self.counts}

    def cancelled(self):
        return "stopped" if self.stop is not None and self.stop.is_set() else None

    def _job(self, staged: dict, folder: Path) -> None:
        began = self.clock()
        try:
            out = folder / "out"
            job = Job(None, self.prove_cmd, folder / "input.bin", out, self.check_for(staged["block_hash"]), None, "stark", None)
            stark = self.pool.try_once(self.prover, job, out)
            proved = round(self.clock() - began, 3)
            put = self.archive.put(stark.path, "shadow", stark.sha256, self.cancelled, max_tries=PUT_TRIES)
            data = stark.path.read_bytes()
            if hashlib.sha256(data).hexdigest() != stark.sha256:
                raise JobError("proof.stark changed after it was hashed")
            if not self.push(self.put_url, self.token_file, stark.sha256, data, PUSH_TIMEOUT):
                raise JobError("the scratch sidecar did not take the proof")
            answer = self.send(self.verify_url, verify3_line(stark.sha256, staged["header_hex"], staged["txs_hex"]))
            why = unlike(answer, staged["expect"], stark.facts)
            if why:
                raise JobError(why)
            self._leave("shadow_ok", staged, seconds=round(self.clock() - began, 3), prove_seconds=proved, sha256=stark.sha256, bytes=stark.size, tries=put["tries"])
        except JobError as e:
            seconds = round(self.clock() - began, 3)
            if e.unavailable and not e.connection:   # the coordinator refused at once: its worker is busy or gone, which a test proof does not wait for
                self._leave("shadow_dropped", staged, reason=f"the shadow prover is not free: {str(e)[:200]}")
            else:
                self._leave("shadow_fail", staged, seconds=seconds, reason=str(e)[:400], **({"outcome": e.outcome} if e.outcome != "failed" else {}))
        except Exception as e:   # a job thread never dies silently
            self._leave("shadow_fail", staged, seconds=round(self.clock() - began, 3), reason=f"{type(e).__name__}: {str(e)[:300]}")
        finally:
            with self.lock:
                self.busy = False
            shutil.rmtree(folder, ignore_errors=True)
