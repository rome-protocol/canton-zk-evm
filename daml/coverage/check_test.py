#!/usr/bin/env python3
"""Tests for check.py: run with `python3 -I daml/coverage/check_test.py`."""
import os
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
CHECK = os.path.join(HERE, "check.py")

SRC = """module M.Mod where

import DA.Foo

-- a comment at the top level
template Alpha
  with
    p : Party
  where
    signatory p
    choice Go : ()
      controller p
      do pure ()

    nonconsuming choice Peek : Int
      controller p
      do pure 1

helper : Int
helper = 1

template Beta with
    p : Party
  where
    signatory p
    preconsuming choice Stop : ()
      controller p
      do pure ()
"""

OUT = """Modules internal to this package:
- Internal templates
  2 defined
  2 (100.0%) created
  internal templates never created: @TN@
@TL@- Internal template choices
  6 defined
  3 ( 50.0%) exercised
  internal template choices never exercised: @CN@
@CL@Modules external to this package:
- External templates
  0 defined
"""


def output(templates=(), choices=()):
    return (OUT.replace("@TN@", str(len(templates))).replace("@TL@", "".join(f"    {t}\n" for t in templates))
            .replace("@CN@", str(len(choices))).replace("@CL@", "".join(f"    {c}\n" for c in choices)))


def run(src, out, baseline, *flags):
    with tempfile.TemporaryDirectory() as d:
        os.mkdir(os.path.join(d, "src"))
        open(os.path.join(d, "src", "M.daml"), "w").write(src)
        o = os.path.join(d, "out.txt"); open(o, "w").write(out)
        b = os.path.join(d, "base.covered")
        if baseline is not None:
            open(b, "w").write(baseline)
        p = subprocess.run([sys.executable, "-I", CHECK, "pkg", o, b, os.path.join(d, "src"), *flags], capture_output=True, text=True)
        written = open(b).read() if os.path.exists(b) else None
        return p.returncode, p.stdout + p.stderr, written


ALL = "M.Mod:Alpha:Go\nM.Mod:Alpha:Peek\nM.Mod:Alpha:Archive\nM.Mod:Beta:Stop\nM.Mod:Beta:Archive\n"


class Check(unittest.TestCase):
    def test_reads_the_choices_the_source_defines(self):
        rc, out, written = run(SRC, output(choices=["M.Mod:Alpha:Archive", "M.Mod:Beta:Archive"]), None, "--write-baseline")
        self.assertEqual(rc, 0)
        self.assertEqual(written, "M.Mod:Alpha:Go\nM.Mod:Alpha:Peek\nM.Mod:Beta:Stop\n")
        self.assertIn("choices 3 of 5 exercised", out)

    def test_a_choice_that_loses_its_tests_fails(self):
        rc, out, _ = run(SRC, output(choices=["M.Mod:Alpha:Peek"]), ALL)
        self.assertEqual(rc, 1)
        self.assertIn("FAIL: M.Mod:Alpha:Peek had tests", out)

    def test_a_new_choice_without_a_test_does_not_fail(self):
        rc, _, _ = run(SRC + "\ntemplate Gamma with\n    p : Party\n  where\n    signatory p\n    choice New : ()\n      controller p\n      do pure ()\n",
                       output(choices=["M.Mod:Gamma:New", "M.Mod:Gamma:Archive"]), ALL)
        self.assertEqual(rc, 0)

    def test_a_removed_choice_does_not_fail(self):
        rc, _, _ = run(SRC, output(), ALL + "M.Mod:Alpha:Gone\n")
        self.assertEqual(rc, 0)

    def test_test_modules_in_the_output_are_not_counted(self):
        rc, out, _ = run(SRC, output(choices=["M.ModTest:Fake:Archive"]), ALL)
        self.assertEqual(rc, 0)
        self.assertIn("choices 5 of 5 exercised", out)

    def test_output_without_coverage_fails(self):
        self.assertEqual(run(SRC, "tests failed\n", ALL)[0], 1)


if __name__ == "__main__":
    unittest.main()
