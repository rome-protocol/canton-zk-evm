"""The checkpointer (checkpoint.py): windows by block time, the fold schedule and the back-fill pace, the traffic gate, retries and alarms, re-proving a lost leaf,
and the state file. Against a fake Canton (the same four methods), a fake fold command and a fake archive. Run: python3 -m unittest discover -s builder/tests"""
import hashlib, http.server, io, json, os, re, shutil, subprocess, sys, tempfile, threading, time, unittest
from contextlib import redirect_stderr
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent))
import checkpoint as cp
import freeinputs as fi
import journal as jr
import provers as pv

N = 138534
TS0 = 1_000_000
STEP = 5
SEED = hashlib.sha256(b"seed").hexdigest()
KEY = {"fromBlock": N, "programVK": "11" * 32, "rootC": "22" * 32, "foldRoot": "33" * 32}


def sha(text: str) -> str:
    return hashlib.sha256(text.encode()).hexdigest()


class Clock:
    def __init__(self, t=TS0):
        self.t = t

    def __call__(self):
        return self.t


class FakeCanton:
    """The log, the records and the Checkpoint choice of a chain: a Checkpoint that Daml would refuse is refused here the same way."""

    def __init__(self, keys=None):
        self.chain_id, self.last, self.last_hash, self.keys = 7, N - 1, SEED, keys if keys is not None else [KEY]
        self.blocks, self.links, self.submits, self.refuse, self.unknown = [], {}, [], [], False
        self.traffic_source, self.bal, self.reads = "", None, 0
        self.late = None      # (log reads left, first, count): a commit that shows in the log only after that many reads
        self.race = False     # the next Checkpoint answers CONTRACT_NOT_FOUND and its window commits all the same
        self.errors = 0       # log reads that fail before they answer
        self.late_unknown = None   # the next Checkpoint answers 503 and shows in the log after that many reads
        self._link = SEED
        self.hash_of = lambda n: sha(f"block{n}")

    def add(self, count: int, step: int = STEP, ts: int | None = None) -> None:
        for _ in range(count):
            n = N + len(self.blocks)
            t = ts if ts is not None else (self.blocks[-1].ts + step if self.blocks else TS0)
            ts = None
            h = self.hash_of(n)
            self._link = cp.chain_link(self._link, h)
            self.blocks.append(cp.Block(n, h, t, sha(f"leaf{n}"), f"cid{n}", self._link))

    def commit(self, first: int, count: int) -> None:
        end = self.last_hash
        for h in [x.hash for x in self.blocks if first <= x.number < first + count]:
            end = cp.chain_link(end, h)
        self.last, self.last_hash = first + count - 1, end

    def log(self):
        self.reads += 1
        if self.errors:
            self.errors -= 1
            raise OSError("the ledger did not answer")
        if self.late:
            left, first, count = self.late
            self.late = (left - 1, first, count) if left > 1 else None
            if left <= 1:
                self.commit(first, count)
        return {"cid": f"log{self.last}", "chainId": self.chain_id, "startNumber": N, "lastNumber": self.last, "lastHashChain": self.last_hash, "foldKeys": list(self.keys)}

    def records(self, offset, chain_id):
        return self.blocks[offset:], len(self.blocks)

    def submit(self, cid, argument, command_id):
        if self.refuse:
            raise cp.Refused(self.refuse.pop(0))
        count, hashes = int(argument["count"]), argument["hashes"]
        if cid != f"log{self.last}":   # the contract was archived by a commit that came late
            raise cp.Refused("HTTP 404: CONTRACT_NOT_FOUND(11,0): Contract could not be found with id " + cid)
        assert count == len(hashes) and count >= 2
        first = self.last + 1
        window = [x for x in self.blocks if first <= x.number < first + count]
        assert [x.hash for x in window] == hashes and argument["lastRecord"] == window[-1].cid
        end = self.last_hash
        for h in hashes:
            end = cp.chain_link(end, h)
        assert end == window[-1].link
        self.submits.append({**argument, "first": first, "commandId": command_id})
        if self.race:
            self.race = False
            self.commit(first, count)
            raise cp.Refused("HTTP 404: CONTRACT_NOT_FOUND(11,0): Contract could not be found with id " + cid)
        if self.late_unknown is not None:
            self.late, self.late_unknown = (self.late_unknown, first, count), None
            raise cp.Unknown("HTTP 503: the ledger API is not able to produce a timely response")
        if self.unknown:
            self.unknown = False
            self.last, self.last_hash = first + count - 1, end   # committed, but the answer was lost
            raise cp.Unknown("the reply was lost")
        self.last, self.last_hash = first + count - 1, end

    def balance(self):
        return self.bal


class FakeFold:
    def __init__(self):
        self.calls, self.missing, self.fail, self.free, self.fail_text = [], None, 0, [], "the prover is down"

    def run(self, argv, env, timeout):
        out, a, c = argv[-3:]
        options = argv[:-3]
        assert options[-4:-3] == ["--free-a"] and options[-2:-1] == ["--free-b"], f"the fold command was called without the free inputs: {argv}"
        assert all(fi.FOUR.match(x) for x in (options[-3], options[-1])), argv
        self.free.append((options[-3], options[-1]))
        self.calls.append((a, c, dict(env)))
        if self.missing in (a, c):
            return cp.MISSING, f"missing {self.missing}\n", ""
        if self.fail:
            self.fail -= 1
            return 1, "", self.fail_text
        data = f"FOLD {a} {c}".encode()
        Path(out).write_bytes(data)
        return 0, hashlib.sha256(data).hexdigest() + "\n", ""


class FakeArchive:
    def __init__(self):
        self.puts = []

    def put(self, file, cls, digest, cancelled, env=None, max_tries=None):
        assert hashlib.sha256(Path(file).read_bytes()).hexdigest() == digest
        self.puts.append((cls, digest))
        return {"tries": 1}


class Case(unittest.TestCase):
    def setUp(self):
        self.dir = Path(tempfile.mkdtemp())
        self.addCleanup(lambda: __import__("shutil").rmtree(self.dir, ignore_errors=True))
        self.canton, self.fold, self.archive, self.clock, self.alarms = FakeCanton(), FakeFold(), FakeArchive(), Clock(), []
        self.reproved = []

    def make(self, **k):
        kw = dict(every=60, cap=2400, backfill=2, clock=self.clock, run=self.fold.run, sleep=lambda s: None, alarm=self.alarms.append, free=self.free)
        kw.update(k)
        return cp.Checkpointer(self.canton, self.dir / "cp", "fold-cmd", self.archive, **kw)

    @staticmethod
    def free(hashes):
        """A stand-in for zk-fold: the fold over m blocks gets zeros on the left and a value that depends on the window's last hash and its length on the right."""
        return "0,0,0,0", f"{len(hashes) - 1},{int(hashes[-1][:12], 16)},0,0"

    def grow(self, c, count=1):
        """`count` new blocks, one pass after each, as the chain would give them."""
        for _ in range(count):
            self.canton.add(1)
            c.pass_()

    def leaf(self, n):
        return "leaf:" + sha(f"leaf{n}")


class Windows(Case):
    def test_a_window_closes_after_the_hour_of_block_time(self):
        self.canton.add(14)   # 5 s apart: blocks 0..11 are the first 60 s, block 12 starts the next
        c = self.make()
        c.pass_()
        self.assertEqual([(w["first"], w["last"]) for w in c.state["windows"]], [(N, N + 11), (N + 12, None)])

    def test_the_window_stays_open_within_the_hour(self):
        self.canton.add(8)
        self.clock.t = TS0 + 10
        c = self.make()
        c.pass_()
        self.assertEqual([(w["first"], w["last"]) for w in c.state["windows"]], [(N, None)])

    def test_an_idle_chain_closes_the_window_on_the_clock(self):
        self.canton.add(8)
        self.clock.t = TS0 + 600
        c = self.make()
        c.pass_()
        self.assertEqual([(w["first"], w["last"]) for w in c.state["windows"]], [(N, N + 7)])

    def test_an_empty_hour_is_skipped(self):
        self.canton.add(3)
        self.canton.add(3, ts=TS0 + 3 * 3600)   # nothing for 3 hours
        c = self.make()
        c.pass_()
        self.assertEqual([(w["first"], w["last"]) for w in c.state["windows"]][:2], [(N, N + 2), (N + 3, None)])

    def test_a_one_leaf_window_is_held_open(self):
        self.canton.add(1)
        self.canton.add(3, ts=TS0 + 3600)
        c = self.make()
        c.pass_()   # the first hour has one block: no close that leaves one leaf
        self.assertEqual([(w["first"], w["last"]) for w in c.state["windows"]], [(N, None)])

    def test_the_leaf_cap_closes_a_window(self):
        self.canton.add(12)
        self.clock.t = TS0 + 10
        c = self.make(cap=8)
        c.pass_()
        self.assertEqual([(w["first"], w["last"]) for w in c.state["windows"]], [(N, N + 7), (N + 8, None)])

    def test_a_window_ends_at_a_key_switch_with_two_leaves(self):
        self.canton.keys = [KEY, {**KEY, "fromBlock": N + 2, "foldRoot": "44" * 32}]
        self.canton.add(6)
        self.clock.t = TS0 + 10
        c = self.make()
        c.pass_()
        self.assertEqual([(w["first"], w["last"]) for w in c.state["windows"]][:1], [(N, N + 1)])   # 2 leaves before the switch: accepted

    def test_a_close_that_would_leave_one_block_before_a_switch_is_moved(self):
        switch = N + 10
        self.canton.keys = [KEY, {**KEY, "fromBlock": switch}]
        self.canton.add(12, step=1)
        self.clock.t = TS0 + 100
        c = self.make(cap=9)   # the cap would close at N+8, leaving N+9 alone before the switch
        c.pass_()
        first = c.state["windows"][0]
        self.assertEqual(first["last"], N + 7, "the close was not moved one block earlier, so N+9 would be left to no window")

    def test_no_window_crosses_a_switch(self):
        self.canton.keys = [KEY, {**KEY, "fromBlock": N + 5}]
        self.canton.add(12, step=1)
        self.clock.t = TS0 + 10
        c = self.make()
        c.pass_()
        self.assertEqual([(w["first"], w["last"]) for w in c.state["windows"]][:2], [(N, N + 4), (N + 5, None)])

    def test_no_fold_key_is_idle(self):
        self.canton.keys = []
        self.canton.add(5)
        c = self.make()
        status = c.pass_()
        self.assertIn("no fold key", status["idle"])
        self.assertEqual(self.fold.calls, [])


