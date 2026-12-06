"""The free inputs the checkpointer passes to every fold, from the real `zk-fold` program against fold/vectors/acc-v1.json. Runs where ZK_FOLD_BIN names the built
program (the fold workflow); skipped elsewhere."""
import hashlib, json, os, sys, unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import freeinputs as fi

VECTORS = json.loads((HERE.parents[1] / "fold/vectors/acc-v1.json").read_text())


@unittest.skipUnless(os.environ.get("ZK_FOLD_BIN"), "ZK_FOLD_BIN is not set")
class Real(unittest.TestCase):
    def test_every_prefix_of_the_eight_test_leaves_gives_the_vectors_last_fold(self):
        leaves = [hashlib.sha256(f"ostia-fold-acc-v1 leaf {i}".encode()).hexdigest() for i in range(1, 9)]
        plan = next(p for p in VECTORS["plans"] if p["shape"] == "chain" and p["count"] == 8)["folds"]
        free = fi.FreeInputs([os.environ["ZK_FOLD_BIN"]])
        for m in range(2, 9):
            f = plan[m - 2]
            self.assertEqual(free(leaves[:m]), (",".join(f["freeInputsA"]), ",".join(f["freeInputsB"])), f"fold {m - 1}")


if __name__ == "__main__":
    unittest.main()
