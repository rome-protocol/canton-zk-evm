#!/usr/bin/env python3
"""A stand-in for the sidecar's proof checks, for the local proof-switch test only (tests/demo_proof_switch.sh). There is no GPU in CI, so
there is no real STARK and no real PLONK proof. This answers `verify2` (a PLONK block) and `verify3` (a STARK block) itself, with the proof
check replaced by a check of the stand-in proofs the test's prover writes, and with the rest as the real sidecar has it: the line's form and its
SHA-256, the proof found by its hash (the real sidecar's read route first, then the archive folder, which is the pull), the proof's program key and
root against the listed keys, the key ranges and the kinds of proof, the block's header against the hash the proof commits to, and the same
answer line. Every other call, `legs` in particular, goes to the REAL sidecar. What this does not do: verify a zero-knowledge proof. What it
takes as a proof is only what tests/demo_proof_prove.sh writes (a PLONK stand-in of 1,344 bytes as tests/demo_sidecar.py has it, and a text line
for a STARK).

The refusal texts are the real sidecar's (sidecar/src/lib.rs). tests/demo_proof_switch.sh asks the real sidecar the same questions where it can be
asked with no proof, and compares.

Usage: demo_proof_sidecar.py <port> <real sidecar port> [--store-url URL] [--archive-dir DIR] [--lines-dir DIR] --key <programVK>:<rootC>:plonk|stark[@from..until] ...
  --store-url   the real sidecar's put listener (it serves the read route): the proofs the builder pushed
  --archive-dir the archive folder, read as the pull: <dir>/leaf/<sha[0:2]>/<sha>
  --lines-dir   a folder where each verify3 line is kept as verify3-<block number>.line, for the test to put to the real sidecar
  Every answer to verify3 is noted in "$FAKE_LOG.proofs" as "<port> <store|pull|missing> <sha256>"."""
import argparse, hashlib, http.server, os, re, sys, urllib.error, urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "builder"))
from keccak import keccak256
import demo_sidecar as base

OTHER_PROGRAM = "the proof was made by another program or ZisK release"
NOT_VERIFIED = "the proof does not verify"
PLONK_IN_STARK = "a PLONK proof is not accepted for a block in a STARK range"
PLAIN_IN_PLONK = "a plain proof is not accepted for a block in a PLONK range"
KEY_NOT_VALID = "the proof's key is not valid for this block number"
NOT_AVAILABLE = "the proof is not available"
HASH_MISMATCH = "the proof does not match its hash"
HEADER_MISMATCH = "the header does not hash to the proven block hash"
NOT_1344 = "the proof is not 1,344 bytes"
MALFORMED = "malformed input"
MAX_PROOF_BYTES = 1 << 20
HEX = re.compile(r"([0-9a-f]{2})*")


class Key:
    def __init__(self, text: str):
        pins, _, blocks = text.partition("@")
        vk, rc, kind = pins.split(":")
        if kind not in ("plonk", "stark") or len(vk) != 64 or len(rc) != 64:
            raise SystemExit(f"bad --key {text}")
        self.vk, self.rc, self.kind = vk, rc, kind
        first, _, until = blocks.partition("..") if blocks else ("", "", "")
        self.first, self.until = int(first or 0), (int(until) if until else None)

    def covers(self, number: int) -> bool:
        return number >= self.first and (self.until is None or number < self.until)


