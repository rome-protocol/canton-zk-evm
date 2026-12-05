"""STARK blocks: the kind rule, the proof check, the archive put and the push before `Advance`, the argument of a STARK block, and `--pause-at`.
Against the same fakes as the others, with a stand-in prover that writes `proof.stark` (fake-prove.sh), a stand-in `proof-facts` (fake-proof-facts.sh) and
a stand-in archive command that refuses to overwrite (fake-archive-put.sh)."""
import contextlib, hashlib, http.server, io, json, os, re, sys, tempfile, threading, time, unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent))
import archive as ar
import builder as b
import provers as pv
import test_builder as tb
from test_pipeline import A, Depth
from test_producer import Loop
from fakes import HEAD_NUMBER, tx

ALICE, BOB = tb.ALICE, tb.BOB
PUT, FACTS = str(HERE / "fake-archive-put.sh"), str(HERE / "fake-proof-facts.sh")
N = HEAD_NUMBER + 1   # the first block the fakes make


class Stark(Loop):
    """A builder whose chain is set to STARK blocks from `from_block` with the stand-in commands."""

    def started(self, pool=None, from_block=N, retry=0.01, **k):
        s = self.setup(pool or {ALICE: [tx(ALICE, 0)]}, **k)
        self.archive_dir, self.kinds = Path(s.dir) / "archive", Path(s.dir) / "kinds.log"
        for key, value in {"FAKE_ARCHIVE_DIR": str(self.archive_dir), "FAKE_KIND_LOG": str(self.kinds)}.items():
            os.environ[key] = value
            self.addCleanup(os.environ.pop, key, None)
        for key in ("FAKE_PROVER_WRONG_BLOCK", "FAKE_PROVER_BAD_HASH", "FAKE_PROOF_FACTS", "FAKE_ARCHIVE_FAILS"):
            os.environ.pop(key, None)
            self.addCleanup(os.environ.pop, key, None)
        s.cfg.stark_from, s.cfg.archive_put_cmd, s.cfg.proof_check_cmd = from_block, PUT, FACTS
        s.cfg.archive = ar.Archive(PUT, retry_start=retry, retry_max=retry * 2)
        return s

    def log(self, s):
        return [l.split() for l in s.log.read_text().splitlines()]

    def kinds_asked(self):
        return self.kinds.read_text().split() if self.kinds.exists() else []

    def objects(self):
        return sorted(str(p.relative_to(self.archive_dir)) for p in self.archive_dir.rglob("*") if p.is_file()) if self.archive_dir.exists() else []


class TheKindRule(unittest.TestCase):
    def cfg(self, stark_from=None):
        c = mock.Mock(spec=b.Config)
        c.stark_from = stark_from
        return c

    def test_plonk_until_the_switch_block_and_stark_from_it(self):
        c = self.cfg(100)
        self.assertEqual([b.proof_kind(c, {}, n) for n in (98, 99, 100, 101)], ["plonk", "plonk", "stark", "stark"])

    def test_plonk_when_nothing_says_otherwise(self):
        self.assertEqual(b.proof_kind(self.cfg(), {"headNumber": "5"}, 6), "plonk")
        self.assertEqual(b.proof_kind(self.cfg(), {"hashChain": None}, 6), "plonk")   # a 0.9.0 record before the switch

    def test_a_record_with_a_hash_chain_is_stark_whatever_the_setting_says(self):
        self.assertEqual(b.proof_kind(self.cfg(), {"hashChain": "ab" * 32}, 6), "stark")
        self.assertEqual(b.proof_kind(self.cfg(500), {"hashChain": "ab" * 32}, 6), "stark")


