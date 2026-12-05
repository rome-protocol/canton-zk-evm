"""The two prover pools (the kind of a block decides the pool) and the shadow job (a STARK proof of a committed PLONK block, made beside the chain).
Against the same fakes as the others: a stand-in prover with a plan per coordinator URL (fake-prove.sh), a stand-in `proof-facts`, a stand-in archive command,
and a stand-in for the scratch sidecar (FakeSidecar below: the put route and the `verify3` line)."""
import contextlib, hashlib, http.server, io, json, os, secrets, shutil, sys, threading, time, unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent))
import archive as ar
import builder as b
import provers as pv
import shadow as sh
import test_builder as tb
from fakes import HEAD_NUMBER, keccak256, rlp_decode, tx
from test_pipeline import A, B_, Depth, tag
from test_stark_blocks import FACTS, N, PUT, Stark

ALICE, BOB, CAROL = tb.ALICE, tb.BOB, tb.CAROL
SHADOW = "http://127.0.0.1:7003"
TOKEN = secrets.token_hex(8)   # made at run time


class FakeSidecar:
    """The scratch sidecar: `PUT /api/v1/proof/<sha>` with the bearer token stores a proof, and `POST /api/v1/external-call` with function `verify3` answers the
    hex of an `ok ...` line for the header it is given, found from the proof's hash. `mode`: "ok", "no" (refuses), "tamper" (a wrong block number) or "status500"."""

    def __init__(self, store: dict | None = None, accepts: str = TOKEN):
        self.store, self.accepts, self.mode = {} if store is None else store, accepts, "ok"
        self.puts, self.calls, self.other = [], [], []
        outer = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def handle_any(self):
                body = self.rfile.read(int(self.headers.get("content-length") or 0))
                status, text = outer.answer(self.command, self.path, self.headers, body)
                data = text.encode()
                self.send_response(status)
                self.send_header("content-length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)

            do_PUT = do_POST = do_GET = handle_any

            def log_message(self, *a):
                pass

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.url = f"http://127.0.0.1:{self.server.server_address[1]}"
        threading.Thread(target=self.server.serve_forever, kwargs={"poll_interval": 0.05}, daemon=True).start()

    def close(self):
        self.server.shutdown()
        self.server.server_close()

    def answer(self, method, path, headers, body):
        if method == "PUT" and path.startswith("/api/v1/proof/"):
            sha = path.rsplit("/", 1)[1]
            if headers.get("authorization") != f"Bearer {self.accepts}":
                return 401, "no"
            if hashlib.sha256(body).hexdigest() != sha:
                return 400, "hash"
            self.puts.append((path, sha))
            self.store[sha] = body
            return 201, ""
        if method == "POST" and path == "/api/v1/external-call" and headers.get("X-Daml-External-Function-Id") == "verify3":
            line = body.decode()
            self.calls.append(line)
            if self.mode == "status500":
                return 500, "broken"
            return 200, sh_hex(self.verify3(line))
        self.other.append((method, path))
        return 404, "not found"

    def verify3(self, line: str) -> str:
        if hashlib.sha256(line[64:].encode()).hexdigest() != line[:64]:
            return "no malformed"
        sha, rest = line[64:128], line[128:]
        n = int(rest[:10])
        header_hex, txs_hex = rest[10:10 + n], rest[10 + n:]
        proof = self.store.get(sha)
        if proof is None:
            return "no the proof is not available"
        if self.mode == "no":
            return "no the proof does not verify"
        header, txs = bytes.fromhex(header_hex), bytes.fromhex(txs_hex) if txs_hex else b"\xc0"
        tag_, block = proof.decode().split()[:2]
        if tag_ != "STARK" or block.removeprefix("0x") != keccak256(header).hex():
            return "no the header does not hash to the proven block hash"
        parent, number, gas_used, timestamp = rlp_decode(header)
        number = int.from_bytes(number, "big") + (1 if self.mode == "tamper" else 0)
        return " ".join(["ok", "11" * 32, "22" * 32, block.removeprefix("0x"), parent.hex(), str(number), "00" * 32, str(int.from_bytes(timestamp, "big")),
                         str(self.gas_limit), str(int.from_bytes(gas_used, "big")), str(len(rlp_decode(txs)))])

    gas_limit = 30_000_000


def sh_hex(text: str) -> str:
    return text.encode().hex()


class Rig(Depth, Stark):
    """A builder with a PLONK pool and a STARK pool (one coordinator each), the stand-in commands, and a scratch sidecar when asked."""
    kw: dict = {}

    def setUp(self):
        super().setUp()
        self.url_kinds = self.plan / "url-kinds.log"
        os.environ["FAKE_URL_KIND_LOG"] = str(self.url_kinds)
        self.addCleanup(os.environ.pop, "FAKE_URL_KIND_LOG", None)

    def pools(self, s, plonk=(A,), stark=(B_,), **k):
        s.cfg.pool = b.new_pool([pv.Prover(f"p{i}", u) for i, u in enumerate(plonk)], 60) if plonk else None
        s.cfg.stark_pool = b.new_pool([pv.Prover(f"s{i}", u) for i, u in enumerate(stark)], 60) if stark else None

    def jobs(self):
        """[(coordinator tag, kind)] of every prove job, in the order they started."""
        return [tuple(l.split()) for l in self.url_kinds.read_text().splitlines()] if self.url_kinds.exists() else []

    def commit_one(self, s, p, number, sender=ALICE):
        s.reth.pool[sender] = [tx(sender, 0)]
        self.drive(p, lambda: number in self.committed())


class PoolsAtAnyDepth:
    """The kind decides the pool, at depth 1 (the one-block producer) and at depth 2 (the pipeline)."""

    def test_block_n_minus_1_goes_to_the_plonk_pool_and_block_n_to_the_stark_pool(self):
        s = self.started(pool={}, from_block=N + 1)
        self.pools(s)
        p = self.producer(s, **self.kw)
        self.commit_one(s, p, N)
        self.commit_one(s, p, N + 1, BOB)
        self.assertEqual(self.jobs(), [(tag(A), "plonk"), (tag(B_), "stark")])   # a PLONK block never reaches the STARK pool, and the reverse
        first, second = [sub["commands"][0]["ExerciseCommand"]["choiceArgument"] for sub in s.ledger.submitted]
        self.assertEqual((len(first["proofHex"]), "proofSha256" in first), (2688, False))
        self.assertEqual((second["proofHex"], len(second["proofSha256"])), ("", 64))

    def test_a_stark_pool_that_is_down_holds_the_block_and_sends_nothing_to_the_plonk_pool(self):
        s = self.started(pool={}, from_block=N)
        self.pools(s)
        self.script(B_, "connect", "connect")
        p = self.producer(s, **self.kw)
        s.reth.pool[ALICE] = [tx(ALICE, 0)]
        with contextlib.redirect_stderr(io.StringIO()):
            self.drive(p, lambda: len(self.jobs()) >= 2)
        self.assertEqual(s.ledger.submitted, [])   # held: nothing was sent to Canton while the STARK coordinator could not be reached
        self.assertEqual({t for t, _ in self.jobs()}, {tag(B_)})   # and the PLONK coordinator was never asked for it, or for anything
        self.drive(p, lambda: N in self.committed())
        self.assertEqual(set(self.jobs()), {(tag(B_), "stark")})
        self.assertEqual(len(s.ledger.submitted), 1)
        self.assertEqual(s.advance_argument()["proofHex"], "")

    def test_a_stark_pool_with_no_ready_worker_holds_the_block_too(self):
        s = self.started(pool={}, from_block=N)
        self.pools(s)
        self.script(B_, "capacity", "capacity")
        s.cfg.stark_pool.no_worker_retry_max, s.cfg.stark_pool.cooldown_start = 0.05, 0.05
        p = self.producer(s, **self.kw)
        s.reth.pool[ALICE] = [tx(ALICE, 0)]
        with contextlib.redirect_stderr(io.StringIO()):
            self.drive(p, lambda: N in self.committed())
        self.assertEqual(set(self.jobs()), {(tag(B_), "stark")})
        self.assertGreaterEqual(len(self.jobs()), 3)   # asked again until the worker was ready

    def test_a_plonk_pool_that_is_down_never_sends_a_plonk_block_to_the_stark_pool(self):
        s = self.started(pool={}, from_block=N + 5)
        self.pools(s)
        self.script(A, "connect", "connect")
        p = self.producer(s, **self.kw)
        s.reth.pool[ALICE] = [tx(ALICE, 0)]
        with contextlib.redirect_stderr(io.StringIO()):
            self.drive(p, lambda: N in self.committed())
        self.assertEqual({k for _, k in self.jobs()}, {"plonk"})
        self.assertEqual({t for t, _ in self.jobs()}, {tag(A)})

    def test_the_journal_names_the_pool_only_with_two_pools(self):
        s = self.started(pool={}, from_block=N)
        self.pools(s)
        p = self.producer(s, **self.kw)
        self.commit_one(s, p, N)
        self.assertEqual({x["pool"] for e in ("proof_queued", "proof_started", "proof_ended") for x in self.lines(s, e)}, {"stark"})
        s2 = self.started(pool={}, from_block=N)
        s2.cfg.pool = s2.cfg.stark_pool = None
        p2 = self.producer(s2, **self.kw)
        self.commit_one(s2, p2, N)
        self.assertEqual([x for e in ("proof_queued", "proof_started", "proof_ended") for x in self.lines(s2, e) if "pool" in x], [])

    def idle_head_reads(self, s, p, steps=20):
        """How many times the ledger's head is read by `steps` steps with nothing in the pool and nothing in flight."""
        real = b.Ledger.head
        p.empty_every = 0   # no heartbeat block: nothing is cut, so nothing but the gate could read the head
        with mock.patch.object(b.Ledger, "head", autospec=True, side_effect=real) as spy:
            for _ in range(steps):
                p.step()
        return spy.call_count

    def test_an_idle_loop_with_two_pools_reads_the_head_no_more_often_than_with_one(self):
        for plonk, stark in (((A,), (B_,)), ((A, "http://127.0.0.1:7005"), (B_,)), ((A,), (B_, "http://127.0.0.1:7004")),
                             ((A, "http://127.0.0.1:7005"), (B_, "http://127.0.0.1:7004"))):
            with self.subTest(plonk=len(plonk), stark=len(stark)):
                one = self.started(pool={ALICE: []}, from_block=N + 1)
                one.cfg.pool = one.cfg.stark_pool = None
                reads_one = self.idle_head_reads(one, self.producer(one, **self.kw))
                two = self.started(pool={ALICE: []}, from_block=N + 1)
                self.pools(two, plonk=plonk, stark=stark)
                reads_two = self.idle_head_reads(two, self.producer(two, **self.kw))
                self.assertEqual(reads_one, 0)
                self.assertLessEqual(reads_two, 1 if len(plonk) + len(stark) > 2 else reads_one)   # one read at the start when a pool has two provers, kept after that; none otherwise

    def test_the_pool_of_the_next_block_is_read_again_after_a_block_commits(self):
        s = self.started(pool={}, from_block=N + 1)
        self.pools(s, plonk=(A, "http://127.0.0.1:7005"), stark=(B_,))
        p = self.producer(s, **self.kw)
        self.assertIs(p.next_pool(), s.cfg.pool)   # block N is PLONK
        self.commit_one(s, p, N)
        self.assertIs(p.next_pool(), s.cfg.stark_pool)   # block N + 1 is STARK: the kept answer is dropped by the commit
        self.assertIs(p.next_pool(), s.cfg.stark_pool)

    def test_the_status_lists_the_stark_provers_only_when_one_has_no_ready_worker_or_there_are_two(self):
        s = self.started(pool={}, from_block=N)
        self.pools(s, plonk=(A,), stark=(B_, "http://127.0.0.1:7004"))
        p = self.producer(s, **self.kw)
        p.write_status()
        self.assertEqual([x["name"] for x in self.status()["starkProvers"]], ["s0", "s1"])
        self.assertNotIn("provers", self.status())   # one PLONK prover has no health to report


class PoolsAtDepth1(PoolsAtAnyDepth, Rig):
    engine = b.Producer
    kw = {}


class PoolsAtDepth2(PoolsAtAnyDepth, Rig):
    engine = b.Pipeline
    kw = {"max_in_flight": 2}

    def test_block_n_is_cut_while_the_plonk_block_n_minus_1_is_on_the_only_plonk_prover(self):
        s = self.started(pool={}, from_block=N + 1)
        self.pools(s)
        self.script(A, "sleep 1")                   # block N - 1 stays on the PLONK prover while block N is cut
        p = self.producer(s, **self.kw)
        s.reth.pool[ALICE] = [tx(ALICE, 0)]
        self.drive(p, lambda: len(self.lines(s, "cut")) == 1)
        s.reth.pool[BOB] = [tx(BOB, 0)]
        self.assertEqual([e.state for e in p.flight], ["proving"])   # block N - 1 is on the only PLONK prover
        self.assertIsNone(p.cut_blocked())   # and the next block, a STARK block, may be cut: its own pool has a free prover
        self.drive(p, lambda: self.committed() == [N, N + 1])
        self.assertEqual([x["in_flight_at_cut"] for x in self.lines(s, "cut")], [0, 1])   # one PLONK and one STARK prover: two blocks at once
        self.assertEqual(sorted(self.jobs()), sorted([(tag(A), "plonk"), (tag(B_), "stark")]))
        self.assertEqual(self.numbers(s), [N, N + 1])

    def test_with_one_pool_a_second_block_still_waits_for_a_free_prover(self):
        s = self.started(pool={}, from_block=N + 10)
        s.cfg.pool = s.cfg.stark_pool = None
        self.script(A, "sleep 1")
        p = self.producer(s, **self.kw)
        s.reth.pool[ALICE] = [tx(ALICE, 0)]
        self.drive(p, lambda: len(self.lines(s, "cut")) == 1)
        s.reth.pool[BOB] = [tx(BOB, 0)]
        self.assertEqual(p.cut_blocked(), "no prover is free")


class ThePools(unittest.TestCase):
    def test_pool_for(self):
        c = mock.Mock(spec=b.Config)
        c.pool, c.stark_pool = "plonk-pool", "stark-pool"
        self.assertEqual((b.pool_for(c, "plonk"), b.pool_for(c, "stark")), ("plonk-pool", "stark-pool"))
        c.stark_pool = None
        self.assertEqual((b.pool_for(c, "plonk"), b.pool_for(c, "stark")), ("plonk-pool", "plonk-pool"))   # no STARK pool: one pool, as before

    def test_a_pool_spec_is_name_and_url_or_a_url(self):
        got = pv.parse_pool_specs(["gpu9=http://10.0.0.5:7000", "http://10.0.0.6:7000"], "stark")
        self.assertEqual([(p.name, p.url) for p in got], [("gpu9", "http://10.0.0.5:7000"), ("stark-2", "http://10.0.0.6:7000")])
        self.assertEqual(pv.parse_pool_specs([], "stark"), [])
        for bad in ("nonsense", "a=ftp://x", "=http://x", "a b=http://x"):
            with self.assertRaises(ValueError, msg=bad):
                pv.parse_pool_specs([bad], "stark")
        with self.assertRaises(ValueError):
            pv.parse_pool_specs(["a=http://x:1", "a=http://y:1"], "stark")

    def test_the_gate_counts_only_the_next_blocks_own_pool(self):
        from pipeline import why_not_cut
        proving = type("E", (), {"state": "proving"})()
        self.assertEqual(why_not_cut(2, [proving], 1), "no prover is free")
        self.assertIsNone(why_not_cut(2, [proving], 1, same_pool=[]))
        self.assertEqual(why_not_cut(2, [proving], 1, same_pool=[proving]), "no prover is free")


class TheSettings(unittest.TestCase):
    def error(self, *argv, command="run"):
        out = io.StringIO()
        with mock.patch.object(sys, "argv", ["builder.py", command, *argv]), contextlib.redirect_stdout(out), mock.patch.dict(os.environ, {}, clear=False):
            self.assertEqual(b.main(), 1)
        return json.loads(out.getvalue())["error"]

    def test_defaults_change_nothing(self):
        a = b.parser().parse_args(["run"])
        self.assertEqual((a.stark_prover, a.shadow_prover, a.shadow_every, a.shadow_sidecar_put_url, a.shadow_sidecar_verify_url), ([], None, None, "", ""))

    def test_the_settings_are_read(self):
        a = b.parser().parse_args(["run", "--stark-prover", "g=http://a:1", "--stark-prover", "http://b:2", "--shadow-prover", "http://c:3", "--shadow-every", "4",
                                   "--shadow-sidecar-put-url", "http://d:5", "--shadow-sidecar-verify-url", "http://e:6/api/v1/external-call"])
        self.assertEqual((a.stark_prover, a.shadow_prover, a.shadow_every, a.shadow_sidecar_put_url, a.shadow_sidecar_verify_url),
                         (["g=http://a:1", "http://b:2"], "http://c:3", 4, "http://d:5", "http://e:6/api/v1/external-call"))

    def test_the_environment_gives_the_same_settings(self):
        env = {"CZE_STARK_PROVERS": "http://a:1,http://b:2", "CZE_SHADOW_PROVER": "http://c:3", "CZE_SHADOW_EVERY": "7", "CZE_SHADOW_SIDECAR_PUT_URL": "http://d:5",
               "CZE_SHADOW_SIDECAR_VERIFY_URL": "http://e:6"}
        with mock.patch.dict(os.environ, env):
            a = b.parser().parse_args(["run"])
        self.assertEqual((a.stark_prover, a.shadow_prover, a.shadow_every, a.shadow_sidecar_put_url, a.shadow_sidecar_verify_url),
                         (["http://a:1", "http://b:2"], "http://c:3", 7, "http://d:5", "http://e:6"))

    def test_a_stark_prover_needs_the_archive_command(self):
        self.assertIn("--stark-prover needs --archive-put-cmd", self.error("--stark-prover", "http://a:1"))

    def test_shadow_settings_without_a_shadow_prover_are_refused(self):
        for argv in (["--shadow-every", "2"], ["--shadow-sidecar-put-url", "http://a:1"], ["--shadow-sidecar-verify-url", "http://a:1"]):
            self.assertIn("are for --shadow-prover", self.error(*argv))

    def test_a_shadow_prover_needs_everything_it_uses(self):
        full = {"--archive-put-cmd": PUT, "--shadow-sidecar-put-url": "http://127.0.0.1:1", "--shadow-sidecar-verify-url": "http://127.0.0.1:2", "--proof-push-token-file": "/x"}
        for missing in full:
            argv = ["--shadow-prover", "http://127.0.0.1:3", "--proof-check-cmd", FACTS + " --key a:b:1.4.0-stark"]
            for flag, value in full.items():
                if flag != missing:
                    argv += [flag, value]
            self.assertIn(f"--shadow-prover needs {missing}", self.error(*argv))

    def test_a_shadow_prover_is_for_run_and_every_is_at_least_one(self):
        self.assertIn("--shadow-prover is for run", self.error("--shadow-prover", "http://127.0.0.1:3", command="once"))
        self.assertIn("--shadow-every must be at least 1", self.error("--shadow-prover", "http://127.0.0.1:3", "--shadow-every", "0"))

    def test_the_sidecars_check_with_no_key_is_refused_for_a_shadow_too(self):
        self.assertIn("give it the keys", self.error("--shadow-prover", "http://127.0.0.1:3", "--archive-put-cmd", "x", "--shadow-sidecar-put-url", "http://127.0.0.1:1",
                                                      "--shadow-sidecar-verify-url", "http://127.0.0.1:2", "--proof-push-token-file", "/x"))

    def test_the_shadow_urls_are_checked_like_the_push_urls(self):
        base = ["--shadow-prover", "http://127.0.0.1:3", "--archive-put-cmd", PUT, "--proof-check-cmd", FACTS + " --key a:b:1.4.0-stark", "--proof-push-token-file", "/x"]
        self.assertIn("--shadow-sidecar-put-url must be an http or https URL", self.error(*base, "--shadow-sidecar-put-url", "http://u:p@h:1", "--shadow-sidecar-verify-url", "http://h:2"))
        self.assertIn("--shadow-sidecar-verify-url must be an http or https URL", self.error(*base, "--shadow-sidecar-put-url", "http://h:1", "--shadow-sidecar-verify-url", "ftp://h"))

    def test_the_most_blocks_in_flight_counts_both_pools(self):
        self.assertIn("is over 2", self.error("--max-in-flight", "3"))
        self.assertNotIn("is over", self.error("--max-in-flight", "3", "--stark-prover", "http://a:1"))   # one PLONK and one STARK prover: three


class TheLine(unittest.TestCase):
    def test_the_verify3_line_is_the_one_daml_writes(self):
        line = sh.verify3_line("ab" * 32, "c0ffee", "c0")
        body = "ab" * 32 + "0000000006" + "c0ffee" + "c0"
        self.assertEqual(line, hashlib.sha256(body.encode()).hexdigest() + body)
        self.assertEqual(len(line) % 2, 0)   # even, as every line is
        self.assertEqual(sh.verify3_line("ab" * 32, "c0", "")[64 + 64 + 10 + 2:], "")   # an empty block: no transactions text

    def test_unlike(self):
        expect = {"blockHash": "0x" + "aa" * 32, "parent": "0x" + "bb" * 32, "number": 7, "timestamp": 99, "gasLimit": 30, "gasUsed": 5, "txCount": 2, "stateRoot": None}
        facts = {"programVK": "11" * 32, "rootC": "22" * 32}
        ok = " ".join(["ok", "11" * 32, "22" * 32, "aa" * 32, "bb" * 32, "7", "00" * 32, "99", "30", "5", "2"])
        self.assertIsNone(sh.unlike(ok, expect, facts))
        self.assertIn("refused the proof: no the proof", sh.unlike("no the proof does not verify", expect, facts))
        self.assertIn("no answer", sh.unlike("", expect, facts))
        self.assertIn("has 3 fields", sh.unlike("ok a b c", expect, facts))
        for field, value in (("number", "8"), ("blockHash", "cc" * 32), ("parent", "cc" * 32), ("timestamp", "1"), ("gasUsed", "6"), ("gasLimit", "31"), ("txCount", "3"),
                             ("programVK", "33" * 32), ("rootC", "33" * 32)):
            parts = ok.split()
            parts[1 + sh.ANSWER_FIELDS.index(field)] = value
            self.assertIn(field, sh.unlike(" ".join(parts), expect, facts) or "", field)
        with_root = {**expect, "stateRoot": "0x" + "dd" * 32}
        self.assertIn("stateRoot", sh.unlike(ok, with_root, facts))   # compared when the block's is known

    def test_the_route_is_added_to_a_url_with_no_path(self):
        seen = []
        class H(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                seen.append((self.path, self.headers.get("X-Daml-External-Function-Id"), self.rfile.read(int(self.headers["content-length"]))))
                data = sh_hex("ok x").encode()
                self.send_response(200); self.send_header("content-length", str(len(data))); self.end_headers(); self.wfile.write(data)
            def log_message(self, *a):
                pass
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H)
        threading.Thread(target=server.serve_forever, kwargs={"poll_interval": 0.05}, daemon=True).start()
        self.addCleanup(server.shutdown)
        base = f"http://127.0.0.1:{server.server_address[1]}"
        self.assertEqual(sh.send_verify3(base, "LINE"), "ok x")
        self.assertEqual(sh.send_verify3(base + "/custom", "LINE2"), "ok x")
        self.assertEqual(seen, [("/api/v1/external-call", "verify3", b"LINE"), ("/custom", "verify3", b"LINE2")])


class Shadowed(Rig):
    """A PLONK chain with a shadow job on its own prover, beside the live pool."""
    engine = b.Producer

    def started(self, **k):
        s = super().started(pool={}, from_block=None, **k)
        self.store = {}
        self.put_side, self.verify_side = FakeSidecar(self.store), FakeSidecar(self.store)   # the two URLs of the scratch sidecar's two routes
        for side in (self.put_side, self.verify_side):
            self.addCleanup(side.close)
        self.token = Path(s.dir) / "push.token"
        self.token.write_text(TOKEN + "\n")
        self.confirmer = FakeSidecar(self.store)   # a confirmer's sidecar, which a block's own STARK proof is pushed to (--proof-push-url) and a shadow proof never is
        self.addCleanup(self.confirmer.close)
        s.cfg.proof_push_urls, s.cfg.proof_push_token_file = (self.confirmer.url,), str(self.token)
        s.cfg.archive = ar.Archive(PUT, s.cfg.proof_push_urls, s.cfg.proof_push_token_file, retry_start=0.01)
        return s

    def assertConfirmerUntouched(self):
        self.assertEqual((self.confirmer.puts, self.confirmer.calls, self.confirmer.other), ([], [], []))

    def shadow(self, s, every=1, stark_from=None, **k):
        s.cfg.shadow = sh.Shadow(pv.Prover("shadow", SHADOW), every, s.cfg.prove_cmd, lambda h: b.stark_proof_check(s.cfg, h), s.cfg.archive, self.put_side.url,
                                 self.verify_side.url, str(self.token), s.cfg.work_dir, 60, stark_from=stark_from, **k)
        self.addCleanup(self.wait_idle, s)
        return s.cfg.shadow

    def wait_idle(self, s, limit=30):
        end = time.monotonic() + limit
        while s.cfg.shadow.status()["running"] and time.monotonic() < end:
            time.sleep(0.02)

    def settle(self, s, p, results=1, limit=30):
        """Waits for `results` shadow lines, then lets the producer write them to the journal."""
        end = time.monotonic() + limit
        sd = s.cfg.shadow
        while time.monotonic() < end and (sd.status()["running"] or sum(sd.counts.values()) < results):
            time.sleep(0.02)
        p.step()
        return [x for x in self.lines_in_order(s) if x["event"].startswith("shadow_")]

    def commit(self, s, p, i, sender=ALICE):
        s.reth.pool[sender] = [tx(sender, i)]
        p.step()
        self.assertEqual(self.committed()[-1], N + i)

    def shadow_objects(self):
        return [o for o in self.objects() if o.startswith("shadow/")]


class TheShadowJob(Shadowed):
    def test_a_committed_plonk_block_is_proven_checked_put_pushed_and_verified_and_sends_no_advance(self):
        s = self.started()
        self.shadow(s)
        p = self.producer(s)
        self.commit(s, p, 0)
        (line,) = self.settle(s, p)
        self.assertEqual((line["event"], line["number"]), ("shadow_ok", N))
        self.assertEqual(line["block_hash"], self.reports[0]["blockHash"])
        self.assertIsInstance(line["seconds"], float)
        self.assertEqual(len(s.ledger.submitted), 1)   # the block's own Advance, and none for the shadow
        self.assertEqual(len(s.advance_argument()["proofHex"]), 2688)
        self.assertNotIn("proofSha256", s.advance_argument())
        sha = line["sha256"]
        self.assertEqual(self.shadow_objects(), [f"shadow/{sha[:2]}/{sha}"])   # the proof is put with class shadow, and the leaf and block objects are not
        self.assertEqual([o for o in self.objects() if not o.startswith("shadow/")], [])
        self.assertEqual(self.put_side.puts, [(f"/api/v1/proof/{sha}", sha)])
        (verify,) = self.verify_side.calls
        self.assertEqual(self.put_side.calls, [])
        self.assertEqual(self.verify_side.puts, [])
        self.assertEqual(verify[:64], hashlib.sha256(verify[64:].encode()).hexdigest())
        self.assertEqual(verify[64:128], sha)
        self.assertIn(s.ledger.submitted[0]["commands"][0]["ExerciseCommand"]["choiceArgument"]["headerHex"], verify)   # the line carries the block's own header
        self.assertEqual(self.jobs(), [("none", "plonk"), (tag(SHADOW), "stark")])   # the shadow job asks for the STARK kind of the same block, on its own coordinator
        self.assertEqual(self.put_side.other + self.verify_side.other, [])
        self.assertConfirmerUntouched()   # a shadow proof is never pushed to a confirmer, where no checkpoint would ever evict it
        self.assertEqual([p_.name for p_ in Path(s.cfg.work_dir).glob("shadow-*")], [])   # the job's folder is gone

    def test_the_rigs_confirmer_url_is_the_one_a_blocks_own_stark_proof_is_pushed_to(self):
        s = self.started()
        s.cfg.stark_from = N   # no shadow: the block itself is a STARK block
        p = self.producer(s)
        self.commit(s, p, 0)
        self.assertEqual(len(self.confirmer.puts), 1)

    def test_a_shadow_proof_of_the_same_input_is_the_blocks_proof(self):
        s = self.started()
        self.shadow(s)
        p = self.producer(s)
        self.commit(s, p, 0)
        self.settle(s, p)
        (sha, proof), = self.store.items()
        self.assertTrue(proof.decode().startswith("STARK " + self.reports[0]["blockHash"]))

    def test_every_kth_committed_plonk_block_is_shadowed(self):
        s = self.started()
        self.shadow(s, every=2)
        p = self.producer(s)
        for i in range(4):
            self.commit(s, p, i, (ALICE, BOB, CAROL, ALICE)[i])
            self.wait_idle(s)
        lines = self.settle(s, p, results=2)
        self.assertEqual([(x["event"], x["number"]) for x in lines], [("shadow_ok", N + 1), ("shadow_ok", N + 3)])

    def test_a_job_is_dropped_when_the_shadow_prover_is_busy_and_never_delays_a_block(self):
        s = self.started()
        self.shadow(s)
        self.script(SHADOW, "sleep 2")
        p = self.producer(s)
        self.commit(s, p, 0)                       # the shadow job of block N is on its prover for two seconds
        self.assertTrue(s.cfg.shadow.status()["running"])
        began = time.monotonic()
        self.commit(s, p, 1, BOB)                  # block N + 1 commits at once and its shadow job is dropped
        self.assertLess(time.monotonic() - began, 1.5)
        self.assertTrue(s.cfg.shadow.status()["running"])
        lines = self.settle(s, p, results=2)
        self.assertEqual(sorted((x["event"], x["number"]) for x in lines), [("shadow_dropped", N + 1), ("shadow_ok", N)])
        self.assertEqual(self.numbers(s), [N, N + 1])
        self.assertEqual([k for _, k in self.jobs()].count("stark"), 1)   # no second job ever reached the prover
        self.assertEqual(len(self.verify_side.calls), 1)

    def test_a_coordinator_that_refuses_at_once_drops_the_job_and_never_waits_for_a_worker(self):
        s = self.started()
        self.shadow(s)
        self.script(SHADOW, "busy", "capacity")
        p = self.producer(s)
        self.commit(s, p, 0)
        self.settle(s, p)
        self.commit(s, p, 1, BOB)
        lines = self.settle(s, p, results=2)
        self.assertEqual([(x["event"], x["number"]) for x in lines], [("shadow_dropped", N), ("shadow_dropped", N + 1)])
        self.assertEqual(self.shadow_objects(), [])
        self.assertEqual(self.numbers(s), [N, N + 1])

    def test_a_shadow_proof_of_another_block_is_a_failure_and_goes_nowhere(self):
        s = self.started()
        self.shadow(s)
        self.script(SHADOW, "wrong")
        p = self.producer(s)
        self.commit(s, p, 0)
        (line,) = self.settle(s, p)
        self.assertEqual(line["event"], "shadow_fail")
        self.assertIn("not this block's", line["reason"])
        self.assertEqual(line["outcome"], "wrong_block")
        self.assertIsInstance(line["seconds"], float)
        self.assertEqual((self.shadow_objects(), self.put_side.puts, self.verify_side.calls), ([], [], []))   # not archived, pushed or verified
        self.assertConfirmerUntouched()
        self.assertEqual(len(s.ledger.submitted), 1)

    def test_a_proof_the_check_refuses_is_a_failure(self):
        s = self.started()
        self.shadow(s)
        os.environ["FAKE_PROOF_FACTS"] = "no"
        p = self.producer(s)
        self.commit(s, p, 0)
        (line,) = self.settle(s, p)
        self.assertEqual(line["event"], "shadow_fail")
        self.assertIn("the proof check refused the proof", line["reason"])
        self.assertEqual(self.shadow_objects(), [])

    def test_the_sidecar_saying_no_is_a_failure(self):
        s = self.started()
        self.shadow(s)
        self.verify_side.mode = "no"
        p = self.producer(s)
        self.commit(s, p, 0)
        (line,) = self.settle(s, p)
        self.assertEqual(line["event"], "shadow_fail")
        self.assertIn("the scratch sidecar refused the proof: no the proof does not verify", line["reason"])
        self.assertEqual(len(self.put_side.puts), 1)   # the proof reached the scratch sidecar before it said no, and still no confirmer saw it
        self.assertConfirmerUntouched()

    def test_an_answer_with_a_field_unlike_the_committed_blocks_is_a_failure(self):
        s = self.started()
        self.shadow(s)
        self.verify_side.mode = "tamper"
        p = self.producer(s)
        self.commit(s, p, 0)
        (line,) = self.settle(s, p)
        self.assertEqual(line["event"], "shadow_fail")
        self.assertIn(f"number is {N + 1}, not the block's {N}", line["reason"])

    def test_a_sidecar_error_or_a_refused_push_is_a_failure(self):
        s = self.started()
        self.shadow(s)
        self.verify_side.mode = "status500"
        p = self.producer(s)
        self.commit(s, p, 0)
        (line,) = self.settle(s, p)
        self.assertEqual(line["event"], "shadow_fail")
        self.assertIn("answered 500", line["reason"])
        self.put_side.accepts = secrets.token_hex(8)   # another bearer than the builder's
        self.commit(s, p, 1, BOB)
        lines = self.settle(s, p, results=2)
        self.assertEqual(lines[-1]["event"], "shadow_fail")
        self.assertIn("did not take the proof", lines[-1]["reason"])
        self.assertEqual(self.numbers(s), [N, N + 1])

    def test_a_put_that_keeps_failing_is_a_failure_after_three_tries(self):
        s = self.started()
        self.shadow(s)
        fails = Path(s.dir) / "fails"
        fails.write_text("1000000")
        os.environ["FAKE_ARCHIVE_FAILS"] = str(fails)
        p = self.producer(s)
        with contextlib.redirect_stderr(io.StringIO()):
            self.commit(s, p, 0)
            (line,) = self.settle(s, p)
        self.assertEqual(line["event"], "shadow_fail")
        self.assertIn("the shadow put failed 3 times", line["reason"])
        self.assertEqual(sum(l.startswith("archive-put shadow") for l in s.log.read_text().splitlines()), 3)
        self.assertEqual((self.put_side.puts, self.verify_side.calls), ([], []))

    def test_no_job_starts_once_stark_from_is_set(self):
        s = self.started()
        self.shadow(s, stark_from=N + 50)
        s.cfg.stark_from = N + 50
        p = self.producer(s)
        self.commit(s, p, 0)
        self.commit(s, p, 1, BOB)
        p.step()
        self.assertEqual(s.cfg.shadow.status(), {"every": 1, "running": False, "ok": 0, "failed": 0, "dropped": 0})
        self.assertEqual([k for _, k in self.jobs()], ["plonk", "plonk"])
        self.assertEqual((self.put_side.puts, self.verify_side.calls, self.shadow_objects()), ([], [], []))
        self.assertEqual([x for x in self.lines_in_order(s) if x["event"].startswith("shadow_")], [])

    def test_a_stark_block_is_not_shadowed(self):
        s = self.started()
        s.cfg.stark_from = N
        self.shadow(s)
        p = self.producer(s)
        self.commit(s, p, 0)
        p.step()
        self.assertEqual(s.cfg.shadow.status()["ok"] + s.cfg.shadow.status()["failed"] + s.cfg.shadow.status()["dropped"], 0)
        self.assertEqual([k for _, k in self.jobs()], ["stark"])   # only the block's own proof

    def test_the_shadow_runs_beside_the_two_pools_and_touches_neither(self):
        s = self.started()
        self.pools(s)
        s.cfg.stark_from = N + 1
        self.shadow(s)
        p = self.producer(s)
        self.commit(s, p, 0)                       # block N: PLONK on the PLONK pool, then shadowed on its own prover
        self.wait_idle(s)
        self.commit(s, p, 1, BOB)                  # block N + 1: STARK on the STARK pool (the shadow's stark_from is not set here: a STARK block is not shadowed)
        self.settle(s, p)
        self.assertEqual(self.jobs(), [(tag(A), "plonk"), (tag(SHADOW), "stark"), (tag(B_), "stark")])

    def test_the_status_and_the_start_line_say_what_the_shadow_is(self):
        s = self.started()
        self.shadow(s, every=3)
        p = self.producer(s)
        p.write_status()
        self.assertEqual(self.status()["shadow"], {"every": 3, "running": False, "ok": 0, "failed": 0, "dropped": 0})
        self.assertEqual(p.settings["shadow"], {"prover": "shadow", "every": 3, "active": True})
        self.assertNotIn("127.0.0.1", json.dumps(p.settings))   # a name and counts, never an address

    def test_a_run_with_no_shadow_has_none_of_its_lines(self):
        s = self.started()
        p = self.producer(s)
        self.commit(s, p, 0)
        p.write_status()
        self.assertNotIn("shadow", self.status())
        self.assertNotIn("shadow", p.settings)
        self.assertEqual(self.jobs(), [("none", "plonk")])

    def test_a_leftover_folder_of_a_crash_is_removed_at_start(self):
        s = self.started()
        old = Path(s.cfg.work_dir) / "shadow-7-1-1"
        old.mkdir(parents=True)
        (old / "input.bin").write_text("x")
        self.shadow(s)
        self.assertFalse(old.exists())

    def test_the_input_is_kept_for_the_job_even_when_the_attempt_folder_goes(self):
        s = self.started()
        sd = self.shadow(s)
        self.script(SHADOW, "sleep 1")
        p = self.producer(s)
        self.commit(s, p, 0)
        for d in Path(s.cfg.work_dir).glob("block-*/attempt-*"):
            shutil.rmtree(d)                       # what the next builds' pruning does
        (line,) = self.settle(s, p)
        self.assertEqual(line["event"], "shadow_ok")


if __name__ == "__main__":
    unittest.main()