class Sidecar:
    def __init__(self, keys, store_url=None, archive_dir=None, lines_dir=None):
        self.keys, self.store_url, self.archive_dir, self.lines_dir = keys, store_url, archive_dir, lines_dir

    def of(self, kind):
        return [k for k in self.keys if k.kind == kind]

    def covered(self, kind, number):
        return any(k.covers(number) for k in self.of(kind))

    def ok_line(self, key, block_hash, header):
        f = base.items(header)
        number, ts, gas_limit, gas_used = (int.from_bytes(f[i], "big") for i in (8, 11, 9, 10))
        return number, [key.vk, key.rc, block_hash, f[0].hex(), str(number), f[3].hex(), str(ts), str(gas_limit), str(gas_used)]

    def answer(self, key, block_hash, header, txs):
        number, fields = self.ok_line(key, block_hash, header)
        count = len(base.items(txs)) if txs else 0
        return number, " ".join(["ok", *fields, str(count)])

    def split(self, line):
        """(hash check, body) of a verify2 or verify3 line, or the refusal."""
        if len(line) < 64 or hashlib.sha256(line[64:].encode()).hexdigest() != line[:64]:
            return None
        return line[64:]

    def verify2(self, line):
        body = self.split(line)
        first = base.length_prefixed(body) if body is not None else None
        second = base.length_prefixed(first[1]) if first else None
        if not second or any(HEX.fullmatch(f) is None for f in (first[0], second[0], second[1])):
            return "no " + MALFORMED
        proof, header, txs = (bytes.fromhex(f) for f in (first[0], second[0], second[1]))
        plonk = self.of("plonk")
        found = proof[768:832] if len(proof) == 1344 else None
        key = next((k for k in plonk if found and found == bytes.fromhex(k.vk + k.rc)), None)
        committed = base.committed_hash(proof[832:]) if len(proof) == 1344 else None
        if key is None:
            if plonk or not committed:
                return "no " + (OTHER_PROGRAM if plonk and found else NOT_1344 if found is None else NOT_VERIFIED)
            number = int.from_bytes(base.items(header)[8], "big") if keccak256(header).hex() == committed else None
            return "no " + (PLONK_IN_STARK if number is not None and self.covered("stark", number) else NOT_VERIFIED)
        if committed is None or keccak256(header).hex() != committed:
            return "no " + (HEADER_MISMATCH if committed else NOT_VERIFIED)
        number, answer = self.answer(key, committed, header, txs)
        if not key.covers(number):
            return "no " + (PLONK_IN_STARK if self.covered("stark", number) else KEY_NOT_VALID)
        return answer

    def fetch(self, sha):
        """(proof bytes, where from): the real sidecar's read route, then the archive folder."""
        if self.store_url:
            try:
                with urllib.request.urlopen(f"{self.store_url}/api/v1/proof/{sha}", timeout=10) as r:
                    data = r.read(MAX_PROOF_BYTES + 1)
                if hashlib.sha256(data).hexdigest() == sha:
                    return data, "store"
            except (urllib.error.URLError, OSError):
                pass
        if self.archive_dir:
            # The name is looked up among the files listed under leaf/, so the request never becomes a path.
            leaf = os.path.join(self.archive_dir, "leaf")
            if os.path.isdir(leaf):
                for shard in sorted(os.listdir(leaf)):
                    shard_dir = os.path.join(leaf, shard)
                    if not os.path.isdir(shard_dir):
                        continue
                    for name in os.listdir(shard_dir):
                        if name == sha:
                            data = Path(os.path.join(shard_dir, name)).read_bytes()
                            if hashlib.sha256(data).hexdigest() == sha:
                                return data, "pull"
        return None, "missing"

    def verify3(self, line, port):
        body = self.split(line)
        sha = body[:64] if body is not None else ""
        rest = base.length_prefixed(body[64:]) if body is not None and re.fullmatch("[0-9a-f]{64}", sha) else None
        if not rest or any(HEX.fullmatch(f) is None for f in rest):
            return "no " + MALFORMED
        header, txs = bytes.fromhex(rest[0]), bytes.fromhex(rest[1])
        data, source = self.fetch(sha)
        with open(os.environ["FAKE_LOG"] + ".proofs", "a") as log:
            log.write(f"{port} {source} {sha}\n")
        if data is None:
            return "no " + NOT_AVAILABLE
        if self.lines_dir:
            number = int.from_bytes(base.items(header)[8], "big")
            (Path(self.lines_dir) / f"verify3-{number}.line").write_text(line)
        parts = data.decode(errors="replace").split()
        if len(data) > 400 or len(parts) != 5 or parts[0] != "STANDIN-STARK" or any(not re.fullmatch("[0-9a-f]{64}", p) for p in parts[1:4]):
            return "no " + NOT_VERIFIED
        key = next((k for k in self.of("stark") if (k.vk, k.rc) == (parts[1], parts[2])), None)
        if key is None:
            return "no " + OTHER_PROGRAM
        if keccak256(header).hex() != parts[3]:
            return "no " + HEADER_MISMATCH
        number, answer = self.answer(key, parts[3], header, txs)
        if not key.covers(number):
            return "no " + (PLAIN_IN_PLONK if self.covered("plonk", number) else KEY_NOT_VALID)
        return answer


sidecar: Sidecar
real_port: str
port: int


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def reply(self, body: bytes, content_type: str = "text/plain"):
        self.send_response(200); self.send_header("content-type", content_type); self.send_header("content-length", str(len(body))); self.end_headers(); self.wfile.write(body)

    def do_GET(self):
        self.reply(b"{}", "application/json")

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("content-length", 0)))
        function = self.headers.get("X-Daml-External-Function-Id")
        with open(os.environ["FAKE_LOG"], "a") as log:
            log.write(f"{port} {function} {self.headers.get('X-Daml-External-Mode')}\n")
        if function == "verify2":
            self.reply(sidecar.verify2(body.decode()).encode().hex().encode())
        elif function == "verify3":
            self.reply(sidecar.verify3(body.decode(), port).encode().hex().encode())
        else:
            request = urllib.request.Request(f"http://127.0.0.1:{real_port}/api/v1/external-call", body, {"X-Daml-External-Function-Id": function or ""})
            with urllib.request.urlopen(request, timeout=60) as r:
                self.reply(r.read())


def main(argv=None):
    global sidecar, real_port, port
    ap = argparse.ArgumentParser()
    ap.add_argument("port", type=int)
    ap.add_argument("real_port")
    ap.add_argument("--store-url")
    ap.add_argument("--archive-dir")
    ap.add_argument("--lines-dir")
    ap.add_argument("--key", action="append", default=[])
    args = ap.parse_args(argv)
    port, real_port = args.port, args.real_port
    sidecar = Sidecar([Key(k) for k in args.key], args.store_url, args.archive_dir, args.lines_dir)
    http.server.ThreadingHTTPServer(("127.0.0.1", port), Handler).serve_forever()


if __name__ == "__main__":
    main()
