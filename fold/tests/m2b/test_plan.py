# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
"""Tests of the pure helpers of the M2b measurement (plan.py). Run: python3 -m unittest discover -s fold/tests/m2b -p 'test_*.py'."""
import math
import unittest

import plan

H = ["%064x" % i for i in range(1, 8)]


def names(*nums, rev=()):
    out = [f"blocks/770101/{n}-{H[n - 100]}.json" for n in nums]
    out += [f"blocks/770101/{n}-{H[n - 100]}-r{k}.json" for n, k in rev]
    return out


class PickBlocks(unittest.TestCase):
    def test_consecutive_from_start_in_number_order(self):
        got = plan.pick_blocks(names(102, 100, 101), 770101, 100)
        self.assertEqual([b.number for b in got], [100, 101, 102])
        self.assertEqual(got[0].hash, H[0])
        self.assertEqual(got[0].name, f"blocks/770101/100-{H[0]}.json")

    def test_stops_at_the_first_gap(self):
        got = plan.pick_blocks(names(100, 101, 103), 770101, 100)
        self.assertEqual([b.number for b in got], [100, 101])

    def test_a_revision_never_replaces_the_base_manifest(self):
        got = plan.pick_blocks(names(100, 101, rev=[(100, 1), (101, 2)]), 770101, 100)
        self.assertEqual([b.name for b in got], names(100, 101))

    def test_a_block_with_only_a_revision_takes_the_lowest(self):
        n = [f"blocks/770101/100-{H[0]}-r2.json", f"blocks/770101/100-{H[0]}-r1.json"]
        self.assertEqual(plan.pick_blocks(n, 770101, 100)[0].name, n[1])

    def test_other_chains_and_other_names_are_ignored(self):
        n = names(100) + [f"blocks/1/101-{H[1]}.json", "blocks/770101/readme.txt", f"blocks/770101/101-{'g' * 64}.json"]
        self.assertEqual([b.number for b in plan.pick_blocks(n, 770101, 100)], [100])

    def test_a_number_with_two_hashes_is_refused(self):
        n = names(100) + [f"blocks/770101/100-{H[3]}.json"]
        with self.assertRaises(ValueError):
            plan.pick_blocks(n, 770101, 100)


class Window(unittest.TestCase):
    def test_real_blocks_then_repeats(self):
        got = plan.window_hashes(["a", "b", "c"], 7)
        self.assertEqual(got, ["a", "b", "c", "a", "b", "c", "a"])

    def test_short_window_is_a_prefix(self):
        self.assertEqual(plan.window_hashes(["a", "b", "c"], 2), ["a", "b"])

    def test_real_count(self):
        self.assertEqual(plan.real_in_window(3, 7), 3)
        self.assertEqual(plan.real_in_window(300, 7), 7)


class FreeInputs(unittest.TestCase):
    def test_parse(self):
        text = "1 leaf:1 leaf:2 0,0,0,0 1,2,3,4\n2 fold:1 leaf:3 0,0,0,0 5,6,7,8\n"
        got = plan.parse_plan(text)
        self.assertEqual(got[0], plan.Fold(1, "leaf:1", "leaf:2", "0,0,0,0", "1,2,3,4"))
        self.assertEqual(got[1].b, "leaf:3")
        self.assertEqual(len(got), 2)

    def test_a_bad_line_is_refused(self):
        for bad in ["1 leaf:1 leaf:2 0,0,0,0\n", "x leaf:1 leaf:2 0,0,0,0 1,2,3,4\n", "1 leaf:1 leaf:2 0,0,0 1,2,3,4\n"]:
            with self.assertRaises(ValueError):
                plan.parse_plan(bad)

    def test_the_window_of_n_is_the_last_fold_of_a_chain_prefix(self):
        self.assertEqual(plan.chain_fold_for_window(2), 1)
        self.assertEqual(plan.chain_fold_for_window(8), 7)


class Stats(unittest.TestCase):
    def test_median_and_percentile(self):
        self.assertEqual(plan.median([3, 1, 2]), 2)
        self.assertEqual(plan.median([1, 2, 3, 4]), 2.5)
        self.assertEqual(plan.percentile(list(range(101)), 0.99), 99)


class Bits(unittest.TestCase):
    VG = {"starkStruct": {"nBits": 18, "nBitsExt": 22, "numQueries": 51, "grindingBitsQueries": 27, "foldingFactors": [4, 4, 4, 3]}, "evMap": [{}] * 1122,
          "security": {"proximityGap": 0.0033333333333333335, "proximityParameter": 0.7466666666666667, "regime": "JBR"}}

    def test_query_term_is_queries_times_the_bits_of_one_plus_grinding(self):
        q = plan.query_bits(self.VG)
        self.assertAlmostEqual(q, 51 * -math.log2(1 - 0.7466666666666667) + 27, places=6)
        self.assertGreater(q, 128.0)

    def test_commit_term_matches_the_hand_worked_figure(self):
        # rho 1/16, n 2^22, delta .7467: m = 38, eps = (38.5)^7 n^2 / (3 rho^1.5 |F|) = 2^-106.72; the batch of 1,122 evaluations (vadcop_final)
        # costs log2(1122) = 10.13 bits: 96.6 bits (not the 104.7 of a multiplier of the four folding rounds)
        c = plan.commit_bits(self.VG)
        self.assertAlmostEqual(c["bits"], 96.59, delta=0.05)
        self.assertEqual(c["m"], 38)
        self.assertEqual(c["batch"], 1122)

    def test_the_batch_is_the_evaluation_map_not_the_rounds(self):
        one = dict(self.VG, evMap=[{}])
        self.assertAlmostEqual(plan.commit_bits(one)["bits"] - plan.commit_bits(self.VG)["bits"], math.log2(1122), places=6)

    def test_a_starkinfo_without_an_evaluation_map_is_refused(self):
        for bad in ({k: v for k, v in self.VG.items() if k != "evMap"}, dict(self.VG, evMap=[])):
            with self.assertRaises(ValueError):
                plan.commit_bits(bad)

    def test_a_larger_domain_gives_fewer_bits(self):
        big = dict(self.VG, starkStruct=dict(self.VG["starkStruct"], nBits=22, nBitsExt=26))
        self.assertLess(plan.commit_bits(big)["bits"], plan.commit_bits(self.VG)["bits"])

    def test_a_delta_beyond_the_johnson_bound_is_refused(self):
        bad = dict(self.VG, security={"proximityParameter": 0.76, "proximityGap": 0.0, "regime": "JBR"})
        with self.assertRaises(ValueError):
            plan.commit_bits(bad)

    def test_level_is_the_smaller_of_the_two(self):
        lv = plan.level_bits(self.VG)
        self.assertEqual(lv["level"], min(lv["query"], lv["commit"]))


if __name__ == "__main__":
    unittest.main()
