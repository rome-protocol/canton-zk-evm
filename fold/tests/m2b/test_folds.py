# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
"""Tests of the `folds` subcommand of m2b.py against stand-ins for zk-fold and prover/fold-one.sh: what a cut run keeps, the size bound, a failed fold."""
import csv
import json
import os
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent

ZK_FOLD = """#!/usr/bin/env python3
import sys
n = len(sys.stdin.read().split())
for k in range(1, n):
    a = "leaf:1" if k == 1 else f"fold:{k - 1}"
    print(k, a, f"leaf:{k + 1}", "0,0,0,0", "0,0,0,0")
"""

# Writes FAKE_BYTES bytes to the output path and prints its SHA-256; the call number FAKE_FAIL_AT fails, the call FAKE_HANG_AT never returns.
FOLD_ONE = """#!/usr/bin/env python3
import hashlib, os, sys, time
a = sys.argv[1:]
out = a[a.index("--free-b") + 2]
cnt = os.environ["FAKE_COUNT"]
n = int(open(cnt).read() or 0) + 1 if os.path.exists(cnt) else 1
open(cnt, "w").write(str(n))
if n == int(os.environ.get("FAKE_HANG_AT", 0)):
    time.sleep(120)
if n == int(os.environ.get("FAKE_FAIL_AT", 0)):
    sys.stderr.write("the circuit refused\\n")
    sys.exit(2)
data = bytes([n % 251]) * int(os.environ.get("FAKE_BYTES", 100))
open(out, "wb").write(data)
print(hashlib.sha256(data).hexdigest())
"""


def rows_of(path):
    with open(path, newline="") as f:
        return list(csv.DictReader(f))


class Folds(unittest.TestCase):
    def setUp(self):
        self.td = tempfile.TemporaryDirectory()
        self.addCleanup(self.td.cleanup)
        t = Path(self.td.name)
        (t / "src" / "prover").mkdir(parents=True)
        for p, body in ((t / "zk-fold", ZK_FOLD), (t / "src" / "prover" / "fold-one.sh", FOLD_ONE)):
            p.write_text(body)
            p.chmod(0o755)
        (t / "out").mkdir()
        (t / "out" / "blocks.tsv").write_text("".join(f"{100 + i}\t{i:064x}\t{i + 50:064x}\t10\n" for i in range(5)))
        self.t = t

    def cmd(self, shape, windows):
        t = self.t
        return [sys.executable, str(HERE / "m2b.py"), "folds", "--out", str(t / "out"), "--src", str(t / "src"), "--zk-fold", str(t / "zk-fold"),
                "--agg-toml", "x", "--lock", str(t / "lock"), "--shape", shape, "--windows", windows]

    def env(self, **kw):
        e = dict(os.environ, FAKE_COUNT=str(self.t / "count"))
        e.update({k: str(v) for k, v in kw.items()})
        return e

    def wait_count(self, n):
        deadline = time.time() + 60
        while time.time() < deadline:
            try:
                if int((self.t / "count").read_text() or 0) == n:
                    return
            except (OSError, ValueError):
                pass
            time.sleep(0.05)
        self.fail(f"the stand-in did not reach call {n}")

    def summary(self, shape="chain"):
        return json.loads((self.t / "out" / "csv" / f"folds-summary-{shape}.json").read_text())

    def test_a_complete_chain_keeps_every_window_and_a_row_a_fold(self):
        p = subprocess.run(self.cmd("chain", "2,3,8,12"), env=self.env(), capture_output=True, text=True)
        self.assertEqual(p.returncode, 0, p.stderr)
        s = self.summary()
        self.assertEqual([(r["window"], r["folds"], r["ok"]) for r in s], [(2, 1, True), (3, 2, True), (8, 7, True), (12, 11, True)])
        for w in (2, 3, 8, 12):
            self.assertTrue((self.t / "out" / "windows" / f"chain-window-{w}.proof").exists())
        rows = rows_of(self.t / "out" / "csv" / "folds-chain-12.csv")
        self.assertEqual([r["k"] for r in rows], [str(k) for k in range(1, 12)])

    def test_a_cut_chain_keeps_the_windows_and_rows_it_reached(self):
        e = self.env(FAKE_HANG_AT=12)
        p = subprocess.Popen(self.cmd("chain", "2,3,8,40"), env=e, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        self.wait_count(12)
        p.send_signal(signal.SIGTERM)
        out, err = p.communicate(timeout=30)
        self.assertEqual(p.returncode, 1, err)
        w = self.t / "out" / "windows"
        for k in (2, 3, 8):
            self.assertTrue((w / f"chain-window-{k}.proof").exists(), k)
        self.assertFalse((w / "chain-window-40.proof").exists())
        s = {r["window"]: r for r in self.summary()}
        self.assertTrue(s[8]["ok"])
        self.assertFalse(s[40]["ok"])
        self.assertEqual(s[40]["error"], "cut by a signal")
        self.assertEqual(s[40]["folds"], 11)
        rows = rows_of(self.t / "out" / "csv" / "folds-chain-40.csv")
        self.assertEqual(len(rows), 11)

    def test_the_rows_are_on_disk_while_the_chain_runs(self):
        p = subprocess.Popen(self.cmd("chain", "2,40"), env=self.env(FAKE_HANG_AT=7), stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        try:
            self.wait_count(7)
            rows = rows_of(self.t / "out" / "csv" / "folds-chain-40.csv")
            self.assertEqual(len(rows), 6)
            self.assertTrue((self.t / "out" / "windows" / "chain-window-2.proof").exists())
        finally:
            p.kill()
            p.communicate()

    def test_a_failed_fold_stops_the_chain_and_names_the_windows_not_reached(self):
        p = subprocess.run(self.cmd("chain", "2,8"), env=self.env(FAKE_FAIL_AT=4), capture_output=True, text=True)
        self.assertEqual(p.returncode, 1)
        s = {r["window"]: r for r in self.summary()}
        self.assertTrue(s[2]["ok"])
        self.assertFalse(s[8]["ok"])
        self.assertIn("refused", s[8]["error"])
        self.assertEqual(s[8]["folds"], 3)

    def test_the_size_bound_is_checked_on_each_windows_proof(self):
        for size, over in ((405_000, False), (405_001, True)):
            (self.t / "count").unlink(missing_ok=True)
            p = subprocess.run(self.cmd("chain", "3"), env=self.env(FAKE_BYTES=size), capture_output=True, text=True)
            self.assertEqual(p.returncode, 0, p.stderr)
            r = self.summary()[0]
            self.assertEqual((r["proof_bytes"], r["over_size_bound"]), (size, over))

    def test_a_balanced_window_is_one_row_with_its_last_fold(self):
        p = subprocess.run(self.cmd("balanced", "4"), env=self.env(), capture_output=True, text=True)
        # the stand-in plans a chain whatever the shape; what matters is that the balanced run keeps the window of its n leaves
        self.assertEqual(p.returncode, 0, p.stderr)
        s = self.summary("balanced")
        self.assertEqual((s[0]["window"], s[0]["folds"]), (4, 3))
        self.assertTrue((self.t / "out" / "windows" / "balanced-window-4.proof").exists())


if __name__ == "__main__":
    unittest.main()
