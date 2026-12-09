"""prover/make-input.sh and the builder's reading of its exit code: 1 is the tool's own refusal of a block, 70 is a setup that failed (no toolchain,
a failed clone, build or copy, a lock file that is not the one the tool is meant to be built with). Run: python3 -m unittest discover -s builder/tests"""
import os, shutil, subprocess, sys, tempfile, unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import builder as b

PROVER = HERE.parent.parent / "prover"
GUEST_LOCK = Path("guest/bin/guests/stateless-validator-reth/Cargo.lock")
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"


def lock(*packages):
    """A Cargo.lock holding these (name, version) packages, all from the registry."""
    return "version = 4\n\n" + "".join(f'[[package]]\nname = "{n}"\nversion = "{v}"\nsource = "{REGISTRY}"\n\n' for n, v in packages)


def pinned_sdk():
    for line in (PROVER.parent / "PINS").read_text().splitlines():
        if line.startswith("ZISK_VERSION="):
            return line.split("=", 1)[1].strip().strip('"')
    raise AssertionError("no ZISK_VERSION in PINS")


class Script(unittest.TestCase):
    def tree(self, cargo: bool, tool_exit=None, guest=None, tool=None, requirement=None):
        """A copy of the script in a root of its own, with a stand-in git and (if `cargo`) cargo (it writes its arguments to `cargo.args` in the root), a
        stand-in tool that ends with `tool_exit`, the guest's lock (`guest`) and the tool's lock (`tool`, None for none) and the tool's requirement on the SDK."""
        root = Path(tempfile.mkdtemp())
        self.addCleanup(lambda: shutil.rmtree(root, ignore_errors=True))
        (root / "prover" / "make-input" / "target" / "release").mkdir(parents=True)
        for name in ("make-input.sh", "common.sh", "check-make-input-lock.sh"):
            shutil.copy(PROVER / name, root / "prover" / name)
        shutil.copy(PROVER.parent / "PINS", root / "PINS")
        (root / "state" / "zisk-eth-client" / ".git").mkdir(parents=True)
        sdk = pinned_sdk()
        guest = guest if guest is not None else lock(("alloy-consensus", "2.0.5"), ("alloy-eips", "2.0.5"), ("cc", "1.2.64"))
        (root / GUEST_LOCK).parent.mkdir(parents=True)
        (root / GUEST_LOCK).write_text(guest)
        if tool is not False:
            tool = tool if tool is not None else lock(("alloy-consensus", "2.0.5"), ("alloy-eips", "2.0.5"), ("zisk-sdk", sdk))
            (root / "prover" / "make-input" / "Cargo.lock").write_text(tool)
        requirement = requirement if requirement is not None else f'"={sdk}"'
        (root / "prover" / "make-input" / "Cargo.toml").write_text(f"[dependencies]\nzisk-sdk = {requirement}\n")
        bin = root / "bin"
        bin.mkdir()
        (bin / "git").write_text("#!/bin/sh\nexit 0\n")
        if cargo:
            (bin / "cargo").write_text(f'#!/bin/sh\necho "$@" >> "{root}/cargo.args"\nexit 0\n')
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

    def test_the_tool_is_built_from_its_lock_and_never_updates_it(self):
        root = self.tree(cargo=True, tool_exit=1)
        self.run_script(root)
        args = (root / "cargo.args").read_text().split()
        self.assertEqual(args[0], "build")
        self.assertIn("--locked", args)

    def test_a_lock_the_tool_has_kept_from_an_earlier_script_is_refused_before_any_build(self):
        # What an older make-input.sh left (zisk-eth-client's lock, or one cargo had moved): alloy-consensus is not the guest's version.
        old = lock(("alloy-consensus", "2.0.0"), ("alloy-eips", "2.8.0"), ("zisk-sdk", pinned_sdk()))
        root = self.tree(cargo=True, tool_exit=0, tool=old)
        done = self.run_script(root)
        self.assertEqual(done.returncode, 70, done.stderr)
        self.assertIn("alloy-consensus", done.stderr)
        self.assertIn("alloy-eips", done.stderr)
        self.assertFalse((root / "cargo.args").exists(), "cargo ran")

    def test_no_lock_for_the_tool_is_refused_and_none_is_made(self):
        root = self.tree(cargo=True, tool_exit=0, tool=False)
        done = self.run_script(root)
        self.assertEqual(done.returncode, 70, done.stderr)
        self.assertFalse((root / "prover" / "make-input" / "Cargo.lock").exists())
        self.assertFalse((root / "cargo.args").exists(), "cargo ran")

    def test_the_ones_the_sdks_own_tree_moves_are_allowed_and_nothing_else(self):
        moved = lock(("alloy-consensus", "2.0.5"), ("alloy-eips", "2.0.5"), ("cc", "1.13.0"), ("zisk-sdk", pinned_sdk()))
        self.assertEqual(self.run_script(self.tree(cargo=True, tool_exit=1, tool=moved)).returncode, 1)
        # a second version beside the guest's is allowed; a version that replaces it is not
        beside = lock(("alloy-consensus", "2.0.5"), ("alloy-consensus", "2.8.0"), ("alloy-eips", "2.0.5"), ("zisk-sdk", pinned_sdk()))
        self.assertEqual(self.run_script(self.tree(cargo=True, tool_exit=1, tool=beside)).returncode, 1)
        replaced = lock(("alloy-consensus", "2.8.0"), ("alloy-eips", "2.0.5"), ("zisk-sdk", pinned_sdk()))
        self.assertEqual(self.run_script(self.tree(cargo=True, tool_exit=1, tool=replaced)).returncode, 70)

    def test_the_sdk_is_the_release_in_pins_in_the_requirement_and_in_the_lock(self):
        floating = self.run_script(self.tree(cargo=True, tool_exit=1, requirement=f'"{pinned_sdk()}"'))
        self.assertEqual(floating.returncode, 70, floating.stderr)
        self.assertIn("zisk-sdk", floating.stderr)
        other = lock(("alloy-consensus", "2.0.5"), ("alloy-eips", "2.0.5"), ("zisk-sdk", "1.9.9"))
        done = self.run_script(self.tree(cargo=True, tool_exit=1, tool=other))
        self.assertEqual(done.returncode, 70, done.stderr)
        self.assertIn("zisk-sdk", done.stderr)

    def test_the_lock_in_the_repository_is_tracked_and_agrees_with_the_guests(self):
        root = PROVER.parent
        tracked = subprocess.run(["git", "ls-files", "--error-unmatch", "prover/make-input/Cargo.lock"], cwd=root, capture_output=True, text=True)
        self.assertEqual(tracked.returncode, 0, "prover/make-input/Cargo.lock is not tracked: " + tracked.stderr)
        done = subprocess.run(["bash", str(PROVER / "check-make-input-lock.sh")], capture_output=True, text=True, cwd=root)
        self.assertEqual(done.returncode, 0, done.stderr)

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