class Folding(Case):
    def test_folds_are_a_left_chain_and_the_window_is_submitted(self):
        self.canton.add(14)
        c = self.make(backfill=20)
        c.pass_()
        self.assertEqual(self.fold.calls, [], "the first pass has no new block to fold for")
        self.grow(c)   # block 14 commits
        first = [x for x in self.fold.calls if "leaf:" in x[0] and x[0] == self.leaf(N)]
        self.assertEqual(first[0][:2], (self.leaf(N), self.leaf(N + 1)), "the first fold takes the first two leaves")
        chain = [x for x in self.fold.calls if x[0].startswith("fold:")]
        self.assertEqual([x[1] for x in chain], [self.leaf(N + i) for i in range(2, 12)], "then the accumulator and the next leaf")
        self.assertEqual(len(self.canton.submits), 1)
        sub = self.canton.submits[0]
        self.assertEqual((sub["count"], sub["first"], self.canton.last), ("12", N, N + 11))
        last = self.fold.calls[-1]
        self.assertEqual(sub["proofHex"], f"FOLD {last[0]} {last[1]}".encode().hex())
        self.assertEqual({c for c, _ in self.archive.puts}, {"fold"}, "every fold is put to the archive as class fold")
        self.assertEqual([w["first"] for w in c.state["windows"]], [N + 12])

    def test_the_fold_command_gets_the_lock_path(self):
        self.canton.add(6)
        self.clock.t = TS0 + 10
        c = self.make(lock=self.dir / "prover.lock")
        c.pass_()
        self.grow(c)
        self.assertTrue(self.fold.calls)
        self.assertTrue(all(env.get("CZE_PROVER_LOCK") == str(self.dir / "prover.lock") for _, _, env in self.fold.calls))

    def test_a_fold_waits_while_a_leaf_waits_for_the_lock(self):
        lock = self.dir / "prover.lock"
        self.canton.add(6)
        self.clock.t = TS0 + 10
        slept = []
        want = open(str(lock) + ".want", "a+")
        import fcntl
        fcntl.flock(want, fcntl.LOCK_EX)
        def sleep(s):
            slept.append(s)
            if len(slept) == 3:
                want.close()   # the leaf has the lock now
        c = self.make(lock=lock, sleep=sleep)
        c.pass_()
        self.canton.add(1)
        c.pass_()
        self.assertGreaterEqual(len(slept), 3, "the fold did not wait for the leaf")
        self.assertTrue(self.fold.calls)

    def test_a_fold_that_fails_is_tried_again_after_a_minute_and_doubles(self):
        self.canton.add(6)
        self.clock.t = TS0 + 10
        c = self.make()
        c.pass_()
        self.fold.fail = 99
        self.grow(c)
        w = c.state["windows"][0]
        self.assertEqual((len(self.fold.calls), w["fails"]), (1, 1))
        self.grow(c)   # inside the minute: no new try
        self.assertEqual(len(self.fold.calls), 1)
        self.clock.t += 61
        self.grow(c)
        self.assertEqual((len(self.fold.calls), w["fails"], w["next_try"] - self.clock.t), (2, 2, 120))
        self.assertTrue(any("ALARM" in a for a in self.alarms), "the second failure in a row raises the alarm")
        for _ in range(8):
            self.clock.t += 2000
            self.grow(c)
        self.assertEqual(w["next_try"] - self.clock.t, cp.RETRY_MAX)

    def test_a_fold_whose_output_hash_is_wrong_is_a_failure(self):
        self.canton.add(6)
        self.clock.t = TS0 + 10
        def run(argv, env, timeout):
            Path(argv[-3]).write_bytes(b"x")
            return 0, "ab" * 32 + "\n", ""
        c = self.make(run=run)
        c.pass_()
        self.grow(c)
        self.assertEqual(c.state["windows"][0]["fails"], 1)
        self.assertEqual(self.archive.puts, [])


class BackFill(Case):
    def backlog(self, k, extra=1):
        self.canton.add(30)   # windows [N..N+11] and [N+12..N+23] closed, the live one open
        c = self.make(backfill=k)
        c.pass_()
        self.assertEqual(self.fold.calls, [])
        self.grow(c, extra)
        return c

    def test_with_k_1_a_block_has_its_own_fold_then_one_back_fill_fold(self):
        self.backlog(1)
        self.assertEqual(len(self.fold.calls), 2)
        live, back = self.fold.calls
        self.assertEqual(live[:2], (self.leaf(N + 24), self.leaf(N + 25)), "the live fold is started first")
        self.assertEqual(back[:2], (self.leaf(N), self.leaf(N + 1)), "then one back-fill fold, from N")

    def test_with_k_1_the_pace_holds_over_blocks(self):
        c = self.backlog(1, extra=5)
        self.assertEqual(len(self.fold.calls), 5 * 2)
        self.assertEqual(c.state["windows"][0]["through"], N + 5)   # one back-fill fold a block

    def test_k_0_holds_the_back_fill(self):
        c = self.backlog(0, extra=4)
        self.assertEqual(len(self.fold.calls), 4, "only the live folds")
        self.assertEqual(c.state["windows"][0]["through"], N - 1)

    def test_a_restart_resumes_the_back_fill_from_the_state_file(self):
        self.backlog(1, extra=3)
        before = len(self.fold.calls)
        again = self.make(backfill=1)   # a new process, the same folder
        self.assertEqual(again.state["windows"][0]["through"], N + 3)
        self.canton.add(1)
        again.pass_()
        self.assertEqual(len(self.fold.calls), before + 2)
        resumed = [x for x in self.fold.calls[before:] if x[0].startswith("fold:")]
        self.assertTrue(any(x[1] == self.leaf(N + 4) for x in resumed), "the back-fill did not go on from the fold it had")

    def test_a_pass_after_a_long_stop_is_not_a_burst(self):
        c = self.backlog(1, extra=0)
        self.canton.add(40)
        c.pass_()
        self.assertLessEqual(len(self.fold.calls), cp.MAX_NEW * 2)


SCAN_ANSWER = json.loads((HERE / "fixtures" / "scan-traffic-status.json").read_text())
LEDGER_PARTICIPANT = "validator::1220" + "ab" * 32   # as the Ledger API names it: no PAR:: code
PARTICIPANT = "PAR::" + LEDGER_PARTICIPANT   # as the Scan names it
DOMAIN = "global-domain::1220" + "cd" * 32


class Participant:
    """A participant's JSON Ledger API (the two reads that name the member) and an SV's Scan API (the member's traffic status), served on one local port."""

    def __init__(self, scan_status=200, scan_body=None):
        self.asked, self.scan_status, self.scan_body = [], scan_status, scan_body if scan_body is not None else SCAN_ANSWER
        outer = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def do_GET(self):
                outer.asked.append(self.path)
                if self.path == "/v2/parties/participant-id":
                    code, body = 200, {"participantId": LEDGER_PARTICIPANT}
                elif self.path == "/v2/state/connected-synchronizers":
                    code, body = 200, {"connectedSynchronizers": [{"synchronizerAlias": "global", "synchronizerId": DOMAIN, "permission": "PARTICIPANT_PERMISSION_SUBMISSION"}]}
                elif self.path == f"/api/scan/v0/domains/{DOMAIN}/members/{PARTICIPANT}/traffic-status":
                    code, body = outer.scan_status, outer.scan_body
                else:
                    code, body = 404, {}
                raw = json.dumps(body).encode()
                self.send_response(code)
                self.send_header("content-type", "application/json")
                self.send_header("content-length", str(len(raw)))
                self.end_headers()
                self.wfile.write(raw)

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.url = f"http://127.0.0.1:{self.server.server_port}"
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def close(self):
        self.server.shutdown()
        self.server.server_close()