class AtTheBoundary(Stark):
    def test_block_n_minus_1_is_plonk_and_block_n_is_stark(self):
        s = self.started(from_block=N + 1)
        self.build(s)                               # block N - 1: PLONK
        s.reth.pool[ALICE] = [tx(ALICE, 1)]
        self.build(s)                               # block N: STARK
        first, second = [sub["commands"][0]["ExerciseCommand"]["choiceArgument"] for sub in s.ledger.submitted]
        self.assertNotIn("proofSha256", first)
        self.assertEqual(len(first["proofHex"]), 2688)
        self.assertEqual(second["proofHex"], "")
        self.assertRegex(second["proofSha256"], r"^[0-9a-f]{64}$")
        self.assertEqual(self.kinds_asked(), ["plonk", "stark"])   # the prove command's environment carries the kind of each job

    def test_nothing_is_archived_or_checked_for_a_plonk_block(self):
        s = self.started(from_block=N + 5)
        self.build(s)
        self.assertEqual(self.objects(), [])
        self.assertEqual([l[0] for l in self.log(s)], ["make-input", "prove"])   # no proof-facts, no archive put
        self.assertEqual(sorted(s.advance_argument()), ["gatewayAccountNodes", "gatewayStorageNodes", "headerHex", "legs", "proofHex", "txsHex"])

    def test_a_chain_record_with_a_hash_chain_gets_stark_with_no_setting(self):
        s = self.started(from_block=None)
        s.ledger.chain_extra = {"hashChain": "cd" * 32}
        self.build(s)
        self.assertEqual(self.kinds_asked(), ["stark"])
        self.assertEqual(s.advance_argument()["proofHex"], "")


class TheArchiveBeforeAdvance(Stark):
    def test_the_proof_and_its_manifest_are_stored_before_the_advance(self):
        s = self.started()
        result = self.build(s)
        arg = s.advance_argument()
        sha = arg["proofSha256"]
        self.assertEqual(result["proofSha256"], sha)
        block = result["blockHash"].removeprefix("0x")
        self.assertEqual(self.objects(), [f"blocks/770101/{N}-{block}.json", f"leaf/{sha[:2]}/{sha}"])
        stored = (self.archive_dir / "leaf" / sha[:2] / sha).read_bytes()
        self.assertEqual(hashlib.sha256(stored).hexdigest(), sha)   # the hash is of the bytes as the prover returned them
        manifest = json.loads((self.archive_dir / "blocks" / "770101" / f"{N}-{block}.json").read_text())
        self.assertEqual(manifest, {"proofSha256": sha, "kind": "leaf", "programVK": "11" * 32, "rootC": "22" * 32, "bytes": len(stored)})
        # the order: the proof is checked, put, its manifest put, and the Advance came after (it is the only submit, and the log has all four first)
        self.assertEqual([l[0] for l in self.log(s)], ["make-input", "prove", "proof-facts", "archive-put", "archive-put"])
        self.assertEqual([l[1] for l in self.log(s) if l[0] == "archive-put"], ["leaf", "block"])
        self.assertEqual(len(s.ledger.submitted), 1)

    def test_a_put_that_fails_twice_is_tried_again_and_the_advance_waits_for_it(self):
        s = self.started()
        fails = Path(s.dir) / "fails"
        fails.write_text("2")
        os.environ["FAKE_ARCHIVE_FAILS"] = str(fails)
        seen = []
        real = s.ledger.__class__.advance
        s.ledger.__class__.advance = lambda self_, *a, **k: seen.append(len([l for l in s.log.read_text().splitlines() if l.startswith("archive-put")])) or real(self_, *a, **k)
        self.addCleanup(setattr, s.ledger.__class__, "advance", real)
        with contextlib.redirect_stderr(io.StringIO()) as err:
            self.build(s)
        puts = [l for l in self.log(s) if l[0] == "archive-put"]
        self.assertEqual([l[1] for l in puts], ["leaf", "leaf", "leaf", "block"])   # two failures, then both objects
        self.assertEqual(len(s.ledger.submitted), 1)
        self.assertEqual(seen, [4])   # when the Advance was committed, all four calls had been made
        self.assertIn("archive put: leaf", err.getvalue())

    def test_a_put_that_never_works_never_sends_the_advance_and_a_stop_ends_the_wait(self):
        s = self.started()
        fails = Path(s.dir) / "fails"
        fails.write_text("1000000")
        os.environ["FAKE_ARCHIVE_FAILS"] = str(fails)
        s.cfg.stop = threading.Event()
        out = []
        def go():
            try:
                with contextlib.redirect_stderr(io.StringIO()):
                    b.build_block(s.cfg)
            except Exception as e:
                out.append(e)
        t = threading.Thread(target=go, daemon=True)
        t.start()
        self.addCleanup(t.join, 30)
        self.addCleanup(s.cfg.stop.set)   # runs first: a test that fails below must not leave the job retrying into the next test's log
        end = time.monotonic() + 30
        while time.monotonic() < end and (not s.log.exists() or sum(l.startswith("archive-put") for l in s.log.read_text().splitlines()) < 10):
            time.sleep(0.02)
        self.assertGreaterEqual(sum(l.startswith("archive-put") for l in s.log.read_text().splitlines()), 10)
        self.assertEqual(s.ledger.submitted, [])   # after ten failed puts, still no Advance
        s.cfg.stop.set()
        t.join(30)
        self.assertFalse(t.is_alive())
        self.assertIsInstance(out[0], b.ProvingError)
        self.assertEqual(s.ledger.submitted, [])
        self.assertEqual(self.objects(), [])

    def test_the_archive_refuses_to_overwrite_so_a_proof_again_gets_its_own_manifest_name(self):
        a = ar.Archive(PUT)
        h = "0x" + "ab" * 32
        self.assertEqual(a.manifest_name(1, 7, h, "11" * 32), "7-" + "ab" * 32 + ".json")
        self.assertEqual(a.manifest_name(1, 7, h, "11" * 32), "7-" + "ab" * 32 + ".json")   # the same proof again: the same object
        self.assertEqual(a.manifest_name(1, 7, h, "22" * 32), "7-" + "ab" * 32 + "-r1.json")
        self.assertEqual(a.manifest_name(1, 7, h, "33" * 32), "7-" + "ab" * 32 + "-r2.json")
        self.assertEqual(a.manifest_name(1, 8, h, "44" * 32), "8-" + "ab" * 32 + ".json")

    def test_a_stark_block_with_no_archive_command_is_never_made(self):
        s = self.started()
        s.cfg.archive_put_cmd, s.cfg.archive = "", None
        with self.assertRaises(b.ProvingError) as e:
            b.build_block(s.cfg)
        self.assertIn("--archive-put-cmd", str(e.exception))
        self.assertEqual(s.ledger.submitted, [])
        self.assertNotIn("prove", [l[0] for l in self.log(s)] if s.log.exists() else [])


