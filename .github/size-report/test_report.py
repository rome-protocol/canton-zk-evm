"""Tests of report.py: the size counts on a fixture diff, the failure paths, clippy on a generated workspace, and the readers of recorded tool outputs."""
import os
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import report  # noqa: E402

HEAD_ROWS = "| Check | Where | Count |\n|---|---|---|\n"
SIZE_NAMES = ["net added non-test lines", "new non-test files", "new public items", "new dependencies"]


def size_table(*cells):
    return HEAD_ROWS + "".join(f"| {n} | change | {c} |\n" for n, c in zip(SIZE_NAMES, cells))


def git(cwd, *args):
    subprocess.run(["git", "-c", "user.name=fixture", "-c", "user.email=fixture@example.invalid", "-c", "commit.gpgsign=false", *args],
                   cwd=cwd, check=True, capture_output=True)


def put(root, files):
    for path, text in files.items():
        full = os.path.join(root, path)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "w", encoding="utf-8") as f:
            f.write(text)


def commit(root, message, files):
    put(root, files)
    git(root, "add", "-A")
    git(root, "commit", "-q", "-m", message)


def rev(root, name):
    return subprocess.run(["git", "rev-parse", name], cwd=root, check=True, capture_output=True, text=True).stdout.strip()


def table(base):
    with mock.patch.dict(os.environ):
        os.environ.pop("LINT", None)
        return report.table(base)