class TrafficSource(Case):
    """The traffic balance on a Canton Network participant, which has no traffic-state URL: the Scan API's member traffic status, read for the participant the
    ledger names. The answer in fixtures/scan-traffic-status.json has the shape of Splice's scan.yaml (GetMemberTrafficStatusResponse)."""

    def host(self, **k):
        p = Participant(**k)
        self.addCleanup(p.close)
        return p

    def real(self, p, **k):
        return cp.Canton(p.url, "user", "builder::1220" + "ef" * 32, bearer="t", scan_url=p.url, **k)

    def test_the_scan_answer_gives_the_traffic_left(self):
        self.assertEqual(jr.parse_scan_traffic(SCAN_ANSWER), 20_971_520 - 7_340_032)
        self.assertEqual(jr.parse_scan_traffic({"traffic_status": {"actual": {"total_consumed": "5", "total_limit": "9"}}}), 4)
        self.assertEqual(jr.parse_scan_traffic({"traffic_status": {"actual": {"total_consumed": 9, "total_limit": 5}}}), 0, "consumed over the limit is nothing left, not a negative")

    def test_an_answer_that_is_not_the_status_gives_none(self):
        for bad in (None, [], {}, {"traffic_status": {}}, {"traffic_status": {"actual": {"total_consumed": 1}}}, {"traffic_status": {"actual": {"total_consumed": -1, "total_limit": 3}}},
                    {"traffic_status": {"actual": {"total_consumed": "x", "total_limit": 3}}}, {"traffic_status": {"actual": {"total_consumed": True, "total_limit": 3}}}):
            self.assertIsNone(jr.parse_scan_traffic(bad), bad)

    def test_the_balance_is_read_from_the_scan_for_the_participant_and_synchronizer_the_ledger_names(self):
        p = self.host()
        c = self.real(p)
        self.assertEqual(c.traffic_source, "scan")
        self.assertEqual(c.balance(), 13_631_488)
        self.assertEqual(sorted(p.asked), sorted(["/v2/parties/participant-id", "/v2/state/connected-synchronizers", f"/api/scan/v0/domains/{DOMAIN}/members/{PARTICIPANT}/traffic-status"]))
        p.asked.clear()
        self.assertEqual(c.balance(), 13_631_488)
        self.assertEqual(len(p.asked), 1, "the ids are read once, then only the status")

    def test_the_ledgers_bare_participant_id_gets_the_par_code_for_the_scan(self):
        p = self.host()
        c = self.real(p)
        self.assertEqual(c.scan_ids()[0], PARTICIPANT)
        self.assertEqual(c.balance(), 13_631_488)
        asked = [q for q in p.asked if "traffic-status" in q]
        self.assertTrue(asked and all("/members/PAR::" in q for q in asked), asked)
        self.assertEqual(self.real(p, member_id=LEDGER_PARTICIPANT).scan_ids()[0], PARTICIPANT, "a named id without the code gets it too")
        self.assertEqual(self.real(p, member_id=PARTICIPANT).scan_ids()[0], PARTICIPANT, "one with the code keeps it")

    def test_the_reason_a_balance_cannot_be_read_is_printed_once_each_time_it_changes(self):
        p = self.host(scan_status=403)
        c = self.real(p)
        with redirect_stderr(io.StringIO()) as err:
            self.assertIsNone(c.balance())
            self.assertIsNone(c.balance())
        lines = [x for x in err.getvalue().splitlines() if "traffic" in x]
        self.assertEqual(len(lines), 1, lines)
        self.assertIn("403", lines[0])
        p.scan_status = 200
        with redirect_stderr(io.StringIO()) as err:
            self.assertEqual(c.balance(), 13_631_488)
            p.scan_status = 400
            self.assertIsNone(c.balance())
        self.assertEqual(len([x for x in err.getvalue().splitlines() if "traffic" in x]), 1)
        self.assertIn("400", err.getvalue())

    def test_two_synchronizers_name_the_setting_to_use(self):
        c = cp.Canton("http://x", "u", "p", scan_url="http://y", member_id=PARTICIPANT)
        c.ledger_get = lambda path: {"connectedSynchronizers": [{"synchronizerId": "a"}, {"synchronizerId": "b"}]}
        with redirect_stderr(io.StringIO()) as err:
            self.assertIsNone(c.balance())
        self.assertIn("--traffic-domain-id", err.getvalue())

    def test_named_ids_are_used_and_the_ledger_is_not_asked(self):
        p = self.host()
        c = self.real(p, member_id=PARTICIPANT, domain_id=DOMAIN)
        self.assertEqual(c.balance(), 13_631_488)
        self.assertEqual(len(p.asked), 1)

    def test_a_scan_that_does_not_answer_gives_none_and_the_gate_stays_shut(self):
        p = self.host(scan_status=500)
        c = self.real(p)
        self.assertIsNone(c.balance())
        self.assertEqual(c.traffic_source, "scan")
        self.canton = c   # the checkpointer's gate reads this Canton's balance
        self.assertEqual(self.make().traffic_refusal(100, TS0), "the traffic balance cannot be read")

    def test_a_scan_answer_with_nonsense_gives_none(self):
        p = self.host(scan_body={"traffic_status": "none"})
        self.assertIsNone(self.real(p).balance())

    def test_the_gate_is_named_at_start(self):
        self.assertEqual(cp.Canton("http://x", "u", "p").traffic_source, "")
        self.assertEqual(cp.Canton("http://x", "u", "p", traffic_url="http://y").traffic_source, "url")
        self.assertEqual(cp.Canton("http://x", "u", "p", scan_url="http://y", traffic_url="http://z").traffic_source, "scan", "the Scan source goes first")


class Submit(Case):
    def ready(self, **k):
        self.canton.add(14)
        c = self.make(backfill=20, **k)
        c.pass_()
        return c

    def test_a_refused_checkpoint_is_retried_and_the_second_refusal_alarms(self):
        c = self.ready()
        self.canton.refuse = ["traffic", "traffic"]
        self.grow(c)
        w = c.state["windows"][0]
        self.assertEqual((w["fails"], self.canton.last), (1, N - 1))
        self.assertFalse(any("ALARM" in a for a in self.alarms))
        self.grow(c)   # inside the minute
        self.assertEqual(len(self.canton.submits), 0)
        self.clock.t += 61
        self.grow(c)
        self.assertEqual(w["fails"], 2)
        self.assertTrue(any("ALARM window-" in a for a in self.alarms))
        self.clock.t += 121
        self.grow(c)   # accepted
        self.assertEqual(self.canton.last, N + 11)
        self.assertTrue(any("RESOLVED" in a for a in self.alarms))

    def test_a_lost_answer_is_settled_from_the_log(self):
        c = self.ready()
        self.canton.unknown = True
        self.grow(c)
        self.assertEqual((self.canton.last, len(self.canton.submits)), (N + 11, 1), "a checkpoint that committed was sent twice or counted as failed")

    def test_the_traffic_gate_holds_a_checkpoint_the_balance_does_not_cover(self):
        self.canton.traffic_source, self.canton.bal = "scan", 100_000   # under the 2 minutes (120,000 bytes) of blocks at 1,000 a second
        c = self.ready(rate=lambda now: 1000.0)
        self.grow(c)
        self.assertEqual(self.canton.submits, [])
        self.assertEqual(c.state["windows"][0]["fails"], 1)

    def test_the_gate_leaves_two_minutes_of_block_traffic(self):
        c = self.ready(rate=lambda now: 1000.0)
        self.canton.traffic_source = "scan"
        cost = 3 * (len(f"FOLD fold:{'0' * 64} {self.leaf(0)}".encode().hex())) + 128 * 12
        reserve = 120 * 1000
        self.canton.bal = cost + reserve - 4000
        self.grow(c)
        self.assertEqual(self.canton.submits, [], "submitted with less than the checkpoint and the 2 minute reserve")
        self.clock.t += 61
        self.canton.bal = cost + reserve + 4000
        self.grow(c)
        self.assertEqual(self.canton.last, N + 11)

    def test_with_no_traffic_source_the_gate_is_open(self):
        c = self.ready()
        self.grow(c)
        self.assertEqual(self.canton.last, N + 11)

    def test_an_unreadable_balance_holds_the_checkpoint(self):
        self.canton.traffic_source, self.canton.bal = "scan", None
        c = self.ready()
        self.grow(c)
        self.assertEqual(self.canton.submits, [])

    def test_hashes_that_do_not_make_the_record_chain_are_not_sent(self):
        self.canton.add(14)
        self.canton.blocks[5] = self.canton.blocks[5]._replace(hash=sha("other"))   # the records disagree with their own chain
        c = self.make(backfill=20)
        c.pass_()
        self.grow(c)
        self.assertEqual(self.canton.submits, [])
        self.assertEqual(c.state["windows"][0]["fails"], 1)