class TheProofCheck(Stark):
    def refused(self, s, text):
        with self.assertRaises(b.ProvingError) as e:
            b.build_block(s.cfg)
        self.assertIn(text, str(e.exception))
        self.assertEqual(s.ledger.submitted, [])
        self.assertEqual(self.objects(), [])   # a proof that did not pass is not archived

    def test_a_proof_of_another_block_is_refused_as_wrong_block(self):
        s = self.started()
        os.environ["FAKE_PROVER_WRONG_BLOCK"] = "1"
        self.refused(s, "not this block's")

    def test_a_proof_the_check_refuses_is_a_failure(self):
        s = self.started()
        os.environ["FAKE_PROOF_FACTS"] = "no"
        self.refused(s, "the proof check refused the proof: no the proof does not verify")

    def test_a_check_that_crashes_is_a_failure_not_a_pass(self):
        s = self.started()
        os.environ["FAKE_PROOF_FACTS"] = "broken"
        self.refused(s, "the proof check failed (exit 3)")

    def test_an_ok_answer_with_a_non_zero_exit_is_a_failure_not_a_pass(self):
        s = self.started()
        os.environ["FAKE_PROOF_FACTS"] = "okbadexit"
        self.refused(s, "the proof check failed (exit 4)")

    def test_a_check_command_that_is_missing_is_a_failure(self):
        s = self.started()
        s.cfg.proof_check_cmd = "/nonexistent/proof-facts"
        self.refused(s, "the proof check could not run")

    def test_a_proof_hash_file_that_is_not_the_proofs_hash_is_a_failure(self):
        s = self.started()
        os.environ["FAKE_PROVER_BAD_HASH"] = "1"
        self.refused(s, "proof.sha256 is not the SHA-256 of proof.stark")

    def test_the_wrong_block_outcome_is_in_the_journal(self):
        s = self.started()
        os.environ["FAKE_PROVER_WRONG_BLOCK"] = "1"
        p = self.producer(s)
        p.step()
        folder = Path(s.cfg.work_dir) / "journal"
        found = [json.loads(x) for f in sorted(folder.glob("*.jsonl")) for x in f.read_text().splitlines()]
        self.assertEqual([x["outcome"] for x in found if x["event"] == "proof_ended"], ["wrong_block"])
        self.assertEqual(s.ledger.submitted, [])


