# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
"""Tests of the `bits` subcommand of m2b.py: the soundness table of a proving key and the fold's level: vadcop_final's unless the setup left starkinfo of its own in the recurser's folder."""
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
    def run_bits(self, files, own=None, recurser=True):
        """own: starkinfo-like files placed in the recurser's folder; recurser=False: no recurser folder at all."""
        with tempfile.TemporaryDirectory() as t:
            t = Path(t)
            for name, i in files.items():
                p = t / "key" / name
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text(json.dumps(i))
            if recurser:
                (t / "home" / "recurser" / "r").mkdir(parents=True)
                (t / "home" / "recurser" / "r" / "recurser_aggregator.const").write_bytes(b"x")
            for name, i in (own or {}).items():
                p = t / "home" / "recurser" / name
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text(i if isinstance(i, str) else json.dumps(i))
            a = argparse.Namespace(proving_key=str(t / "key"), out=str(t / "out"), setup_home=str(t / "home"))
            buf, code = io.StringIO(), 0
            with contextlib.redirect_stdout(buf):
                try:
                    m2b.cmd_bits(a)
                except SystemExit as e:
                    code = e.code
            res = json.loads((t / "out" / "csv" / "starkinfo-bits.json").read_text()) if (t / "out" / "csv" / "starkinfo-bits.json").exists() else None
            return code, res

    FILES = {"a/a.starkinfo.json": info(ev=300), "b/vadcop_final.starkinfo.json": info(ev=1122)}

    def test_a_recurser_folder_without_starkinfo_takes_the_level_of_vadcop_final(self):
        code, res = self.run_bits(self.FILES)
        self.assertEqual(code, 0)
        self.assertEqual(res["fold_starkinfo_evidence"], m2b.FOLD_EVIDENCE)
        self.assertIn("verifier.rs:291-306", m2b.FOLD_EVIDENCE)
        self.assertIn("proving_key.rs:235-236", m2b.FOLD_EVIDENCE)
        self.assertEqual(res["fold_level"], round(m2b.plan.level_bits(info(ev=1122))["level"], 1))
        self.assertEqual(res["recurser_starkinfo_files"], [])
        self.assertTrue(res["fold_at_least_leaf_min"])

    def test_no_recurser_folder_leaves_the_level_unknown_and_fails(self):
        code, res = self.run_bits(self.FILES, recurser=False)
        self.assertEqual(code, 1)
        self.assertIsNone(res["fold_level"])
        self.assertFalse(res["fold_at_least_leaf_min"])

    def test_the_recurser_s_own_lower_starkinfo_sets_the_fold_level_and_fails(self):
        code, res = self.run_bits(self.FILES, own={"r/recurser.starkinfo.json": info(queries=20, ev=10)})
        self.assertEqual(code, 1)
        self.assertEqual(len(res["recurser_starkinfo_files"]), 1)
        self.assertEqual(res["fold_level"], res["recurser_starkinfo_files"][0]["level_bits"])
        self.assertLess(res["fold_level"], res["leaf_levels_min"])
        self.assertFalse(res["fold_at_least_leaf_min"])

    def test_the_recurser_s_own_sufficient_starkinfo_passes_with_its_own_level(self):
        code, res = self.run_bits(self.FILES, own={"r/recurser.starkinfo.json": info(ev=10)})
        self.assertEqual(code, 0)
        self.assertEqual(res["fold_level"], res["recurser_starkinfo_files"][0]["level_bits"])
        self.assertGreater(res["fold_level"], res["leaf_levels_min"])

    def test_the_lowest_of_several_own_files_is_the_fold_level(self):
        code, res = self.run_bits(self.FILES, own={"r/a.starkinfo.json": info(ev=10), "r/b.starkinfo.json": info(queries=20, ev=10)})
        self.assertEqual(code, 1)
        self.assertEqual(res["fold_level"], min(o["level_bits"] for o in res["recurser_starkinfo_files"]))
        self.assertEqual(len(res["recurser_starkinfo_files"]), 2)

    def test_an_own_starkinfo_file_that_cannot_be_read_leaves_the_level_unknown(self):
        for bad in ("r/recurser.starkinfo.bin", "r/recurser.starkinfo.json"):
            code, res = self.run_bits(self.FILES, own={bad: "\x00not json"})
            self.assertEqual(code, 1, bad)
            self.assertIsNone(res["fold_level"], bad)
            self.assertEqual(len(res["recurser_starkinfo_unreadable"]), 1, bad)

    def test_a_file_without_an_evaluation_map_fails_the_stage_and_is_named(self):
        code, res = self.run_bits(dict(self.FILES, **{"c/c.starkinfo.json": info(ev=0)}))
        self.assertEqual(code, 1)
        self.assertEqual(len(res["no_evmap"]), 1)
        self.assertIn("c.starkinfo.json", res["no_evmap"][0])

    def test_the_basic_air_with_the_larger_batch_has_the_smaller_commit_term(self):
        _, res = self.run_bits({"a/a.starkinfo.json": info(ev=5000), "b/vadcop_final.starkinfo.json": info(ev=1122)})
        self.assertLess(res["commit_min"], 96.5)


if __name__ == "__main__":
    unittest.main()