class Alarms(Case):
    def failing(self, windows_blocks=30):
        """Two closed windows (12 blocks each) and a live one, every fold failing; the clock moves 100 s a block, past each retry delay."""
        self.canton.add(windows_blocks)
        self.fold.fail = 10 ** 6
        c = self.make(backfill=2)
        c.pass_()
        return c

    def step(self, c, count=1):
        for _ in range(count):
            self.canton.add(1)
            self.clock.t += 100
            c.pass_()

    def test_a_back_fill_far_behind_raises_no_alarm_while_it_makes_progress(self):
        self.canton.add(30)
        c = self.make(backfill=2)
        self.clock.t = TS0 + 10 * 3600   # the first block is 10 hours old: ten windows' time
        c.pass_()
        self.grow(c, 3)
        self.assertEqual(c.state["alarms"], {}, "windows the back-fill has not reached are not uncovered windows")
        self.assertEqual(self.alarms, [])

    def test_two_windows_whose_retries_are_used_up_raise_the_alarm_and_a_cover_clears_it(self):
        c = self.failing()
        self.step(c, 1)
        self.assertEqual([w["fails"] for w in c.state["windows"][:2]], [1, 1])
        self.assertNotIn("uncovered", c.state["alarms"])
        self.step(c, 1)
        self.assertEqual([w["fails"] for w in c.state["windows"][:2]], [2, 2])
        self.assertIn("uncovered", c.state["alarms"])
        self.assertTrue(any(a.startswith("ALARM uncovered") for a in self.alarms))
        status = json.loads((self.dir / "cp" / "status.json").read_text())
        self.assertIn("uncovered", status["alarms"])
        self.fold.fail = 0
        self.step(c, 5)
        self.assertNotIn("uncovered", c.state["alarms"])
        self.assertIn("RESOLVED uncovered", self.alarms)

    def test_one_window_with_its_retries_used_up_is_not_enough(self):
        self.canton.add(30)
        c = self.make(backfill=2)
        c.pass_()
        self.fold.fail = 10 ** 6
        for w in c.state["windows"]:
            w["fails"] = 0
        c.state["windows"][0]["fails"] = cp.ALARM_FAILS
        c.state["windows"][1]["fails"] = cp.ALARM_FAILS - 1
        self.clock.t += 5000
        c.alarms(N - 1, self.clock())
        self.assertNotIn("uncovered", c.state["alarms"])

    def test_the_status_says_how_far_the_back_fill_is(self):
        self.canton.add(30)   # windows [N..N+11] and [N+12..N+23] closed, the live one open
        c = self.make(backfill=2)
        c.pass_()
        status = json.loads((self.dir / "cp" / "status.json").read_text())
        back = status["backfill"]
        self.assertEqual(back["windowsBehind"], 2)
        self.assertEqual(back["oldestUncovered"]["first"], N)
        self.assertEqual(back["oldestUncovered"]["last"], N + 11)
        self.assertEqual(back["foldsLeft"], 11 + 11)
        self.assertGreater(back["etaSeconds"], 0)
        # a block every 5 s and 2 back-fill folds a block: 0.4 folds a second
        self.assertAlmostEqual(back["etaSeconds"], back["foldsLeft"] / 0.4, delta=1)
        self.grow(c, 4)
        later = json.loads((self.dir / "cp" / "status.json").read_text())["backfill"]
        self.assertLess(later["foldsLeft"], back["foldsLeft"], "the folds left fall as the back-fill goes")
        self.assertEqual(later["oldestUncovered"]["first"], N)

    def test_the_status_progress_is_empty_with_nothing_behind_and_the_eta_is_none_when_held(self):
        self.canton.add(30)
        c = self.make(backfill=0)
        c.pass_()
        back = json.loads((self.dir / "cp" / "status.json").read_text())["backfill"]
        self.assertEqual(back["windowsBehind"], 2)
        self.assertIsNone(back["etaSeconds"], "a held back-fill has no finish time")
        c2 = self.make()
        self.canton.last = N + 29   # all covered but nothing new
        c2.pass_()
        done = json.loads((self.dir / "cp" / "status.json").read_text())
        self.assertIsNone(done.get("backfill"))

    def test_the_progress_line_goes_to_stderr_at_most_every_ten_minutes(self):
        self.canton.add(30)
        c = self.make(backfill=2)
        out = io.StringIO()
        with redirect_stderr(out):
            c.pass_()
            self.grow(c, 2)
            self.clock.t += 700
            self.grow(c, 1)
        lines = [l for l in out.getvalue().splitlines() if "back-fill" in l]
        self.assertEqual(len(lines), 2, lines)
        self.assertRegex(lines[0], r"2 windows behind.*oldest .*folds left, ETA")

    def test_the_progress_line_says_held_only_when_the_back_fill_is_off(self):
        for k, word in ((0, "none (held)"), (2, "unknown")):
            self.canton.blocks.clear()
            self.canton.add(30)
            self.canton.add(125, step=0)   # the newest blocks share one timestamp: the block rate cannot be measured
            c = self.make(backfill=k)
            out = io.StringIO()
            with redirect_stderr(out):
                c.pass_()
            lines = [l for l in out.getvalue().splitlines() if "back-fill:" in l]
            self.assertEqual(len(lines), 1, (k, out.getvalue()))
            self.assertTrue(lines[0].endswith(f"ETA {word}"), lines[0])

    def test_a_stall_never_holds_the_prover_lock(self):
        lock = self.dir / "prover.lock"
        self.canton.add(6)
        self.clock.t = TS0 + 10
        c = self.make(lock=lock)
        c.pass_()
        self.fold.fail = 99
        self.grow(c, 3)
        with pv.ProverLock(lock, wait_max=0.2).hold():   # a leaf takes it at once
            pass


class LateCommit(Case):
    """The submit-and-wait answers 503 yet the command commits a little later: the log is polled for it, and read again before every submit."""

    def ready(self, **k):
        self.canton.add(14)
        c = self.make(backfill=20, **k)
        c.pass_()
        return c

    def run_grow(self, c):
        err = io.StringIO()
        with redirect_stderr(err):
            self.grow(c)
        return err.getvalue()

    def test_a_503_that_commits_late_is_a_commit(self):
        slept = []
        c = self.ready(sleep=slept.append)
        c.state["alarms"][f"window-{N}"] = "old alarm"
        self.canton.late_unknown = 5   # the log shows the commit at its fifth read
        err = self.run_grow(c)
        self.assertEqual((self.canton.last, len(self.canton.submits)), (N + 11, 1))
        self.assertEqual([w["first"] for w in c.state["windows"]], [N + 12], "the window was not removed")
        self.assertIn(f"blocks {N}..{N + 11} covered", err)
        self.assertNotIn("failed", err)
        self.assertNotIn(f"window-{N}", c.state["alarms"])
        self.assertIn(f"RESOLVED window-{N}", self.alarms)
        self.assertTrue(slept and sum(slept) < cp.UNKNOWN_WAIT, "it did not wait in short sleeps, or waited past the bound")

    def test_a_commit_that_never_shows_is_a_failure_after_the_wait(self):
        slept = []
        c = self.ready(sleep=slept.append)
        self.canton.late_unknown = 10 ** 6
        err = self.run_grow(c)
        w = c.state["windows"][0]
        self.assertEqual((w["fails"], len(self.canton.submits)), (1, 1))
        self.assertIn("no answer for the checkpoint", err)
        self.assertGreaterEqual(sum(slept), cp.UNKNOWN_WAIT - cp.UNKNOWN_POLL)
        self.assertLessEqual(sum(slept), cp.UNKNOWN_WAIT + cp.UNKNOWN_POLL)

    def test_slow_log_reads_count_against_the_wait(self):
        c = self.ready()
        self.canton.late_unknown = 10 ** 6
        orig = self.canton.log
        reads = []
        def log():
            reads.append(1)
            self.clock.t += 10   # each read of the log takes 10 seconds
            return orig()
        self.canton.log = log
        t0 = self.clock.t
        self.run_grow(c)
        self.assertEqual(c.state["windows"][0]["fails"], 1)
        self.assertLess(self.clock.t - t0, cp.UNKNOWN_WAIT + 60, "the wait ran past its bound")
        self.assertLess(len(reads), 30)

    def test_a_refusal_of_any_kind_that_meets_a_covering_log_is_a_commit(self):
        c = self.ready()
        self.canton.refuse = ["HTTP 409: DUPLICATE_COMMAND"]
        orig = self.canton.submit
        def submit(*a):
            try:
                orig(*a)
            except cp.Refused:
                self.canton.commit(N, 12)   # the first command finished meanwhile
                raise
        self.canton.submit = submit
        err = self.run_grow(c)
        self.assertEqual(c.state["windows"][0]["first"], N + 12)
        self.assertIn(f"blocks {N}..{N + 11} covered", err)

    def test_the_wait_is_a_setting(self):
        slept = []
        c = self.ready(sleep=slept.append, unknown_wait=10)
        self.canton.late_unknown = 10 ** 6
        self.run_grow(c)
        self.assertEqual(c.state["windows"][0]["fails"], 1)
        self.assertLessEqual(sum(slept), 10 + cp.UNKNOWN_POLL)
        slept.clear()
        c.clock.t += 61
        c.unknown_wait = 0   # no wait: the log is read once, as before
        self.canton.late_unknown = 10 ** 6
        self.run_grow(c)
        self.assertEqual(sum(slept), 0)

    def test_a_log_read_that_fails_while_waiting_is_read_again(self):
        c = self.ready()
        self.canton.late_unknown = 3
        orig = self.canton.submit
        def submit(*a):
            try:
                orig(*a)
            finally:
                self.canton.errors = 2   # the ledger does not answer the first two reads after the 503
        self.canton.submit = submit
        self.run_grow(c)
        self.assertEqual(self.canton.last, N + 11)
        self.assertEqual(c.state["windows"][0]["fails"], 0)

    def test_a_commit_that_lands_during_the_folding_is_found_before_the_submit(self):
        c = self.ready()
        orig = self.fold.run
        def run(argv, env, timeout):
            out = orig(argv, env, timeout)
            if len(self.fold.calls) == 11:   # the window's last fold: the late commit of an earlier try lands now
                self.canton.commit(N, 12)
            return out
        c.run = run
        err = self.run_grow(c)
        self.assertEqual(self.canton.submits, [], "a Checkpoint was sent for a window the log already covers")
        self.assertIn(f"blocks {N}..{N + 11} covered", err)
        self.assertEqual([w["first"] for w in c.state["windows"]], [N + 12])

    def test_a_log_that_is_not_where_the_window_starts_sends_nothing_and_fails_nothing(self):
        c = self.ready()
        orig = self.fold.run
        def run(argv, env, timeout):
            out = orig(argv, env, timeout)
            if len(self.fold.calls) == 11:
                self.canton.last = N - 3   # the log is behind the window
            return out
        c.run = run
        self.run_grow(c)
        self.assertEqual(self.canton.submits, [])
        self.assertEqual(c.state["windows"][0]["fails"], 0)

    def test_the_log_read_before_the_submit_names_the_contract(self):
        c = self.ready()
        reads = []
        orig = self.canton.log
        def log():
            reads.append(self.fold.calls[:])
            return orig()
        self.canton.log = log
        self.grow(c)
        self.assertEqual(reads[0], [], "the pass reads the log before it folds")
        self.assertEqual(len(reads[-1]), len(self.fold.calls), "the log was not read again after the pass's folding")
        self.assertEqual(self.canton.submits[0]["first"], N)

    def test_contract_not_found_after_a_late_commit_is_a_commit(self):
        c = self.ready()
        c.state["alarms"][f"window-{N}"] = "old alarm"
        self.canton.race = True
        err = self.run_grow(c)
        self.assertEqual(self.canton.last, N + 11)
        self.assertEqual([w["first"] for w in c.state["windows"]], [N + 12])
        self.assertNotIn(f"window-{N}", c.state["alarms"])
        self.assertIn(f"blocks {N}..{N + 11} covered", err)

    def test_contract_not_found_with_nothing_committed_is_a_failure(self):
        c = self.ready()
        self.canton.refuse = ["HTTP 404: CONTRACT_NOT_FOUND(11,0): Contract could not be found"]
        err = self.run_grow(c)
        self.assertEqual((c.state["windows"][0]["fails"], self.canton.last), (1, N - 1))
        self.assertIn("Canton refused the checkpoint", err)