class ReadStark(unittest.TestCase):
    def folder(self, data=b"proof", said=None):
        d = Path(tempfile.mkdtemp())
        self.addCleanup(lambda: __import__("shutil").rmtree(d, ignore_errors=True))
        if data is not None:
            (d / "proof.stark").write_bytes(data)
        if said is not False:
            (d / "proof.sha256").write_text((said or hashlib.sha256(data or b"").hexdigest()) + "\n")
        return d

    def test_the_hash_is_the_files(self):
        got = pv.read_stark(self.folder(b"abc"))
        self.assertEqual((got.sha256, got.size), (hashlib.sha256(b"abc").hexdigest(), 3))

    def test_missing_empty_too_big_or_unhashed_files_are_refused(self):
        for d, text in ((self.folder(None, said=False), "no proof.stark"), (self.folder(b""), "0 bytes"), (self.folder(b"x" * (pv.STARK_MAX_BYTES + 1)), "bytes"),
                        (self.folder(b"abc", said=False), "no proof.sha256"), (self.folder(b"abc", said="0" * 64), "not the SHA-256"),
                        (self.folder(b"abc", said="AB" * 32), "not the SHA-256")):
            with self.assertRaises(pv.JobError, msg=text) as e:
                pv.read_stark(d)
            self.assertIn(text, str(e.exception))

    def test_the_cap_itself_is_allowed(self):
        self.assertEqual(pv.read_stark(self.folder(b"x" * pv.STARK_MAX_BYTES)).size, pv.STARK_MAX_BYTES)


class Recording(http.server.BaseHTTPRequestHandler):
    def do_PUT(self):
        body = self.rfile.read(int(self.headers["content-length"]))
        self.server.puts.append((self.path, self.headers.get("authorization"), body))
        self.send_response(self.server.answer)
        self.end_headers()

    def log_message(self, *a):
        pass


def listener(answer=201):
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Recording)
    server.puts, server.answer = [], answer
    threading.Thread(target=server.serve_forever, kwargs={"poll_interval": 0.05}, daemon=True).start()
    return server, f"http://127.0.0.1:{server.server_address[1]}"


