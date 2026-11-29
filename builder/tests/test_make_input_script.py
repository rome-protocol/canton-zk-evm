"""prover/make-input.sh and the builder's reading of its exit code: 1 is the tool's own refusal of a block, 70 is a setup that failed (no toolchain,
a failed clone, build or copy). Run: python3 -m unittest discover -s builder/tests"""
import os, shutil, subprocess, sys, tempfile, unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import builder as b

PROVER = HERE.parent.parent / "prover"


class Script(unittest.TestCase):
    def tree(self, cargo: bool, tool_exit=None):
        """A copy of the script in a root of its own, with a stand-in git and (if `cargo`) cargo, and a stand-in tool that ends with `tool_exit`."""
        root = Path(tempfile.mkdtemp())
        self.addCleanup(lambda: shutil.rmtree(root, ignore_errors=True))
        (root / "prover" / "make-input" / "target" / "release").mkdir(parents=True)
        for name in ("make-input.sh", "common.sh"):
            shutil.copy(PROVER / name, root / "prover" / name)
        shutil.copy(PROVER.parent / "PINS", root / "PINS")
        (root / "state" / "zisk-eth-client" / ".git").mkdir(parents=True)
        (root / "prover" / "make-input" / "Cargo.lock").write_text("")
        bin = root / "bin"
        bin.mkdir()
        (bin / "git").write_text("#!/bin/sh\nexit 0\n")
        if cargo:
            (bin / "cargo").write_text("#!/bin/sh\nexit 0\n")
        if tool_exit is not None:
            tool = root / "prover" / "make-input" / "target" / "release" / "cze-make-input"
            tool.write_text(f"#!/bin/sh\necho 'the tool says no' >&2\nexit {tool_exit}\n")
            tool.chmod(0o755)
        for f in bin.iterdir():
            f.chmod(0o755)
        return root

    def run_script(self, root: Path):
        home = root / "home"
        home.mkdir()
        env = {"PATH": f"{root / 'bin'}:/usr/bin:/bin", "HOME": str(home)}
        return subprocess.run(["bash", str(root / "prover" / "make-input.sh"), "a", "b", "c", "d"], capture_output=True, text=True, env=env)

    def test_a_host_without_cargo_ends_with_70_and_says_so(self):
        if shutil.which("cargo", path="/usr/bin:/bin"):
            self.skipTest("cargo is in /usr/bin")
        done = self.run_script(self.tree(cargo=False))
        self.assertEqual(done.returncode, 70, done.stderr)
        self.assertIn("setup failed", done.stderr)

    def test_a_tool_that_was_not_built_ends_with_70(self):
        done = self.run_script(self.tree(cargo=True))
        self.assertEqual(done.returncode, 70, done.stderr)

    def test_the_tools_own_refusal_keeps_its_exit_code(self):
        done = self.run_script(self.tree(cargo=True, tool_exit=1))
        self.assertEqual(done.returncode, 1)
        self.assertIn("the tool says no", done.stderr)

    def test_the_builder_reads_70_as_a_broken_tool_and_1_as_a_verdict(self):
        root = self.tree(cargo=False)
        if shutil.which("cargo", path="/usr/bin:/bin"):
            self.skipTest("cargo is in /usr/bin")
        env = {"PATH": f"{root / 'bin'}:/usr/bin:/bin", "HOME": str(root)}
        old = dict(os.environ)
        os.environ.clear(); os.environ.update(env)
        self.addCleanup(lambda: (os.environ.clear(), os.environ.update(old)))
        with self.assertRaises(b.InputToolUnavailable):
            b.run(str(root / "prover" / "make-input.sh"), "a", "b", "c", "d")


if __name__ == "__main__":
    unittest.main()