class StaleAlarms(Case):
    def test_a_window_alarm_at_or_below_the_log_is_cleared_at_start(self):
        self.canton.add(14)
        self.canton.commit(N, 12)
        c = self.make()
        c.state["alarms"].update({f"window-{N}": "stale", f"window-{N + 12}": "live", "uncovered": "x"})
        c.pass_()
        self.assertNotIn(f"window-{N}", c.state["alarms"])
        self.assertIn(f"window-{N + 12}", c.state["alarms"], "a window above the log keeps its alarm")
        self.assertIn(f"RESOLVED window-{N}", self.alarms)
        status = json.loads((self.dir / "cp" / "status.json").read_text())
        self.assertNotIn(f"window-{N}", status["alarms"])

    def test_a_window_the_log_covers_is_dropped_with_its_alarm(self):
        self.canton.add(30)
        self.fold.fail = 10 ** 6
        c = self.make(backfill=2)
        c.pass_()
        for _ in range(2):
            self.canton.add(1)
            self.clock.t += 100
            c.pass_()
        self.assertIn(f"window-{N}", c.state["alarms"])
        self.canton.commit(N, 12)   # a late commit covers the first window while the job was failing
        self.canton.add(1)
        self.clock.t += 100
        c.pass_()
        self.assertEqual(c.state["windows"][0]["first"], N + 12)
        self.assertNotIn(f"window-{N}", c.state["alarms"])
        self.assertIn(f"RESOLVED window-{N}", self.alarms)


class CapacityRefusal(Case):
    TEXT = "the fold command failed (exit 1): coordinator refused the job: insufficient ready capacity"

    def started(self):
        self.canton.add(6)
        self.clock.t = TS0 + 10
        c = self.make()
        c.pass_()
        return c

    def test_a_capacity_refusal_is_retried_with_the_backoff_and_raises_no_alarm(self):
        c = self.started()
        self.fold.fail, self.fold.fail_text = 99, self.TEXT
        self.grow(c)
        w = c.state["windows"][0]
        self.assertEqual((len(self.fold.calls), w["fails"]), (1, 0))
        self.assertEqual(w["next_try"] - self.clock.t, 60)
        self.grow(c)   # inside the minute: no new try
        self.assertEqual(len(self.fold.calls), 1)
        for expect in (120, 240, 480):
            self.clock.t += w["next_try"] - self.clock.t + 1
            self.grow(c)
            self.assertEqual((w["fails"], w["next_try"] - self.clock.t), (0, expect))
        for _ in range(6):
            self.clock.t += 2000
            self.grow(c)
        self.assertEqual(w["next_try"] - self.clock.t, cp.RETRY_MAX)
        self.assertEqual(c.state["alarms"], {})
        self.assertFalse(any("ALARM" in a for a in self.alarms))

    def test_a_capacity_refusal_keeps_the_text_of_a_real_failure_alarm(self):
        c = self.started()
        self.fold.fail, self.fold.fail_text = 2, "the fold command failed: cuda error"
        self.grow(c)
        self.clock.t += 61
        self.grow(c)
        name = f"window-{c.state['windows'][0]['first']}"
        self.assertIn("cuda error", c.state["alarms"][name])
        self.fold.fail, self.fold.fail_text = 99, self.TEXT
        self.clock.t += 200
        self.grow(c)
        self.assertEqual(c.state["windows"][0]["fails"], 2)
        self.assertIn("cuda error", c.state["alarms"][name])
        self.assertNotIn("capacity", c.state["alarms"][name])

    def test_after_a_capacity_refusal_the_fold_goes_through_and_the_counters_reset(self):
        c = self.started()
        self.fold.fail, self.fold.fail_text = 2, self.TEXT
        self.grow(c)
        self.clock.t += 61
        self.grow(c)
        self.clock.t += 200
        self.grow(c)
        w = c.state["windows"][0]
        self.assertEqual((w["fails"], w.get("busy", 0)), (0, 0))
        self.assertGreater(w["through"], w["first"])

    def test_any_other_fold_failure_still_counts(self):
        c = self.started()
        self.fold.fail, self.fold.fail_text = 99, "the fold command failed: cuda error"
        self.grow(c)
        self.clock.t += 61
        self.grow(c)
        self.assertEqual(c.state["windows"][0]["fails"], 2)
        self.assertTrue(any("ALARM window-" in a for a in self.alarms))


class FoldSetups(Case):
    SETUPS = {"3d62a222": {"zisk_dir": "/z/fold-3d62a222", "zisk_home": "/z/home-3d62a222", "agg_toml": "/z/agg.toml", "bin_dir": "/z/fold-3d62a222/bin"}}
    K2 = {**KEY, "fromBlock": N + 5, "programVK": "3d62a222" + "00" * 28}

    def folded(self, setups):
        self.canton.keys = [KEY, self.K2]
        self.canton.add(12, step=1)
        self.clock.t = TS0 + 10
        c = self.make(backfill=20, fold_setups=cp.parse_fold_setups(setups) if setups is not None else None)
        c.pass_()
        self.grow(c, 2)
        return {call[:2]: call[2] for call in self.fold.calls}

    def test_a_window_folds_with_the_setup_of_the_key_that_covers_its_first_block(self):
        calls = self.folded(self.SETUPS)
        old, new = calls[(self.leaf(N), self.leaf(N + 1))], calls[(self.leaf(N + 5), self.leaf(N + 6))]
        self.assertEqual(old, {}, "a window of the old key, which has no setup, must run as before")
        self.assertEqual({k: new[k] for k in ("ZISK_DIR", "ZISK_HOME", "CZE_FOLD_AGG_TOML")}, {"ZISK_DIR": "/z/fold-3d62a222", "ZISK_HOME": "/z/home-3d62a222", "CZE_FOLD_AGG_TOML": "/z/agg.toml"})
        self.assertTrue(new["PATH"].startswith("/z/fold-3d62a222/bin" + os.pathsep))
        later = [env for (a, c), env in calls.items() if a.startswith("fold:") and env]
        self.assertTrue(later, "the later folds of the window do not carry the setup")

    def test_every_fold_of_a_window_has_one_setup(self):
        self.folded(self.SETUPS)
        window2 = [call for call in self.fold.calls if call[1] in {self.leaf(N + i) for i in range(6, 12)} or call[0] == self.leaf(N + 5)]
        self.assertTrue(window2 and all(call[2].get("ZISK_DIR") == "/z/fold-3d62a222" for call in window2))
        window1 = [call for call in self.fold.calls if call not in window2]
        self.assertTrue(window1 and all("ZISK_DIR" not in call[2] for call in window1))

    def test_with_no_mapping_the_fold_command_runs_as_today(self):
        for setups in (None, {}, {"ffff0000": self.SETUPS["3d62a222"]}):
            self.fold.calls.clear()
            self.canton = FakeCanton()
            calls = self.folded(setups)
            self.assertTrue(calls and all(env == {} for env in calls.values()), (setups, calls))

    def test_the_lock_and_the_setup_go_together(self):
        self.canton.keys = [KEY, self.K2]
        self.canton.add(12, step=1)
        self.clock.t = TS0 + 10
        c = self.make(backfill=20, fold_setups=cp.parse_fold_setups(self.SETUPS), lock=self.dir / "prover.lock")
        c.pass_()
        self.grow(c, 2)
        env = [e for _, _, e in self.fold.calls if "ZISK_DIR" in e][0]
        self.assertEqual(env["CZE_PROVER_LOCK"], str(self.dir / "prover.lock"))

    def test_the_setup_file(self):
        f = self.dir / "setups.json"
        f.write_text(json.dumps({"0x3D62A222": {"zisk_dir": "/z/a", "agg_toml": "/z/agg.toml"}, "ab" * 32: {"bin_dir": "/b"}}))
        got = cp.load_fold_setups(str(f))
        self.assertEqual(got["3d62a222"], {"ZISK_DIR": "/z/a", "ZISK_HOME": "/z/a", "CZE_FOLD_AGG_TOML": "/z/agg.toml"}, "the home defaults to the zisk dir")
        self.assertEqual(got["ab" * 32], {"PATH": "/b"})
        self.assertEqual(cp.load_fold_setups(""), {})
        for text in ("not json", "[]", json.dumps({"3d62": {"zisk_dir": "/a"}}), json.dumps({"3d62a222": {}}), json.dumps({"3d62a222": {"zisk_dir": "/a", "other": "x"}}),
                     json.dumps({"3d62a222": {"zisk_dir": 5}}), json.dumps({"zzzzzzzz": {"zisk_dir": "/a"}})):
            f.write_text(text)
            with self.assertRaises(ValueError, msg=text):
                cp.load_fold_setups(str(f))
        with self.assertRaises(ValueError):
            cp.load_fold_setups(str(self.dir / "missing.json"))

    def test_a_longer_key_wins_over_a_prefix(self):
        setups = cp.parse_fold_setups({"3d62a222": {"zisk_dir": "/short"}, "3d62a222" + "00" * 28: {"zisk_dir": "/full"}})
        self.assertEqual(cp.setup_for(setups, self.K2)["ZISK_DIR"], "/full")
        self.assertIsNone(cp.setup_for(setups, {**self.K2, "programVK": "44" * 32}))

    def run_main(self, argv, setups=None, **env):
        e = {"CZE_LEDGER_USER": "u", "CZE_BUILDER_PARTY": "builder::1220" + "ab" * 32, **env}
        saved = dict(os.environ)
        os.environ.pop("CZE_FOLD_SETUPS", None)
        os.environ.update(e)
        self.addCleanup(lambda: (os.environ.clear(), os.environ.update(saved)))
        made = {}
        class Fake:
            def __init__(me, *a, **k):
                made.update(k)
            def pass_(me):
                pass
        orig = cp.Checkpointer
        cp.Checkpointer = Fake
        try:
            with redirect_stderr(io.StringIO()):
                code = cp.main(["once", "--fold-cmd", "x", "--archive-put-cmd", "y", "--work-dir", str(self.dir / "w"), *argv])
        finally:
            cp.Checkpointer = orig
        return code, made

    def test_main_hands_the_setups_and_the_wait_to_the_checkpointer(self):
        f = self.dir / "setups.json"
        f.write_text(json.dumps(self.SETUPS))
        code, made = self.run_main(["--unknown-wait", "7"], CZE_FOLD_SETUPS=str(f))
        self.assertEqual(code, 0)
        self.assertEqual(made["unknown_wait"], 7)
        self.assertEqual(made["fold_setups"], cp.parse_fold_setups(self.SETUPS))
        code, made = self.run_main([])
        self.assertEqual((made["unknown_wait"], made["fold_setups"]), (cp.UNKNOWN_WAIT, {}))

    def test_a_negative_wait_stops_the_start(self):
        code, made = self.run_main(["--unknown-wait", "-1"])
        self.assertEqual((code, made), (1, {}))

    def test_a_bad_setup_file_stops_the_start(self):
        f = self.dir / "bad.json"
        f.write_text("{")
        saved = dict(os.environ)
        os.environ.update({"CZE_LEDGER_USER": "u", "CZE_BUILDER_PARTY": "builder::1220" + "ab" * 32})
        self.addCleanup(lambda: (os.environ.clear(), os.environ.update(saved)))
        err = io.StringIO()
        with redirect_stderr(err):
            code = cp.main(["once", "--fold-cmd", "x", "--archive-put-cmd", "y", "--fold-setups", str(f), "--work-dir", str(self.dir / "w")])
        self.assertEqual(code, 1)
        self.assertIn("--fold-setups", err.getvalue())