class ThePush(Stark):
    def token_file(self, s):
        f = Path(s.dir) / "push.token"
        f.write_text("sekret\n")
        return str(f)

    def test_the_proof_is_pushed_to_each_url_with_the_token_before_the_advance(self):
        s = self.started()
        one, url1 = listener(201)
        two, url2 = listener(200)   # already held
        for sv in (one, two):
            self.addCleanup(sv.shutdown)
        s.cfg.proof_push_urls, s.cfg.proof_push_token_file = (url1, url2 + "/"), self.token_file(s)
        s.cfg.archive = ar.Archive(PUT, s.cfg.proof_push_urls, s.cfg.proof_push_token_file, retry_start=0.01)
        self.build(s)
        sha = s.advance_argument()["proofSha256"]
        for sv in (one, two):
            (path, auth, body), = sv.puts
            self.assertEqual((path, auth), (f"/api/v1/proof/{sha}", "Bearer sekret"))
            self.assertEqual(hashlib.sha256(body).hexdigest(), sha)

    def test_a_push_that_fails_is_no_error_and_is_counted(self):
        s = self.started()
        down, dead = listener(500)
        self.addCleanup(down.shutdown)
        s.cfg.proof_push_urls, s.cfg.proof_push_token_file = (dead, "http://127.0.0.1:9"), self.token_file(s)   # a 500 and a refused connection
        s.cfg.archive = ar.Archive(PUT, s.cfg.proof_push_urls, s.cfg.proof_push_token_file, retry_start=0.01)
        p = self.producer(s)
        with contextlib.redirect_stderr(io.StringIO()):
            p.step()
        self.assertTrue(self.reports[-1]["committed"])
        folder = Path(s.cfg.work_dir) / "journal"
        found = [json.loads(x) for f in sorted(folder.glob("*.jsonl")) for x in f.read_text().splitlines()]
        (put,), (pushed,) = [x for x in found if x["event"] == "archive_put"], [x for x in found if x["event"] == "proof_pushed"]
        self.assertEqual((pushed["pushed"], pushed["failed"]), (0, 2))
        self.assertIsInstance(pushed["seconds"], float)
        self.assertEqual((put["sha256"], put["tries"]), (s.advance_argument()["proofSha256"], 2))
        self.assertIsInstance(put["seconds"], float)
        self.assertNotIn("127.0.0.1", json.dumps(found))   # no address of a sidecar is written to the journal

    def test_a_plonk_block_is_not_pushed_when_push_urls_are_set(self):
        s = self.started(from_block=N + 5)
        sv, url = listener(201)
        self.addCleanup(sv.shutdown)
        s.cfg.proof_push_urls, s.cfg.proof_push_token_file = (url,), self.token_file(s)
        s.cfg.archive = ar.Archive(PUT, s.cfg.proof_push_urls, s.cfg.proof_push_token_file, retry_start=0.01)
        self.build(s)
        self.assertEqual(sv.puts, [])
        self.assertIn("proofHex", s.advance_argument())
        self.assertNotIn("proofSha256", s.advance_argument())
        folder = Path(s.cfg.work_dir) / "journal"
        found = [json.loads(x) for f in sorted(folder.glob("*.jsonl")) for x in f.read_text().splitlines()]
        self.assertEqual([x for x in found if x["event"] in ("archive_put", "proof_pushed")], [])

    def test_no_push_line_with_no_url(self):
        s = self.started()
        p = self.producer(s)
        p.step()
        folder = Path(s.cfg.work_dir) / "journal"
        found = [json.loads(x) for f in sorted(folder.glob("*.jsonl")) for x in f.read_text().splitlines()]
        self.assertEqual(len([x for x in found if x["event"] == "archive_put"]), 1)
        self.assertEqual([x for x in found if x["event"] == "proof_pushed"], [])

    def test_publish_pushes_while_it_puts_and_returns_after_both(self):
        order, gate = [], threading.Event()
        def push(url, token, sha, data, timeout):
            order.append("push start")
            gate.wait(5)
            order.append("push end")
            return True
        def run(cmd, args, env=None, timeout=None):
            order.append(f"put {args[1]}")
            if args[1] == "leaf":
                gate.set()
                time.sleep(0.05)
        d = Path(tempfile.mkdtemp())
        self.addCleanup(lambda: __import__("shutil").rmtree(d, ignore_errors=True))
        (d / "p").write_bytes(b"proof")
        stark = pv.Stark(d / "p", hashlib.sha256(b"proof").hexdigest(), 5, {"programVK": "aa", "rootC": "bb"})
        a = ar.Archive("put-it", ("http://x",), "tok", run=run, push=push)
        facts = a.publish(1, 3, "0x" + "ab" * 32, d, stark, lambda: None)
        self.assertIn("push end", order)           # joined before it returned
        self.assertLess(order.index("put leaf"), order.index("put block"))
        self.assertEqual(facts["push"]["pushed"], 1)

    def test_a_push_url_with_credentials_or_no_token_file_is_refused_at_start(self):
        for argv, text in ((["--proof-push-url", "http://u:p@127.0.0.1:1"], "credentials"), (["--proof-push-url", "ftp://x"], "http or https"),
                           (["--proof-push-url", "http://127.0.0.1:1"], "needs --proof-push-token-file"), (["--proof-push-token-file", "/x"], "is for --proof-push-url")):
            self.assertIn(text, self.main_error(argv))

    def main_error(self, argv):
        out = io.StringIO()
        with mock.patch.object(sys, "argv", ["builder.py", "run", *argv]), contextlib.redirect_stdout(out):
            self.assertEqual(b.main(), 1)
        return json.loads(out.getvalue())["error"]


