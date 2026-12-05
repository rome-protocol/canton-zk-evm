"""The archive put and the push of a STARK block's proof: what the builder does between the proof and the Advance. See README.md, "STARK blocks".

The builder never calls a storage product. It runs the command of `--archive-put-cmd` as `<command> <file> <class> <sha256>` (class `leaf` or `block`),
which exits 0 only after the object is durably stored and read back with the same SHA-256; a put that fails is tried again with back-off and the Advance
is not sent until it has worked. It also pushes the proof to every `--proof-push-url`: a push that fails is no error, the sidecar pulls what it misses.

Nothing here touches reth, Canton or the journal: it runs in the prover pool's job thread (provers.Pool, `Job.publish`) and hands its facts back."""
import hashlib, http.client, json, os, sys, threading, time, urllib.parse
from pathlib import Path

from provers import JobError, Stark, run_command

PUT_TIMEOUT = 120.0        # seconds the put command may take: a longer one is killed and counts as a failed put
RETRY_START = 1.0          # seconds before a failed put is tried again; doubles after each failure
RETRY_MAX = 30.0           # ... up to this
PUSH_TIMEOUT = 10.0        # seconds one push may take (connect and answer each)
PUSH_ROUTE = "/api/v1/proof/"   # the proof store's put route: PUT <base>/api/v1/proof/<sha256>, the raw bytes as the body
PUSH_ANSWERS = (200, 201)  # 201 stored, 200 already held


def manifest_bytes(stark: Stark) -> bytes:
    """The leaf's manifest object, `blocks/<chainId>/<number>-<blockHash>.json`: what the proof states and its size."""
    facts = stark.facts or {}
    return json.dumps({"proofSha256": stark.sha256, "kind": "leaf", "programVK": facts.get("programVK"), "rootC": facts.get("rootC"), "bytes": stark.size},
                      sort_keys=True, separators=(",", ":")).encode()


