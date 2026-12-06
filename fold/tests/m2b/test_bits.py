# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
"""Tests of the `bits` subcommand of m2b.py: the soundness table of a proving key and the check that the fold's circuit uses vadcop_final's starkinfo."""
import argparse
import contextlib
import io
import json
import tempfile
import unittest
from pathlib import Path

import m2b


def info(queries=51, grinding=27, ext=22, ev=1122, **extra):
    d = {"starkStruct": {"nBits": 18, "nBitsExt": ext, "numQueries": queries, "grindingBitsQueries": grinding, "foldingFactors": [4, 4, 4, 3]},
         "security": {"proximityGap": 0.0033, "proximityParameter": 0.7466666666666667, "regime": "JBR"}}
    if ev:
        d["evMap"] = [{}] * ev
    d.update(extra)
    return d


class Bits(unittest.TestCase):
    def run_bits(self, files, log=None, own=None):
        with tempfile.TemporaryDirectory() as t:
            t = Path(t)
            for name, i in files.items():
                p = t / "key" / name
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text(json.dumps(i))
            for name, i in (own or {}).items():
                p = t / "home" / "recurser" / name
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text(json.dumps(i))
            if log is not None:
                (t / "setup.log").write_text(log)
            a = argparse.Namespace(proving_key=str(t / "key"), out=str(t / "out"), setup_log=str(t / "setup.log") if log is not None else "", setup_home=str(t / "home"))
            buf, code = io.StringIO(), 0
            with contextlib.redirect_stdout(buf):
                try:
                    m2b.cmd_bits(a)
                except SystemExit as e:
                    code = e.code
            res = json.loads((t / "out" / "csv" / "starkinfo-bits.json").read_text()) if (t / "out" / "csv" / "starkinfo-bits.json").exists() else None
            return code, res

    FILES = {"a/a.starkinfo.json": info(ev=300), "b/vadcop_final.starkinfo.json": info(ev=1122)}

    def test_the_log_line_confirms_the_fold_borrows_vadcop_final(self):
        code, res = self.run_bits(self.FILES, log="x\nrecurser: starkinfo borrowed from vadcop_final\n")
        self.assertEqual(code, 0)
        self.assertTrue(res["fold_at_least_leaf_min"])
        self.assertIn("borrowed", res["fold_starkinfo_evidence"])
        self.assertGreaterEqual(res["fold_level"], res["leaf_levels_min"])

    def test_no_evidence_is_not_assumed(self):
        code, res = self.run_bits(self.FILES, log="nothing about it\n")
        self.assertEqual(code, 1)
        self.assertIsNone(res["fold_level"])
        self.assertFalse(res["fold_at_least_leaf_min"])

    def test_the_recurser_s_own_starkinfo_sets_the_fold_level(self):
        code, res = self.run_bits(self.FILES, log="", own={"r/recurser.starkinfo.json": info(queries=20, ev=10)})
        self.assertEqual(code, 1)
        self.assertEqual(len(res["recurser_starkinfo_files"]), 1)
        self.assertLess(res["fold_level"], res["leaf_levels_min"] + 1e-9)
        self.assertFalse(res["fold_at_least_leaf_min"])

    def test_a_file_without_an_evaluation_map_fails_the_stage_and_is_named(self):
        code, res = self.run_bits(dict(self.FILES, **{"c/c.starkinfo.json": info(ev=0)}), log="starkinfo from vadcop_final")
        self.assertEqual(code, 1)
        self.assertEqual(len(res["no_evmap"]), 1)
        self.assertIn("c.starkinfo.json", res["no_evmap"][0])

    def test_the_basic_air_with_the_larger_batch_has_the_smaller_commit_term(self):
        _, res = self.run_bits({"a/a.starkinfo.json": info(ev=5000), "b/vadcop_final.starkinfo.json": info(ev=1122)}, log="starkinfo borrowed from vadcop_final")
        self.assertLess(res["commit_min"], 96.5)


if __name__ == "__main__":
    unittest.main()
