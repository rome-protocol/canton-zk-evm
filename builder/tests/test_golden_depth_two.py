"""A golden record of the live shape at two blocks in flight on one prover: block N+1 is cut while N's Advance is out, N answers, N+1's proof comes
later and its Advance is sent from the step. The record has the calls the Canton fake got, in order, the Advances' chain contracts, and the journal's
lines (event, attempt, outcome, how the head was read), compared with golden/depth2_live_shape.json. Regenerate as golden/README.md says."""
import json, os, sys, unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent))
from test_head_from_commit import Fast

GOLDEN = HERE / "golden" / "depth2_live_shape.json"


class GoldenAtTwo(Fast):
    maxDiff = None

    def record(self, s):
        return {
            "ledger_calls": list(s.ledger.calls),
            "advances": [{"contract": x["commands"][0]["ExerciseCommand"]["contractId"], "command": x["commandId"].rsplit("-", 2)[0]} for x in s.ledger.submitted],
            "commit_reads": [{"path": path, "key": {k: v for k, v in body.items() if k in ("offset", "updateId")}} for path, body in s.ledger.commit_reads],
            "journal": [[x.get("attempt"), x.get("event"), x.get("outcome"), x.get("head_source")] for x in self.lines_in_order(s)],
        }

    def test_the_live_shape_at_two_blocks_in_flight_on_one_prover(self):
        s, p = self.start()
        self.two_blocks(s, p, late=True)
        got = self.record(s)
        if os.environ.get("GOLDEN_REGENERATE") == "1":
            GOLDEN.write_text(json.dumps(got, indent=1, sort_keys=True) + "\n")
            return
        self.assertTrue(GOLDEN.exists(), "no fixture: run with GOLDEN_REGENERATE=1 (golden/README.md)")
        self.assertEqual(got, json.loads(GOLDEN.read_text()))


if __name__ == "__main__":
    unittest.main()