class TheSettings(unittest.TestCase):
    def error(self, *argv, command="run"):
        out = io.StringIO()
        with mock.patch.object(sys, "argv", ["builder.py", command, *argv]), contextlib.redirect_stdout(out), mock.patch.dict(os.environ, {}, clear=False):
            self.assertEqual(b.main(), 1)
        return json.loads(out.getvalue())["error"]

    def test_defaults(self):
        a = b.parser().parse_args(["run"])
        self.assertEqual((a.archive_put_cmd, a.proof_push_url, a.proof_push_token_file, a.stark_from, a.pause_at, a.proof_check_cmd),
                         ("", [], "", None, None, "zk-sidecar proof-facts"))

    def test_the_settings_are_read(self):
        a = b.parser().parse_args(["run", "--archive-put-cmd", "put.sh", "--proof-push-url", "http://a:1", "--proof-push-url", "http://b:2",
                                   "--proof-push-token-file", "/t", "--stark-from", "12", "--pause-at", "12", "--proof-check-cmd", "zk-sidecar proof-facts --key a:b:1.4.0-stark"])
        self.assertEqual((a.archive_put_cmd, a.proof_push_url, a.stark_from, a.pause_at), ("put.sh", ["http://a:1", "http://b:2"], 12, 12))

    def test_stark_from_needs_the_archive_command(self):
        self.assertIn("--stark-from needs --archive-put-cmd", self.error("--stark-from", "5"))

    def test_the_sidecars_check_with_no_key_is_refused_when_stark_blocks_are_asked_for(self):
        self.assertIn("give it the keys", self.error("--stark-from", "5", "--archive-put-cmd", "x"))
        self.assertNotIn("give it the keys", self.error("--stark-from", "5", "--archive-put-cmd", "x", "--proof-check-cmd", "zk-sidecar proof-facts --key a:b:1.4.0-stark",
                                                          "--proof-push-url", "http://u:p@h"))   # passes that check, and stops at the next one

    def test_a_put_or_check_command_that_does_not_exist_is_refused_at_start(self):
        ok = ["--stark-from", "5", "--proof-check-cmd", FACTS + " --key a:b:1.4.0-stark"]
        self.assertIn("--archive-put-cmd names `/nonexistent/put`", self.error(*ok, "--archive-put-cmd", "/nonexistent/put"))
        self.assertIn("--proof-check-cmd names `/nonexistent/facts`", self.error("--stark-from", "5", "--archive-put-cmd", PUT, "--proof-check-cmd", "/nonexistent/facts --key a:b:1.4.0-stark"))

    def test_bad_numbers_and_commands_are_refused(self):
        self.assertIn("--stark-from cannot be negative", self.error("--stark-from", "-1", "--archive-put-cmd", "x"))
        self.assertIn("--pause-at must be at least 1", self.error("--pause-at", "0"))
        self.assertIn("--pause-at is for run", self.error("--pause-at", "5", command="once"))
        self.assertIn("--proof-check-cmd is empty", self.error("--proof-check-cmd", " "))


class AcrossTheSwitch(Depth, Stark):
    """The first STARK block cut on a PLONK block that is still in flight, with two blocks in flight."""

    def test_block_n_is_cut_on_the_plonk_block_n_minus_1_in_flight_and_both_commit(self):
        s = self.started(pool={}, from_block=N + 1)
        p = self.pipeline(s, 2, 2)
        self.script(A, "sleep 1")                   # block N - 1 stays on the first prover while block N is cut
        s.reth.pool[ALICE] = [tx(ALICE, 0)]
        self.drive(p, lambda: len(self.lines(s, "cut")) == 1)
        s.reth.pool[BOB] = [tx(BOB, 0)]
        self.drive(p, lambda: self.committed() == [N, N + 1])
        self.assertEqual([x["in_flight_at_cut"] for x in self.lines(s, "cut")], [0, 1])
        self.assertEqual(self.numbers(s), [N, N + 1])
        first, second = [sub["commands"][0]["ExerciseCommand"]["choiceArgument"] for sub in s.ledger.submitted]
        self.assertNotIn("proofSha256", first)
        self.assertEqual(len(first["proofHex"]), 2688)
        self.assertEqual((second["proofHex"], len(second["proofSha256"])), ("", 64))
        self.assertEqual(sorted(self.kinds_asked()), ["plonk", "stark"])
        sha = second["proofSha256"]
        self.assertEqual([o.split("/")[0] for o in self.objects()], ["blocks", "leaf"])   # one proof and its manifest: only the STARK block is archived
        self.assertTrue(self.objects()[0].startswith(f"blocks/770101/{N + 1}-"))
        self.assertEqual(self.objects()[1], f"leaf/{sha[:2]}/{sha}")


class WhatIsNotPut(Stark):
    def test_a_stark_proof_with_no_archive_facts_is_never_sent(self):
        s = self.started()
        with mock.patch.object(b, "archive_publish", return_value=lambda ticket, proof: None):
            with self.assertRaises(b.ProvingError) as e:
                b.build_block(s.cfg)
        self.assertIn("has no archive facts", str(e.exception))
        self.assertEqual(s.ledger.submitted, [])

    def test_a_put_command_that_cannot_be_started_is_a_failed_put_and_is_tried_again(self):
        calls = []
        def run(cmd, args, env=None, timeout=None):
            calls.append(cmd)
            if len(calls) < 3:
                raise FileNotFoundError(cmd)
        a = ar.Archive("put-it", run=run, retry_start=0.01, retry_max=0.01)
        with contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(a.put(Path("f"), "leaf", "ab" * 32, lambda: None), {"tries": 3})