VECTORS = json.loads((HERE.parents[1] / "fold/vectors/acc-v1.json").read_text())


def test_leaf(i: int) -> str:
    return hashlib.sha256(f"ostia-fold-acc-v1 leaf {i}".encode()).hexdigest()


class FreeInputs(Case):
    """Every fold carries its free inputs (fold/SPEC.md section 10); ZisK refuses a side without four."""

    def test_each_fold_gets_the_free_inputs_the_vectors_give(self):
        self.canton.hash_of = lambda n: test_leaf(n - N + 1) if n - N < 8 else sha(f"block{n}")
        self.canton.add(8)
        self.clock.t = TS0 + 10
        c = self.make(cap=8, backfill=20, free=fi.FreeInputs([sys.executable, str(HERE / "fake-zk-fold.py")]))
        c.pass_()
        self.grow(c)
        plan = next(p for p in VECTORS["plans"] if p["shape"] == "chain" and p["count"] == 8)["folds"]
        want = [(",".join(f["freeInputsA"]), ",".join(f["freeInputsB"])) for f in plan]
        self.assertEqual(self.fold.free, want)
        self.assertEqual(self.fold.free[0][0], "0,0,0,0")
        self.assertEqual(self.fold.free[1][1], ",".join(VECTORS["accumulators"]["testLeaves1To8"][2]), "the second fold's right side is the accumulator after leaf 2")

    def test_the_free_inputs_come_from_the_windows_hashes_up_to_the_leaf_folded(self):
        seen = []
        def free(hashes):
            seen.append(list(hashes))
            return self.free(hashes)
        self.canton.add(6)
        self.clock.t = TS0 + 10
        c = self.make(free=free)
        c.pass_()
        self.grow(c, 2)
        self.assertEqual(seen[0], [sha(f"block{N}"), sha(f"block{N + 1}")])
        self.assertEqual(seen[1], [sha(f"block{N + i}") for i in range(3)])

    def test_a_window_that_zk_fold_cannot_serve_fails_and_nothing_is_folded(self):
        def free(hashes):
            raise fi.FreeInputsError("zk-fold failed (exit 1)")
        self.canton.add(6)
        self.clock.t = TS0 + 10
        c = self.make(free=free)
        c.pass_()
        self.grow(c)
        self.assertEqual(self.fold.calls, [])
        self.assertEqual(c.state["windows"][0]["fails"], 1)

    def test_the_fake_fold_command_refuses_a_call_without_the_free_inputs(self):
        import subprocess
        out = self.dir / "o"
        for args in ([str(out), "leaf:" + "0" * 64, "leaf:" + "1" * 64],
                     ["--free-a", "0,0,0,0", str(out), "leaf:" + "0" * 64, "leaf:" + "1" * 64],
                     ["--free-a", "0,0,0,0", "--free-b", "1,2,3", str(out), "leaf:" + "0" * 64, "leaf:" + "1" * 64]):
            done = subprocess.run([sys.executable, str(HERE / "fake-fold.py"), *args], capture_output=True, text=True, env={**os.environ, "FAKE_FOLD_LOG": str(self.dir / "l")})
            self.assertEqual(done.returncode, 1, args)
        self.assertFalse(out.exists())

    def test_free_inputs_reads_the_last_row_of_the_chain(self):
        run = lambda argv, text, timeout: (0, "1 leaf:1 leaf:2 0,0,0,0 5,6,7,8\n2 fold:1 leaf:3 0,0,0,0 9,10,11,12\n", "")
        self.assertEqual(fi.FreeInputs(["zk-fold"], run=run)(["a" * 64, "b" * 64, "c" * 64]), ("0,0,0,0", "9,10,11,12"))
        for bad in ("", "1 leaf:1 leaf:2 0,0,0,0 5,6,7,8\n", "1 leaf:1 leaf:2 0,0,0,0 5,6,7,8\n2 fold:1 leaf:3 0,0,0,0 9,10,11\n",
                    "1 leaf:1 leaf:2 0,0,0,0 5,6,7,8\n2 fold:1 leaf:4 0,0,0,0 9,10,11,12\n"):
            with self.assertRaises(fi.FreeInputsError, msg=bad):
                fi.FreeInputs(["zk-fold"], run=lambda argv, text, timeout: (0, bad, ""))(["a" * 64, "b" * 64, "c" * 64])
        with self.assertRaises(fi.FreeInputsError):
            fi.FreeInputs(["zk-fold"], run=lambda argv, text, timeout: (1, "", "boom"))(["a" * 64, "b" * 64])
        with self.assertRaises(fi.FreeInputsError):
            fi.FreeInputs(["zk-fold"], run=run)(["a" * 64])