class Fixture(unittest.TestCase):
    """A temporary repository with a base commit and a head commit, and the working directory inside it (the script runs at the repo root)."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = tmp.name
        git(self.root, "init", "-q")
        old = os.getcwd()
        os.chdir(self.root)
        self.addCleanup(os.chdir, old)


class SizeOfTheChange(Fixture):
    def setUp(self):
        super().setUp()
        commit(self.root, "base", {
            "crate1/Cargo.toml": '[package]\nname = "c1"\n[dependencies]\na = "1"\nv = "1"\n[dev-dependencies]\nm = "1"\n',
            "crate1/src/lib.rs": "pub struct Old;\nfn keep1() {}\nfn keep2() {}\nfn gone1() {}\n",
            "web/package.json": '{"dependencies": {"x": "1"}}\n',
            "old/mv.rs": "pub fn mv() {}\nfn mv2() {}\n",
            "ws/Cargo.toml": "[workspace]\nmembers = []\n",
            "ws/inner.rs": "fn w() {}\n",
            "vendor/vc/Cargo.toml": '[package]\nname = "vc"\n',
            "vendor/vc/src/lib.rs": "fn v() {}\n",
            "mpt/Cargo.toml": '[package]\nname = "mpt"\n',
            "mpt/src/lib.rs": "fn m() {}\n",
            "web/src/blob.js": "\0a\n",
        })
        self.base = rev(self.root, "HEAD")
        os.remove(os.path.join(self.root, "old/mv.rs"))
        commit(self.root, "head", {
            "crate1/Cargo.toml": ('[package]\nname = "c1"\n[dependencies]\na = "1"\nv = "2"\nm = "1"\nn = "1"\n'
                                  "[target.'cfg(unix)'.dependencies]\nt = \"1\"\n"),
            "crate1/src/lib.rs": "fn keep1() {}\nfn keep2() {}\npub fn added() {}\npub(crate) fn hidden() {}\nfn extra1() {}\nfn extra2() {}\nfn extra3() {}\n",
            "crate1/tests/t.rs": "pub fn t() {}\nfn t2() {}\nfn t3() {}\nfn t4() {}\n",
            "web/package.json": '{"dependencies": {"x": "1"}, "devDependencies": {"y": "1"}}\n',
            "web/src/new.ts": "export const a = 1;\nexport function b() {}\nconst c = 3;\n",
            "web/src/x.test.ts": "export const t = 1;\n",
            "renamed/mv.rs": "pub fn mv() {}\nfn mv2() {}\n",
            "ws/inner.rs": "fn w() {}\nfn w2() {}\n",
            "vendor/vc/Cargo.toml": '[package]\nname = "vc"\n[dependencies]\nz = "1"\n',
            "vendor/vc/src/lib.rs": "fn v() {}\npub fn v2() {}\n",
            "mpt/src/lib.rs": "fn m() {}\nfn m2() {}\n",
            "web/src/blob.js": "\0b\n",
            "web2/package.json": '{"dependencies": {"q": "1"}}\n',
            "notes.md": "# notes\n",
            "Cargo.lock": "# lock\n",
        })
        self.head = rev(self.root, "HEAD")

    def test_the_size_rows_are_exact(self):
        # lib.rs +3, new.ts +3, inner.rs +1, mpt +1; the rename adds nothing; one new counted file; pub: +1 -1 +2; dependencies: n, t, y and q in the new manifest; the binary file counts nowhere
        self.assertEqual(table(self.base), size_table(8, 1, 2, 4))

    def test_the_touched_crates_are_exact(self):
        # a virtual manifest and a vendored crate are left out; a file with no manifest above it belongs to no crate
        self.assertEqual(report.crates(self.base), ["crate1", "mpt"])

    def test_a_change_to_the_thresholds_touches_every_listed_crate(self):
        commit(self.root, "thresholds", {".github/size-report/clippy.toml": "too-many-lines-threshold = 60\n"})
        self.assertEqual(report.crates(self.head), sorted(report.R9))

    def test_a_manifest_that_does_not_parse_makes_only_the_dependency_cell_an_error(self):
        commit(self.root, "bad", {"crate1/Cargo.toml": "[package\n"})
        self.assertEqual(table(self.head), size_table(0, 0, 0, "error"))


class FailurePaths(Fixture):
    def setUp(self):
        super().setUp()
        commit(self.root, "base", {"a.rs": "fn a() {}\n"})

    def script(self, base, **env):
        clean = {k: v for k, v in os.environ.items() if k not in ("LINT", "TSC_OUT", "KNIP_OUT", "GITHUB_STEP_SUMMARY")}
        return subprocess.run([sys.executable, os.path.join(HERE, "report.py"), base], capture_output=True, text=True, env=clean | env)

    def test_a_base_that_does_not_resolve_gives_error_cells_and_exit_status_0(self):
        r = self.script("no-such-rev")
        self.assertEqual(r.returncode, 0)
        self.assertEqual(r.stdout, size_table("error", "error", "error", "error"))

    def test_missing_tsc_and_knip_outputs_give_error_cells_and_exit_status_0(self):
        r = self.script("HEAD", LINT="1")
        self.assertEqual(r.returncode, 0)
        explorer = "".join(f"| {n} | explorer | error |\n" for n in ["tsc exactOptionalPropertyTypes", "knip unused files", "knip unused exports", "knip unused dependencies"])
        self.assertEqual(r.stdout, size_table(0, 0, 0, 0) + explorer)

    def test_a_run_with_no_base_argument_exits_with_status_0(self):
        clean = {k: v for k, v in os.environ.items() if k != "GITHUB_STEP_SUMMARY"}
        r = subprocess.run([sys.executable, os.path.join(HERE, "report.py")], capture_output=True, text=True, env=clean)
        self.assertEqual(r.returncode, 0)


def long_fn(name, lines):
    return f"pub fn {name}() {{\n" + "".join(f"    let _x{i} = {i};\n" for i in range(lines - 2)) + "}\n"


def branchy_fn(name, branches):
    return f"pub fn {name}(x: u32) -> u32 {{\n    let mut s = 0;\n" + "".join(f"    if x == {i} {{\n        s += 1;\n    }}\n" for i in range(branches)) + "    s\n}\n"


class Clippy(Fixture):
    def setUp(self):
        super().setUp()
        pkg = lambda n, dep="": f'[package]\nname = "{n}"\nversion = "0.1.0"\nedition = "2021"\n[dependencies]\n{dep}'  # noqa: E731
        put(self.root, {
            "Cargo.toml": '[workspace]\nmembers = ["a", "b"]\nresolver = "2"\n',
            "a/Cargo.toml": pkg("a", 'b = { path = "../b" }\n'),
            "a/src/lib.rs": "mod private {\n    pub fn hidden() {}\n}\n\npub use b::long_b;\n" + long_fn("long_a", 63) + branchy_fn("branchy", 16),
            "b/Cargo.toml": pkg("b"),
            "b/src/lib.rs": long_fn("long_b", 63),
        })
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=self.root, check=True, capture_output=True)

    def test_the_thresholds_apply_to_a_listed_crate_and_never_count_a_sibling(self):
        self.assertEqual(report.clippy("a", True), [1, 1, 1])

    def test_an_unlisted_crate_gets_the_default_thresholds(self):
        self.assertEqual(report.clippy("a", False), [0, 0, 1])

    def test_a_crate_that_does_not_compile_gives_three_error_cells(self):
        put(self.root, {"a/src/lib.rs": "pub fn broken( {\n"})
        self.assertEqual(report.attempt(3, report.clippy, "a", True), ["error"] * 3)


MACHETE = """Analyzing dependencies of crates in guest...
cargo-machete found the following unused dependencies in guest:
zec-reth -- guest/bin/guests/stateless-validator-reth/Cargo.toml:
\talloy-consensus
\talloy-evm
\talloy-primitives
\trevm
libcrux-sha3 -- guest/bin/guests/stateless-validator-reth/vendor/libcrux-sha3/Cargo.toml:
\tlibcrux-platform

If you believe cargo-machete has detected an unused dependency incorrectly,
you can add the dependency to the list of dependencies to ignore in the
`[package.metadata.cargo-machete]` section of the appropriate Cargo.toml.
For example:

[package.metadata.cargo-machete]
ignored = ["prost"]

You can also try running it with the `--with-metadata` flag for better accuracy,
though this may modify your Cargo.lock files.