class Archive:
    """One builder's archive settings and what it has put. `run`, `sleep` and `clock` are replaceable for tests."""

    def __init__(self, put_cmd: str, push_urls: tuple = (), push_token_file: str = "", run=run_command, sleep=time.sleep, clock=time.monotonic,
                 retry_start: float = RETRY_START, retry_max: float = RETRY_MAX, put_timeout: float = PUT_TIMEOUT, push=None):
        self.put_cmd, self.push_urls, self.auth_file = put_cmd, tuple(push_urls), push_token_file
        self.run, self.sleep, self.clock = run, sleep, clock
        self.retry_start, self.retry_max, self.put_timeout = retry_start, retry_max, put_timeout
        self.push_one = push or push_proof
        self.lock = threading.Lock()
        self.manifests: dict = {}   # (chainId, number, blockHash) -> the proof hashes whose manifests were put for that block, in order: a block proved again gets `-r<k>`

    def manifest_name(self, chain_id: int, number: int, block_hash: str, sha: str) -> str:
        """`<number>-<blockHash>.json` for a block's first proof and `<number>-<blockHash>-r<k>.json` for the k-th other proof of the same block that this
        process archived (a block cut again from the same transactions is the same block, and a create-only store never takes a second object by one name).
        The same proof again keeps its name."""
        with self.lock:
            seen = self.manifests.setdefault((chain_id, number, block_hash), [])
            if sha not in seen:
                seen.append(sha)
            k = seen.index(sha)
        return f"{number}-{block_hash.removeprefix('0x').lower()}" + (f"-r{k}" if k else "") + ".json"

    def put(self, file: Path, cls: str, sha: str, cancelled, env: dict | None = None, max_tries: int | None = None) -> dict:
        """Runs the put command until it exits 0, with back-off between tries. A cancelled job or a stop ends the wait: JobError (outcome cancelled).
        `max_tries` ends the wait too, after that many failed tries (the shadow job's: a test put must not hold anything for ever). Returns {"tries"}."""
        delay, tries = self.retry_start, 0
        while True:
            tries += 1
            try:
                self.run(self.put_cmd, [str(file), cls, sha], env=env, timeout=self.put_timeout)
                return {"tries": tries}
            except (JobError, OSError) as e:   # a put command that cannot be started is a failed put too: no Advance until it works
                print(f"archive put: {cls} {sha[:12]} failed (try {tries}), again in {delay:g} s: {str(e)[:200]}", file=sys.stderr, flush=True)
                if max_tries is not None and tries >= max_tries:
                    raise JobError(f"the {cls} put failed {tries} times: {str(e)[:200]}") from None
            self.wait(delay, cancelled)
            delay = min(delay * 2, self.retry_max)

    def wait(self, seconds: float, cancelled) -> None:
        end = self.clock() + seconds
        while True:
            if cancelled():
                raise JobError("cancelled" if cancelled() == "cancelled" else "stopped while the archive was unavailable", outcome="cancelled")
            left = end - self.clock()
            if left <= 0:
                return
            self.sleep(min(left, 0.25))

    def push(self, sha: str, data: bytes) -> dict:
        """Pushes the proof to every push URL, one thread each. A failure is a count, never an error. Returns {"pushed", "failed", "seconds"}."""
        began = self.clock()
        results: list = [False] * len(self.push_urls)

        def one(i: int, url: str) -> None:
            try:
                results[i] = self.push_one(url, self.auth_file, sha, data, PUSH_TIMEOUT)
            except Exception as e:   # a push that cannot be made is a miss, said on the log
                print(f"proof push: {type(e).__name__}: {str(e)[:200]}", file=sys.stderr, flush=True)
        threads = [threading.Thread(target=one, args=(i, u), daemon=True, name="proof-push") for i, u in enumerate(self.push_urls)]
        for t in threads:
            t.start()
        for t in threads:
            t.join()
        ok = sum(1 for r in results if r)
        return {"pushed": ok, "failed": len(results) - ok, "seconds": round(self.clock() - began, 3)}

    def publish(self, chain_id: int, number: int, block_hash: str, work: Path, stark: Stark, cancelled) -> dict:
        """What happens to a STARK proof before its block's Advance: the proof is pushed to the confirmers' sidecars (in threads, while the put runs), the
        proof and its manifest are put to the archive, and only when both puts have exited 0 does this return. The facts go to the journal."""
        if not self.put_cmd:
            raise JobError("a STARK block needs --archive-put-cmd: the Advance is not sent before the proof is in the archive")
        began = self.clock()
        data = None
        pushing = None
        pushed: dict = {}
        if self.push_urls:
            data = stark.path.read_bytes()
            if hashlib.sha256(data).hexdigest() != stark.sha256:
                raise JobError("proof.stark changed after it was hashed")
            pushing = threading.Thread(target=lambda: pushed.update(self.push(stark.sha256, data)), daemon=True, name="proof-push-all")
            pushing.start()
        try:
            leaf = self.put(stark.path, "leaf", stark.sha256, cancelled)
            name = self.manifest_name(chain_id, number, block_hash, stark.sha256)
            body = manifest_bytes(stark)
            folder = work / "manifest"
            folder.mkdir(parents=True, exist_ok=True)
            file = folder / name
            file.write_bytes(body)
            env = {"CZE_ARCHIVE_NAME": f"blocks/{chain_id}/{name}", "CZE_ARCHIVE_CHAIN_ID": str(chain_id), "CZE_ARCHIVE_NUMBER": str(number),
                   "CZE_ARCHIVE_BLOCK_HASH": block_hash.removeprefix("0x").lower()}
            block = self.put(file, "block", hashlib.sha256(body).hexdigest(), cancelled, env=env)
        finally:
            if pushing is not None:
                pushing.join()
        put_seconds = round(self.clock() - began, 3)
        facts = {"sha256": stark.sha256, "bytes": stark.size, "seconds": put_seconds, "tries": leaf["tries"] + block["tries"], "object": f"blocks/{chain_id}/{name}"}
        if self.push_urls:
            facts["push"] = pushed
        return facts


def push_proof(base_url: str, token_file: str, sha: str, data: bytes, timeout: float = PUSH_TIMEOUT) -> bool:
    """`PUT <base_url>/api/v1/proof/<sha>` with the bearer token the file holds (read again for each push), the bytes as the body. True for 200 or 201.
    No redirect is followed. The sidecar's put listener is on a private address, so plain http is allowed."""
    url = urllib.parse.urlsplit(base_url)
    if url.scheme not in ("http", "https") or not url.hostname:
        raise ValueError("the push URL is not an http or https URL")
    token = Path(token_file).read_text().strip()
    if not token:
        raise ValueError("the push token file is empty")
    conn = (http.client.HTTPSConnection if url.scheme == "https" else http.client.HTTPConnection)(url.hostname, url.port, timeout=timeout)
    try:
        conn.request("PUT", f"{url.path.rstrip('/')}{PUSH_ROUTE}{sha}", body=data,
                     headers={"authorization": f"Bearer {token}", "content-type": "application/octet-stream", "content-length": str(len(data))})
        response = conn.getresponse()
        response.read(4096)
        return response.status in PUSH_ANSWERS
    finally:
        conn.close()