class Lost(Case):
    def test_a_missing_leaf_is_proved_again_and_its_new_proof_is_folded(self):
        self.canton.add(6)
        self.clock.t = TS0 + 10
        new = sha("reproved-leaf")
        c = self.make(reprove=lambda n, block: (self.reproved.append((n, block.hash)), new)[1])
        c.pass_()
        self.fold.missing = self.leaf(N + 1)
        self.grow(c)
        self.assertEqual(self.reproved, [(N + 1, sha(f"block{N + 1}"))])
        self.fold.missing = None
        self.grow(c)
        self.assertIn(("leaf:" + sha(f"leaf{N}"), "leaf:" + new), [x[:2] for x in self.fold.calls], "the new leaf was not the one folded")

    def test_a_missing_fold_starts_the_window_again(self):
        self.canton.add(6)
        self.clock.t = TS0 + 10
        c = self.make()
        c.pass_()
        self.grow(c, 2)
        acc = c.state["windows"][0]["acc"]
        self.assertTrue(acc.startswith("fold:"))
        self.fold.missing = acc
        self.grow(c)
        w = c.state["windows"][0]
        self.assertEqual((w["acc"], w["through"]), (None, N - 1))

    def test_a_missing_leaf_with_no_reprove_is_a_failed_window(self):
        self.canton.add(6)
        self.clock.t = TS0 + 10
        c = self.make()
        c.pass_()
        self.fold.missing = self.leaf(N)
        self.grow(c)
        self.assertEqual(c.state["windows"][0]["fails"], 1)

    def test_the_reprove_path_starts_reth_only_through_replay_and_launch(self):
        text = (HERE.parent / "checkpoint.py").read_text()
        self.assertIn("network/replay_from_canton.py", text)
        self.assertIn("network/reth/launch.sh", text)
        for forbidden in ("docker", "reth" + " node", "--bootnodes", "--trusted-peers", "--max-peers", "--discovery", "--network host"):
            self.assertNotIn(forbidden, text, f"checkpoint.py names {forbidden}: reth starts only through launch.sh")

    def test_the_reprove_runs_the_replay_then_the_input_tool_then_the_prover(self):
        calls = []
        def run(argv, env, timeout):
            calls.append((argv, env))
            if argv[0] == "fake-make-input":
                Path(argv[-1]).write_text("0x" + sha("block") + "\n")
            return 0, "", ""
        class Ws:
            def __init__(self):
                self.out = []
            def send(self, text):
                self.out.append(json.loads(text))
            def recv(self):
                return json.dumps({"jsonrpc": "2.0", "id": self.out[-1]["id"], "result": {"m": self.out[-1]["method"]}})
        folder = self.dir / "scratch"
        folder.mkdir()
        (folder / "jwt.hex").write_text("00")
        (folder / "reth-data").mkdir()
        (folder / "reth-data" / "db").write_text("x")
        block = cp.Block(N + 3, sha("block"), TS0, sha("leaf"), "cid", None)
        prove = HERE / "fake-prove.sh"
        os.environ.update({"FAKE_LOG": str(self.dir / "fake.log")})
        self.addCleanup(os.environ.pop, "FAKE_LOG", None)
        r = cp.Reprover(str(folder), "builder::1220" + "ab" * 32, str(prove), "fake-make-input", "genesis.json", str(HERE / "fake-proof-facts.sh"), cp.Archive(str(HERE / "fake-archive-put.sh")),
                        "", None, self.dir / "work", 7, run=run, connect=lambda url: Ws())
        original = cp.b.stark_proof_check
        cp.b.stark_proof_check = lambda cfg, h: (lambda stark: None)   # the proof check is the sidecar's, not under test
        self.addCleanup(setattr, cp.b, "stark_proof_check", original)
        os.environ.update({"FAKE_ARCHIVE_DIR": str(self.dir / "archive")})
        self.addCleanup(os.environ.pop, "FAKE_ARCHIVE_DIR", None)
        digest = r(N + 3, block)
        self.assertRegex(digest, r"^[0-9a-f]{64}$")
        kinds = [Path(argv[1] if argv[0] in ("bash", sys.executable) else argv[0]).name for argv, _ in calls]
        self.assertEqual(kinds[0], "make-state.sh", "a resume starts from the chain's genesis, which launch.sh does not make then")
        self.assertEqual(calls[0][1]["CZE_GENESIS_FILE"], "genesis.json")
        self.assertEqual(kinds[1], "launch.sh")
        self.assertEqual(kinds[2], "replay_from_canton.py")
        replay = calls[2][0]
        self.assertEqual(replay[replay.index("--from") + 1:replay.index("--from") + 2], [str(N + 3)])
        self.assertEqual(calls[2][1]["CZE_STATE_DIR"], str(folder))
        self.assertEqual(calls[1][1]["CZE_RESUME"], "1")
        self.assertEqual(kinds[3], "stop.sh", "the scratch reth is stopped before the input is made and the proof runs")
        self.assertEqual(calls[3][0][-1], "--keep-data")
        self.assertEqual(kinds[4], "fake-make-input")


class ScratchHost:
    """The scratch reth as launch.sh, stop.sh and replay_from_canton.py behave on it: one container name that must be free to start, a data folder that must hold data
    to resume and be empty to start fresh, a replay that is refused for a block the data is past, and a stop that keeps or wipes the data."""

    def __init__(self, folder: Path):
        self.dir, self.up, self.head, self.log = folder, False, 0, []

    def run(self, argv, env, timeout):
        name = Path(argv[1] if argv[0] in ("bash", sys.executable) else argv[0]).name
        data = self.dir / "reth-data"
        if name == "make-state.sh":
            return 0, "", ""
        if name == "launch.sh":
            self.log.append("launch")
            if self.up:
                return 1, "", "docker: Error response: Conflict. The container name /cze-reth-reprove is already in use"
            has = data.is_dir() and any(data.iterdir())
            if env.get("CZE_RESUME") == "1" and not has:
                return 1, "", "refusing to start reth: there is no persistent reth state"
            if env.get("CZE_RESUME") != "1" and has:
                return 1, "", "refusing to start reth: has data already"
            if not has:
                data.mkdir(parents=True, exist_ok=True)
                (data / "db").write_text("0")
                self.head = 0
            (self.dir / "jwt.hex").write_text("00")
            self.up = True
            return 0, "", ""
        if name == "stop.sh":
            self.log.append("stop " + (argv[-1] if argv[-1].startswith("--") else ""))
            self.up = False
            if argv[-1] == "--wipe-persistent":
                for f in data.glob("*"):
                    f.unlink()
            return 0, "", ""
        if name == "replay_from_canton.py":
            n = int(argv[argv.index("--from") + 1])
            self.log.append(f"replay {n}")
            if not self.up:
                return 1, "", "no reth"
            if self.head >= n:
                return 1, "", f"reth is at block {self.head}, past block {n - 1}: reth does not execute a block it already has"
            self.head = n
            (data / "db").write_text(str(n))
            return 0, "", ""
        if name == "fake-make-input":
            Path(argv[-1]).write_text("0x" + sha("block") + "\n")
            return 0, "", ""
        raise AssertionError(argv)


class ChainHost(ScratchHost):
    """A scratch reth whose replay fails unless the folder's genesis.json is the chain's copy (a block with a type 0x06 transaction), and whose make-state.sh is the real one."""

    def __init__(self, folder: Path, chain: Path):
        super().__init__(folder)
        self.chain = chain

    def run(self, argv, env, timeout):
        name = Path(argv[1] if argv[0] in ("bash", sys.executable) else argv[0]).name
        if name == "make-state.sh" or (name == "launch.sh" and env.get("CZE_RESUME") != "1"):   # launch.sh runs make-state.sh on a fresh start
            done = subprocess.run(["bash", str(cp.ROOT / "network/make-state.sh")], capture_output=True, text=True, env={**os.environ, **env})
            if done.returncode != 0:
                return 1, "", done.stderr
            if name == "make-state.sh":
                return 0, "", ""
        if name == "replay_from_canton.py" and json.loads((self.dir / "genesis.json").read_text()) != json.loads(self.chain.read_text()):
            return 1, "", "the block holds a type 0x06 transaction that the chain settings do not allow"
        return super().run(argv, env, timeout)


class Reprove(Case):
    def reprover(self, host, genesis="genesis.json"):
        class Ws:
            def __init__(self):
                self.out, self.closed = [], False
            def send(self, text):
                self.out.append(json.loads(text))
            def recv(self):
                return json.dumps({"jsonrpc": "2.0", "id": self.out[-1]["id"], "result": {"m": self.out[-1]["method"]}})
            def close(self):
                self.closed = True
        self.sockets = []
        def connect(url):
            self.sockets.append(Ws())
            return self.sockets[-1]
        env = {"FAKE_LOG": str(self.dir / "fake.log"), "FAKE_ARCHIVE_DIR": str(self.dir / "archive")}
        os.environ.update(env)
        self.addCleanup(lambda: [os.environ.pop(k, None) for k in env])
        original = cp.b.stark_proof_check
        cp.b.stark_proof_check = lambda cfg, h: (lambda stark: None)
        self.addCleanup(setattr, cp.b, "stark_proof_check", original)
        return cp.Reprover(str(host.dir), "builder::1220" + "ab" * 32, str(HERE / "fake-prove.sh"), "fake-make-input", genesis, str(HERE / "fake-proof-facts.sh"),
                           cp.Archive(str(HERE / "fake-archive-put.sh")), "", None, self.dir / "work", 7, run=host.run, connect=connect)

    def block(self, n):
        return cp.Block(n, sha(f"block{n}"), TS0, sha("leaf"), "cid", None)

    def test_a_second_reprove_and_a_third_work_and_the_scratch_reth_is_down_after_each(self):
        host = ScratchHost(self.dir / "scratch")
        host.dir.mkdir()
        r = self.reprover(host)
        for n in (N + 3, N + 4, N + 9):
            self.assertRegex(r(n, self.block(n)), r"^[0-9a-f]{64}$")
            self.assertFalse(host.up, f"the scratch reth is still up after block {n}")
        self.assertTrue(all(s.closed for s in self.sockets), "a WebSocket was left open")

    def test_the_input_tool_is_given_the_raw_block(self):
        host = ScratchHost(self.dir / "scratch")
        host.dir.mkdir()
        r = self.reprover(host)
        r(N + 3, self.block(N + 3))
        asked = [m["method"] for sock in self.sockets for m in sock.out]
        self.assertIn("debug_getRawBlock", asked)
        self.assertNotIn("eth_getBlockByNumber", asked)   # its JSON cannot hold a type 0x06 transaction
        # the file the tool reads is the reply of debug_getRawBlock (the stand-in socket answers with the method's name)
        saved = json.loads((self.dir / "work" / f"reprove-{N + 3}" / "block.json").read_text())
        self.assertEqual(saved, {"m": "debug_getRawBlock"})

    def test_a_block_before_the_scratch_data_starts_again_from_nothing(self):
        host = ScratchHost(self.dir / "scratch")
        host.dir.mkdir()
        r = self.reprover(host)
        r(N + 5, self.block(N + 5))
        host.log.clear()
        r(N + 2, self.block(N + 2))   # the data is at N+5: the replay says "past block", the data is wiped, the reth starts fresh
        self.assertEqual(host.log, ["launch", f"replay {N + 2}", "stop --wipe-persistent", "launch", f"replay {N + 2}", "stop --keep-data"])
        self.assertFalse(host.up)

    def test_the_scratch_reth_is_stopped_when_the_replay_fails(self):
        host = ScratchHost(self.dir / "scratch")
        host.dir.mkdir()
        r = self.reprover(host)
        run = host.run
        host.run = lambda argv, env, timeout: (1, "", "the ledger did not answer") if "replay_from_canton.py" in " ".join(argv) else run(argv, env, timeout)
        r.run = host.run
        with self.assertRaises(pv.JobError):
            r(N + 3, self.block(N + 3))
        self.assertFalse(host.up)
        r.run = run
        r(N + 3, self.block(N + 3))   # and the next one starts

    def chain_genesis(self):
        """The chain's copy: make-state's output, then the ML-DSA settings, then the release's fields."""
        fields, made = cp.ROOT / "network/mldsa-fields.py", self.dir / "chain-state"
        subprocess.run(["bash", str(cp.ROOT / "network/make-state.sh")], check=True, capture_output=True, env={**os.environ, "CZE_STATE_DIR": str(made)})
        chain = self.dir / "chain-genesis.json"
        shutil.copy(made / "genesis.json", chain)
        subprocess.run([sys.executable, str(fields), "add", str(chain), "--time", "100", "--base44", "112000", "--base65", "150000", "--per-word", "6"], check=True, capture_output=True)
        subprocess.run([sys.executable, str(fields), "release-add", str(chain), "--time", "1793188800"], check=True, capture_output=True)
        return chain

    def test_a_block_after_the_release_replays_on_the_chains_own_genesis(self):
        """The scratch reth starts on the chain's copy and replays a block that holds a type 0x06 transaction, which reth accepts only under the chain settings that
        carry the release."""
        chain = self.chain_genesis()
        host = ChainHost(self.dir / "scratch", chain)
        host.dir.mkdir()
        r = self.reprover(host, str(chain))
        self.assertRegex(r(N + 3, self.block(N + 3)), r"^[0-9a-f]{64}$")

    def test_a_scratch_folder_made_before_the_release_replays_on_the_chains_genesis(self):
        """launch.sh runs no make-state.sh on a resume, so the folder's genesis.json is brought to the chain's copy before it."""
        chain = self.chain_genesis()
        host = ChainHost(self.dir / "scratch", chain)
        host.dir.mkdir()
        subprocess.run(["bash", str(cp.ROOT / "network/make-state.sh")], check=True, capture_output=True, env={**os.environ, "CZE_STATE_DIR": str(host.dir)})
        (host.dir / "reth-data").mkdir()
        (host.dir / "reth-data" / "db").write_text("0")
        r = self.reprover(host, str(chain))
        self.assertRegex(r(N + 3, self.block(N + 3)), r"^[0-9a-f]{64}$")

    def test_it_resumes_only_where_reth_data_is_there(self):
        host = ScratchHost(self.dir / "scratch")
        host.dir.mkdir()
        (host.dir / "jwt.hex").write_text("00")   # the secret alone is not a state to resume
        r = self.reprover(host)
        r(N + 3, self.block(N + 3))
        self.assertTrue((host.dir / "reth-data" / "db").exists())


