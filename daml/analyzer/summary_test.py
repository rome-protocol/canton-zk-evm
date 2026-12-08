#!/usr/bin/env python3
"""Tests for summary.py: run with `python3 -I daml/analyzer/summary_test.py`."""
import json
import os
import subprocess
import sys
import tempfile
import unittest

SUMMARY = os.path.join(os.path.dirname(os.path.abspath(__file__)), "summary.py")


def run(reports):
    with tempfile.TemporaryDirectory() as d:
        for name, doc in reports.items():
            with open(os.path.join(d, name + ".json"), "w") as fh:
                json.dump(doc, fh)
        p = subprocess.run([sys.executable, "-I", SUMMARY, d], capture_output=True, text=True)
        return p.returncode, p.stdout


class Summary(unittest.TestCase):
    def test_one_row_per_dar_with_the_targets(self):
        rc, out = run({"a": {"analyzedPackage": {"name": "pkg-a", "version": "1.0.0"},
                             "summary": {"totalInteractions": 3, "byType": {"Fetch": 1, "Exercise": 2}, "byTargetPackage": {"other": 3}}}})
        self.assertEqual(rc, 0)
        self.assertIn("| pkg-a | 1.0.0 | 3 | Exercise 2, Fetch 1 | other 3 |", out)

    def test_a_package_with_no_interactions_says_none(self):
        rc, out = run({"a": {"analyzedPackage": {"name": "p", "version": "0.1.0"}, "summary": {"totalInteractions": 0, "byType": {}, "byTargetPackage": {}}}})
        self.assertEqual(rc, 0)
        self.assertIn("| p | 0.1.0 | 0 | none | none |", out)

    def test_no_report_fails(self):
        self.assertEqual(run({})[0], 1)


if __name__ == "__main__":
    unittest.main()
