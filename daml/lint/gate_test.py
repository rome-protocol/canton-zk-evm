#!/usr/bin/env python3
"""Tests for gate.py: run with `python3 -I daml/lint/gate_test.py`."""
import json, os, subprocess, sys, tempfile, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
GATE = os.path.join(HERE, "gate.py")


def finding(rule, severity, file, message, line=1):
    return {"detector": rule, "severity": severity, "file": file, "line": line, "column": 1, "message": message, "evidence": ""}


def sarif_of(findings):
    return {"runs": [{"tool": {"driver": {"name": "daml-lint"}}, "results": [
        {"ruleId": f["detector"], "level": "error" if f["severity"] == "HIGH" else "warning",
         "message": {"text": f["message"]},
         "locations": [{"physicalLocation": {"artifactLocation": {"uri": f["file"]}, "region": {"startLine": f["line"]}}}]}
        for f in findings]}]}


def run(findings, suppressions, extra=()):
    with tempfile.TemporaryDirectory() as d:
        paths = {}
        for name, doc in (("findings", {"findings": findings}), ("supp", suppressions), ("in", sarif_of(findings))):
            paths[name] = os.path.join(d, name + ".json")
            with open(paths[name], "w") as fh:
                json.dump(doc, fh)
        out = os.path.join(d, "out.sarif")
        p = subprocess.run([sys.executable, "-I", GATE, paths["findings"], paths["supp"], "--sarif-in", paths["in"], "--sarif-out", out, *extra],
                           capture_output=True, text=True)
        sarif = json.load(open(out)) if os.path.exists(out) else None
        return p.returncode, p.stdout + p.stderr, sarif


S = lambda rule, file, contains, reason="a reason": {"rule": rule, "file": file, "message_contains": contains, "reason": reason}
H = finding("unguarded-division", "HIGH", "a.daml", "Unguarded division by 'n' in function 'f'.")


class Gate(unittest.TestCase):
    def test_unsuppressed_high_fails(self):
        rc, out, _ = run([H], [])
        self.assertEqual(rc, 1)
        self.assertIn("a.daml:1", out)

    def test_suppressed_high_passes_and_is_left_out_of_the_sarif(self):
        other = finding("unbounded-fields", "MEDIUM", "a.daml", "Template 'T' has unbounded fields.")
        rc, _, sarif = run([H, other], [S("unguarded-division", "a.daml", "function 'f'", "n is never zero")])
        self.assertEqual(rc, 0)
        self.assertEqual([r["ruleId"] for r in sarif["runs"][0]["results"]], ["unbounded-fields"])

    def test_a_suppression_for_another_file_or_function_does_not_apply(self):
        self.assertEqual(run([H], [S("unguarded-division", "b.daml", "function 'f'")])[0], 1)
        self.assertEqual(run([H], [S("unguarded-division", "a.daml", "function 'g'")])[0], 1)
        self.assertEqual(run([H], [S("missing-positive-amount", "a.daml", "function 'f'")])[0], 1)

    def test_medium_and_low_do_not_fail(self):
        m = finding("unbounded-fields", "MEDIUM", "a.daml", "Template 'T' has unbounded fields.")
        rc, _, sarif = run([m], [])
        self.assertEqual(rc, 0)
        self.assertEqual(len(sarif["runs"][0]["results"]), 1)

    def test_critical_fails(self):
        self.assertEqual(run([finding("x", "CRITICAL", "a.daml", "m")], [])[0], 1)

    def test_a_suppression_that_matches_nothing_fails(self):
        rc, out, _ = run([], [S("unguarded-division", "a.daml", "function 'f'")])
        self.assertEqual(rc, 1)
        self.assertIn("matches no finding", out)

    def test_a_suppression_needs_a_reason(self):
        self.assertEqual(run([H], [S("unguarded-division", "a.daml", "function 'f'", "")])[0], 1)

    def test_a_parse_error_fails(self):
        with tempfile.TemporaryDirectory() as d:
            f = os.path.join(d, "f.json"); s = os.path.join(d, "s.json")
            json.dump({"findings": [], "parseErrors": ["a.daml: bad"]}, open(f, "w")); json.dump([], open(s, "w"))
            p = subprocess.run([sys.executable, "-I", GATE, f, s], capture_output=True, text=True)
            self.assertEqual(p.returncode, 1)
            self.assertIn("could not be parsed", p.stdout + p.stderr)


if __name__ == "__main__":
    unittest.main()