class Safety(Case):
    """A re-prove never runs on the live node's reth: --reprove-state-dir may not be the folder the node itself uses."""

    def start(self, reprove_dir, live=None, link=None):
        env = {"CZE_LEDGER_USER": "u", "CZE_BUILDER_PARTY": "builder::1220" + "ab" * 32}
        if live is not None:
            env["CZE_STATE_DIR"] = str(live)
        saved = dict(os.environ)
        os.environ.pop("CZE_STATE_DIR", None)
        os.environ.update(env)
        self.addCleanup(lambda: (os.environ.clear(), os.environ.update(saved)))
        built = []
        original = (cp.Canton, cp.Reprover)
        cp.Canton = lambda *a, **k: built.append("canton") or (_ for _ in ()).throw(AssertionError("the start went on to Canton"))
        cp.Reprover = lambda *a, **k: built.append("reprover") or (_ for _ in ()).throw(AssertionError("a Reprover was made"))
        self.addCleanup(lambda: setattr(cp, "Canton", original[0]) or setattr(cp, "Reprover", original[1]))
        err = io.StringIO()
        with redirect_stderr(err):
            code = cp.main(["once", "--fold-cmd", "x", "--archive-put-cmd", "y", "--reprove-state-dir", str(reprove_dir), "--work-dir", str(self.dir / "w")])
        return code, err.getvalue(), built

    def test_the_live_state_folder_is_refused_before_anything_starts(self):
        live = self.dir / "live"
        live.mkdir()
        code, err, built = self.start(live, live=live)
        self.assertEqual(code, 1)
        self.assertIn("live node's state folder", err)
        self.assertEqual(built, [])

    def test_the_default_live_folder_is_state_in_the_checkout(self):
        code, err, built = self.start(cp.ROOT / "state")
        self.assertEqual((code, built), (1, []))
        self.assertIn("live node's state folder", err)

    def test_a_different_spelling_of_the_same_folder_is_refused(self):
        live = self.dir / "live"
        live.mkdir()
        (self.dir / "alias").symlink_to(live)
        for spelling in (str(live) + "/", str(live / ".." / "live"), str(self.dir / "alias")):
            code, err, built = self.start(spelling, live=live)
            self.assertEqual((code, built), (1, []), spelling)

    def test_a_scratch_folder_whose_reth_data_is_the_live_reth_data_is_refused(self):
        live = self.dir / "live"
        (live / "reth-data").mkdir(parents=True)
        scratch = self.dir / "scratch"
        scratch.mkdir()
        (scratch / "reth-data").symlink_to(live / "reth-data")
        code, err, built = self.start(scratch, live=live)
        self.assertEqual((code, built), (1, []))

    def test_a_folder_of_its_own_goes_on(self):
        live = self.dir / "live"
        live.mkdir()
        scratch = self.dir / "scratch"
        with self.assertRaises(AssertionError):   # the stub Canton: the check passed and the start reached Canton
            self.start(scratch, live=live)


class Files(Case):
    def test_a_restart_in_the_middle_of_a_window_resumes_it(self):
        self.canton.add(6)
        self.clock.t = TS0 + 10
        c = self.make()
        c.pass_()
        self.grow(c, 2)
        w = dict(c.state["windows"][0])
        again = self.make()
        self.assertEqual({k: again.state["windows"][0][k] for k in ("first", "acc", "through")}, {k: w[k] for k in ("first", "acc", "through")})
        self.assertEqual(again.head, c.head)
        self.canton.add(1)
        again.pass_()
        self.assertEqual(again.state["windows"][0]["through"], w["through"] + 1 if again.state["live"] >= 0 else None)

    def test_the_state_file_is_whole_or_absent(self):
        self.canton.add(3)
        c = self.make()
        c.pass_()
        self.assertTrue((self.dir / "cp" / "state.json").is_file())
        self.assertFalse(list((self.dir / "cp").glob("*.tmp")) and (self.dir / "cp" / "state.json").stat().st_size == 0)
        (self.dir / "cp" / "state.json").write_text("{not json")
        self.make()   # a state that cannot be read starts clean, never crashes

    def test_a_block_list_line_cut_short_is_skipped(self):
        self.canton.add(3)
        self.make().pass_()
        with open(self.dir / "cp" / "blocks.jsonl", "a") as f:
            f.write('["half')
        self.assertEqual(self.make().head, N + 2)

    def test_the_header_time_and_the_chain_link(self):
        # an RLP header of 15 items whose 12th is 0x6e3a1c80
        items = [b"\x00" * 32, b"\x01", b"\x02" * 20, b"\x03" * 32, b"\x04" * 32, b"\x05" * 32, b"\x00" * 256, b"", b"\x2a", b"\x83\x01\x02\x03"[1:], b"\x05", bytes.fromhex("6e3a1c80"), b"x", b"\x06" * 32, b"\x07" * 8]
        def enc(b):
            if len(b) == 1 and b[0] < 0x80:
                return b
            return (bytes([0x80 + len(b)]) if len(b) < 56 else bytes([0xB8 + (len(b).bit_length() + 7) // 8 - 1]) + len(b).to_bytes((len(b).bit_length() + 7) // 8, "big")) + b
        body = b"".join(enc(i) for i in items)
        header = bytes([0xF8, len(body)]) + body if len(body) < 256 else bytes([0xF9]) + len(body).to_bytes(2, "big") + body
        self.assertEqual(cp.header_time(header), 0x6e3a1c80)
        self.assertEqual(cp.chain_link("a" * 64, "b" * 64), hashlib.sha256(("a" * 64 + "b" * 64).encode()).hexdigest())


class RealFold(Case):
    """The pass against the real stand-in fold command, which takes the flock as fold-one.sh does."""

    def test_a_leaf_due_during_a_fold_waits_for_that_fold_only(self):
        lock = self.dir / "prover.lock"
        env = {"FAKE_FOLD_LOG": str(self.dir / "fold.log"), "FAKE_FOLD_HOLD": "0.3"}
        os.environ.update(env)
        self.addCleanup(lambda: [os.environ.pop(k, None) for k in env])
        self.canton.add(6)
        self.clock.t = TS0 + 10
        fold_cmd = str(HERE / "fake-fold.py")
        c = cp.Checkpointer(self.canton, self.dir / "cp", fold_cmd, self.archive, lock=lock, every=60, backfill=2, clock=self.clock, alarm=self.alarms.append, free=self.free)
        c.pass_()
        self.canton.add(1)
        worker = threading.Thread(target=c.pass_, daemon=True)
        worker.start()
        deadline = time.monotonic() + 20   # no fold ever starting must fail the test, not hang the suite
        while not (self.dir / "fold.log").exists():
            self.assertLess(time.monotonic(), deadline, "no fold started within 20 s")
            time.sleep(0.01)
        time.sleep(0.1)   # the fold is running
        began = time.monotonic()
        with pv.ProverLock(lock).hold() as waited:
            pass
        worker.join(20)
        self.assertFalse(worker.is_alive(), "the pass did not end within 20 s")
        self.assertLessEqual(waited, 0.3 + 0.1)
        self.assertGreater(waited, 0.05)
        folds = (self.dir / "fold.log").read_text().splitlines()
        self.assertTrue(folds)


if __name__ == "__main__":
    unittest.main()