Done!
"""

TSC = """server/api.ts(325,56): error TS2379: Argument of type '{ ip: string | undefined; captcha: unknown; pagePass: unknown; }' is not assignable to parameter of type 'FaucetCaller' with 'exactOptionalPropertyTypes: true'. Consider adding 'undefined' to the types of the target's properties.
  Types of property 'ip' are incompatible.
    Type 'string | undefined' is not assignable to type 'string'.
      Type 'undefined' is not assignable to type 'string'.
server/api.ts(372,40): error TS2379: Argument of type '{ title: string; limits: { rpcPerMinute: number; } | undefined; }' is not assignable to parameter of type '{ title: string; limits?: { rpcPerMinute?: number; }; }' with 'exactOptionalPropertyTypes: true'. Consider adding 'undefined' to the types of the target's properties.
  Types of property 'limits' are incompatible.
    Type '{ rpcPerMinute: number; } | undefined' is not assignable to type '{ rpcPerMinute?: number; }'.
      Type 'undefined' is not assignable to type '{ rpcPerMinute?: number; }'.
server/db/cli.ts(24,47): error TS2379: Argument of type '{ head: number; width: number | undefined; }' is not assignable to parameter of type '{ head: number; width?: number; }' with 'exactOptionalPropertyTypes: true'. Consider adding 'undefined' to the types of the target's properties.
  Types of property 'width' are incompatible.
    Type 'number | undefined' is not assignable to type 'number'.
      Type 'undefined' is not assignable to type 'number'.
"""

KNIP = ('{"issues":[{"file":"src/orphan.ts","binaries":[],"catalog":[],"catalogReferences":[],"dependencies":[],"devDependencies":[],"duplicates":[],"enumMembers":[],"exports":[],'
        '"files":[{"name":"src/orphan.ts"}],"namespaceMembers":[],"optionalPeerDependencies":[],"subpaths":[],"types":[],"unlisted":[],"unresolved":[]},'
        '{"file":"package.json","binaries":[],"catalog":[],"catalogReferences":[],"dependencies":[{"name":"left-pad","line":1,"col":86,"pos":85}],'
        '"devDependencies":[{"name":"is-odd","line":1,"col":125,"pos":124}],"duplicates":[],"enumMembers":[],"exports":[],"files":[],"namespaceMembers":[],'
        '"optionalPeerDependencies":[],"subpaths":[],"types":[],"unlisted":[],"unresolved":[]},'
        '{"file":"src/lib.ts","binaries":[],"catalog":[],"catalogReferences":[],"dependencies":[],"devDependencies":[],"duplicates":[],"enumMembers":[],'
        '"exports":[{"name":"spare","line":2,"col":14,"pos":36}],"files":[],"namespaceMembers":[],"optionalPeerDependencies":[],"subpaths":[],'
        '"types":[{"name":"Gone","line":3,"col":13,"pos":59}],"unlisted":[],"unresolved":[]}],"suppressed":[]}\n')


class RecordedOutputs(unittest.TestCase):
    def read(self, text):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        path = os.path.join(tmp.name, "out")
        with open(path, "w", encoding="utf-8") as f:
            f.write(text)
        return path

    def test_machete_counts_only_the_block_of_the_crate(self):
        self.assertEqual(report.unused(MACHETE, 1, "guest/bin/guests/stateless-validator-reth"), 4)
        self.assertEqual(report.unused(MACHETE, 1, "guest/bin/guests/stateless-validator-reth/vendor/libcrux-sha3"), 1)
        self.assertEqual(report.unused(MACHETE, 1, "guest/stateless"), 0)

    def test_machete_with_nothing_found_is_zero(self):
        self.assertEqual(report.unused("Analyzing dependencies of crates in mpt...\ncargo-machete didn't find any unused dependencies in mpt. Good job!\nDone!\n", 0, "mpt"), 0)

    def test_machete_with_another_exit_status_or_unreadable_output_is_an_error(self):
        with self.assertRaises(ValueError):
            report.unused(MACHETE, 2, "mpt")
        with self.assertRaises(ValueError):
            report.unused("something else\n", 1, "mpt")

    def test_tsc_counts_error_lines_and_not_continuation_lines(self):
        self.assertEqual(report.tsc(self.read(TSC + "exit=2\n")), 3)

    def test_tsc_with_no_errors_is_zero(self):
        self.assertEqual(report.tsc(self.read("\nexit=0\n")), 0)

    def test_tsc_without_a_status_or_with_a_failure_and_no_error_line_is_an_error(self):
        for text in (TSC, "Cannot find tsconfig\nexit=1\n"):
            with self.assertRaises(ValueError):
                report.tsc(self.read(text))

    def test_knip_counts_files_exports_with_types_and_both_kinds_of_dependency(self):
        self.assertEqual(report.knip(self.read(KNIP)), [1, 2, 2])

    def test_knip_output_that_does_not_parse_is_an_error(self):
        with self.assertRaises(ValueError):
            report.knip(self.read("not json"))


if __name__ == "__main__":
    unittest.main()
