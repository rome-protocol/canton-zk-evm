#!/usr/bin/env python3
# The tail allowance and the prices it makes: tail.py's figures from the exact distributions, the histograms of the search as their check, and the price of each level in
# guest/mldsa/vectors/mldsa-prices.json is at least the 0 B price + the highest excess the emulator showed + one accelerated permutation + the allowance.
import json, os, sys, unittest

here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, here)
import tail

ROOT = os.path.dirname(os.path.dirname(here))
BASE0 = {44: 23835, 65: 37196, 87: 56608}
EXCESS = {44: 40, 65: 50, 87: 84}  # highest cost found above base0 + 6 gas a word (analyze.py)
PERMUTATION = 16

class TailTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.out = tail.allowance(os.path.join(here, "data"))

    def test_highest_expected_scores(self):
        want = {("rho", 44): 16, ("rho", 65): 25, ("rho", 87): 37, ("ctilde", 44): 26, ("ctilde", 65): 33, ("ctilde", 87): 41}
        for (kind, level), s in want.items():
            self.assertEqual(tail.highest_expected(tail.pmf(kind, level)), s, (kind, level))

    def test_distributions_sum_to_one(self):
        for kind in ("rho", "ctilde"):
            for level in tail.LEVELS:
                self.assertAlmostEqual(sum(tail.pmf(kind, level)), 1.0, places=9)

    def test_allowance(self):
        self.assertEqual({level: v[0] for level, v in self.out.items()}, {44: 15, 65: 25, 87: 35})

    def test_prices(self):
        settings = json.load(open(os.path.join(ROOT, "guest/mldsa/vectors/mldsa-prices.json")))["settings"]
        got = {44: settings["base44"], 65: settings["base65"], 87: settings["base87"]}
        want = {l: BASE0[l] + EXCESS[l] + PERMUTATION + self.out[l][0] for l in BASE0}
        self.assertEqual(want, {44: 23906, 65: 37287, 87: 56743})
        self.assertTrue(all(got[l] >= want[l] for l in want), (got, want))

if __name__ == "__main__":
    unittest.main()
