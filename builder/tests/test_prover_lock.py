"""The prover lock (provers.ProverLock, `--prover-lock`): a flock around each leaf job, off by default; a leaf due during a fold waits for that fold only.
Run: python3 -m unittest discover -s builder/tests"""
import os, subprocess, sys, tempfile, threading, time, unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent))
import builder as b
import provers as pv
from test_provers import BLOCK, FAKE, check_block

FOLD = 0.3   # a fold's hold, long beside the poll, short beside a test
SLACK = 0.1  # scheduling and the poll


class Case(unittest.TestCase):
    def setUp(self):
        self.dir = Path(tempfile.mkdtemp())
        self.addCleanup(lambda: __import__("shutil").rmtree(self.dir, ignore_errors=True))
        os.environ["FAKE_LOG"] = str(self.dir / "fake.log")
        self.addCleanup(os.environ.pop, "FAKE_LOG", None)
        self.input = self.dir / "input.bin"
        self.input.write_text(BLOCK + "\n")
        self.lock_path = self.dir / "prover.lock"
        self.n = 0

    def job(self):
        self.n += 1
        return pv.Job(make_input=None, prove_cmd=FAKE, input_path=self.input, out_dir=self.dir / f"out-{self.n}", check=check_block)

    def pool(self, lock=True, **k):
        return pv.Pool([pv.Prover("gpu0")], timeout=20, lock=pv.ProverLock(self.lock_path, **k) if lock else None)


class Off(Case):
    def test_no_lock_by_default(self):
        self.assertIsNone(pv.Pool([pv.Prover("gpu0")]).lock)
        proved = self.pool(lock=False).prove(self.job())
        self.assertEqual(proved.lock_wait, 0.0)
        self.assertFalse(self.lock_path.exists(), "a pool with no lock made a lock file")

    def test_the_flag_makes_the_lock_and_a_run_without_it_has_none(self):
        text = Path(b.__file__).read_text()
        self.assertIn('"--prover-lock"', text)
        self.assertIn("cfg.prover_lock = ProverLock(args.prover_lock) if args.prover_lock else None", text)


class Hold(Case):
    def test_a_leaf_holds_the_lock_for_its_prove_command_only(self):
        seen = []
        def run(cmd, args, env=None, timeout=None):
            seen.append(subprocess.run([sys.executable, "-c", "import fcntl,sys;f=open(sys.argv[1],'a+');\ntry: fcntl.flock(f,fcntl.LOCK_EX|fcntl.LOCK_NB);print('free')\nexcept OSError: print('held')",
                                        str(self.lock_path)], capture_output=True, text=True).stdout.strip())
            return pv.run_command(cmd, args, env, timeout)
        pool = pv.Pool([pv.Prover("gpu0")], timeout=20, lock=pv.ProverLock(self.lock_path), run=run)
        pool.prove(self.job())
        self.assertEqual(seen, ["held"], "the prove command did not run under the lock")
        with open(self.lock_path, "a+") as f:   # and it is let go after
            import fcntl
            fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)

    def test_the_shadow_never_waits(self):
        lock = pv.ProverLock(self.lock_path)
        with lock.hold():
            pool = self.pool()
            with self.assertRaises(pv.JobError) as caught:
                pool.try_once(pv.Prover("gpu0"), self.job(), self.dir / "shadow-out")
            self.assertEqual(caught.exception.unavailable, "busy")

    def test_a_stuck_holder_ends_the_wait(self):
        with pv.ProverLock(self.lock_path).hold():
            began = time.monotonic()
            with self.assertRaises(pv.JobError) as caught:
                with pv.ProverLock(self.lock_path, wait_max=0.2).hold():
                    pass
            self.assertEqual(caught.exception.unavailable, "busy")
            self.assertLess(time.monotonic() - began, 5)


def fold_loop(lock_path, folds, stop, started):
    """The checkpointer's way: back to back folds, each one a hold of FOLD seconds, none started while a leaf waits."""
    lock = pv.ProverLock(lock_path)
    while not stop.is_set():
        if pv.ProverLock.leaf_waiting(lock_path):
            time.sleep(0.005)
            continue
        with lock.hold():
            started.append(time.monotonic())
            time.sleep(FOLD)
            folds.append(time.monotonic())


class DuringAFold(Case):
    def test_a_leaf_due_during_a_fold_waits_at_most_one_fold(self):
        folds, started, stop = [], [], threading.Event()
        threading.Thread(target=fold_loop, args=(self.lock_path, folds, stop, started), daemon=True).start()
        self.addCleanup(stop.set)
        while not started:
            time.sleep(0.01)
        time.sleep(FOLD / 2)   # the leaf is due in the middle of a fold
        asked = time.monotonic()
        proved = self.pool().prove(self.job())
        waited = proved.lock_wait
        self.assertLessEqual(waited, FOLD + SLACK, f"the leaf waited {waited} s, more than the one fold ({FOLD} s) it met")
        self.assertGreater(waited, 0.05, "the leaf did not wait for the fold that was running")
        self.assertLess(time.monotonic() - asked, FOLD + 5)
        # the next fold started only after the leaf's prove command ended: nothing ran beside it
        later = [t for t in started if t > asked]
        self.assertTrue(all(t >= asked + waited for t in later))

    def test_a_leaf_is_next_when_folds_are_back_to_back(self):
        folds, started, stop = [], [], threading.Event()
        threading.Thread(target=fold_loop, args=(self.lock_path, folds, stop, started), daemon=True).start()
        self.addCleanup(stop.set)
        while len(folds) < 2:
            time.sleep(0.01)
        waits = [self.pool().prove(self.job()).lock_wait for _ in range(3)]
        self.assertTrue(all(w <= FOLD + SLACK for w in waits), waits)

    def test_a_fold_waits_for_a_leaf(self):
        pool = pv.Pool([pv.Prover("gpu0")], timeout=20, lock=pv.ProverLock(self.lock_path))
        os.environ["FAKE_PROVER_SLEEP"] = "0.5"
        self.addCleanup(os.environ.pop, "FAKE_PROVER_SLEEP", None)
        ticket = pool.submit(self.job())
        time.sleep(0.2)
        began = time.monotonic()
        with pv.ProverLock(self.lock_path).hold() as waited:
            pass
        self.assertGreater(waited, 0.15)
        ticket.result()


if __name__ == "__main__":
    unittest.main()