class PauseAtDepth1:
    """--pause-at N with one block in flight (the default of `run`): no block numbered N or above is cut or sent until the release file is there.
    Run on the one-block producer (`run --max-in-flight 1`) and on the pipeline, so each code path's hold is tested."""

    def release_at(self, s, n):
        Path(s.cfg.work_dir).mkdir(parents=True, exist_ok=True)
        (Path(s.cfg.work_dir) / f"pause-at-{n}.release").write_text("")

    def test_depth_1_nothing_is_cut_at_or_above_n_until_released(self):
        s = self.setup({ALICE: [tx(ALICE, 0, gas=20_000_000, used=20_000_000)], BOB: [tx(BOB, 0, gas=20_000_000, used=20_000_000, price=5)]})   # one to a block
        s.cfg.pause_at = N + 1
        p = self.producer(s)
        p.step()                                   # block N: below the pause
        self.assertEqual(self.committed(), [N])
        before = len(s.reth.ws_calls)
        for _ in range(3):
            p.step()                               # block N + 1: held, nothing built, nothing proven, nothing sent
        self.assertEqual(self.committed(), [N])
        self.assertEqual(len([m for m, _ in s.reth.ws_calls[before:] if m == "testing_buildBlockV1"]), 0)
        self.assertEqual(len(s.ledger.submitted), 1)
        p.write_status()
        self.assertEqual(self.status()["paused"]["at"], N + 1)
        self.assertEqual(len(self.lines(s, "paused")), 1)   # said once
        (Path(s.cfg.work_dir) / f"pause-at-{N + 1}.release").write_text("")
        p.step()
        self.assertEqual(self.committed(), [N, N + 1])
        self.assertEqual(len(self.lines(s, "pause_released")), 1)
        p.write_status()
        self.assertNotIn("paused", self.status())

    def test_a_stale_release_file_for_another_number_does_not_release(self):
        s = self.setup({ALICE: [tx(ALICE, 0)]})
        s.cfg.pause_at = N
        self.release_at(s, N + 7)
        p = self.producer(s)
        p.step()
        self.assertEqual(self.committed(), [])
        self.assertEqual(s.ledger.submitted, [])

    def test_no_pause_when_it_is_not_set(self):
        s = self.setup({ALICE: [tx(ALICE, 0)]})
        p = self.producer(s)
        p.step()
        self.assertEqual(self.committed(), [N])
        self.assertNotIn("paused", self.status())


class ThePause(PauseAtDepth1, Depth):
    engine = b.Producer      # what `run --max-in-flight 1` builds


class ThePauseOnThePipeline(PauseAtDepth1, Depth):
    engine = b.Pipeline


class ThePauseAtDepth2(Depth):
    """--pause-at N on the pipeline with two blocks in flight."""

    def release_at(self, s, n):
        Path(s.cfg.work_dir).mkdir(parents=True, exist_ok=True)
        (Path(s.cfg.work_dir) / f"pause-at-{n}.release").write_text("")

    def test_depth_2_with_block_n_minus_1_in_flight_no_block_n_is_cut_when_it_commits(self):
        s = self.setup({})
        s.cfg.pause_at = N + 1
        p = self.pipeline(s, 2, 2)
        self.script(A, "sleep 1")                   # block N is on the prover while the pool gets the next transaction
        s.reth.pool[ALICE] = [tx(ALICE, 0)]
        self.drive(p, lambda: len(self.lines(s, "cut")) == 1)
        s.reth.pool[BOB] = [tx(BOB, 0)]             # a block that would be numbered N + 1, built on the block in flight
        self.drive(p, lambda: self.committed() == [N])
        for _ in range(5):
            self.step(p)
        self.assertEqual(len(self.lines(s, "cut")), 1)   # block N + 1 was never cut, in flight or after the commit
        self.assertEqual(self.numbers(s), [N])
        self.assertEqual(len(self.lines(s, "paused")), 1)
        self.release_at(s, N + 1)
        self.drive(p, lambda: self.committed() == [N, N + 1])
        self.assertEqual(self.numbers(s), [N, N + 1])


if __name__ == "__main__":
    unittest.main()
