"""network/mldsa-fields.py: adds, removes and checks the genesis config's ostiaMlDsa (all four keys or none, exact spelling)."""
import json, subprocess, sys, tempfile, unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TOOL = ROOT / "network" / "mldsa-fields.py"
GENESIS = ROOT / "network" / "genesis.json"
SETTINGS = {"time": 1_900_000_000, "base44": 39168, "base65": 65720, "perWord": 42}
ARGS = ["--time", "1900000000", "--base44", "39168", "--base65", "65720", "--per-word", "42"]


def run(*args):
    p = subprocess.run([sys.executable, str(TOOL), *map(str, args)], capture_output=True, text=True)
    return p.returncode, p.stdout, p.stderr


class Fields(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        self.path = Path(self.dir.name) / "genesis.json"
        self.path.write_text(GENESIS.read_text())

    def doc(self):
        return json.loads(self.path.read_text())

    def with_field(self, value):
        g = self.doc()
        g["config"]["ostiaMlDsa"] = value
        self.path.write_text(json.dumps(g, indent=2) + "\n")

    def test_add_writes_the_four_keys_and_changes_nothing_else(self):
        code, out, err = run("add", self.path, *ARGS)
        self.assertEqual(code, 0, err)
        got = self.doc()
        self.assertEqual(got["config"]["ostiaMlDsa"], SETTINGS)
        del got["config"]["ostiaMlDsa"]
        self.assertEqual(got, json.loads(GENESIS.read_text()))

    def test_the_field_is_the_last_key_of_config_and_the_layout_is_the_files(self):
        run("add", self.path, *ARGS)
        self.assertEqual(list(self.doc()["config"])[-1], "ostiaMlDsa")
        self.assertEqual(self.path.read_text(), json.dumps(self.doc(), indent=2) + "\n")

    def test_remove_gives_back_the_same_bytes(self):
        run("add", self.path, *ARGS)
        code, _, err = run("remove", self.path)
        self.assertEqual(code, 0, err)
        self.assertEqual(self.path.read_text(), GENESIS.read_text())

    def test_add_refuses_a_second_field(self):
        run("add", self.path, *ARGS)
        before = self.path.read_text()
        code, _, err = run("add", self.path, *ARGS)
        self.assertNotEqual(code, 0)
        self.assertIn("already", err)
        self.assertEqual(self.path.read_text(), before)

    def test_remove_refuses_when_there_is_none(self):
        code, _, err = run("remove", self.path)
        self.assertNotEqual(code, 0)
        self.assertIn("no ostiaMlDsa", err)

    def test_add_refuses_a_value_that_is_not_an_unsigned_64_bit_whole_number(self):
        for bad in ("-1", "1.5", "1e3", "abc", str(2**64), "0x10", ""):
            args = list(ARGS)
            args[args.index("--base44") + 1] = bad
            before = self.path.read_text()
            code, _, err = run("add", self.path, *args)
            self.assertNotEqual(code, 0, bad)
            self.assertEqual(self.path.read_text(), before, bad)

    def test_add_needs_all_four_values(self):
        for drop in ("--time", "--base44", "--base65", "--per-word"):
            args = list(ARGS)
            i = args.index(drop)
            del args[i:i + 2]
            code, _, _ = run("add", self.path, *args)
            self.assertNotEqual(code, 0, drop)
            self.assertNotIn("ostiaMlDsa", self.path.read_text(), drop)

    def test_check_on_a_genesis_without_the_field(self):
        code, out, err = run("check", self.path)
        self.assertEqual(code, 0, err)
        self.assertEqual(json.loads(out), None)
        self.assertEqual(run("check", self.path, "--absent")[0], 0)
        self.assertNotEqual(run("check", self.path, "--present")[0], 0)

    def test_check_prints_the_settings_and_compares_given_values(self):
        run("add", self.path, *ARGS)
        code, out, err = run("check", self.path, "--present", *ARGS)
        self.assertEqual(code, 0, err)
        self.assertEqual(json.loads(out), SETTINGS)
        self.assertNotEqual(run("check", self.path, "--absent")[0], 0)
        other = list(ARGS)
        other[other.index("--per-word") + 1] = "43"
        code, _, err = run("check", self.path, *other)
        self.assertNotEqual(code, 0)
        self.assertIn("perWord", err)

    def test_check_refuses_a_partial_object_an_unknown_key_and_a_wrong_value(self):
        cases = {
            "missing perWord": {k: v for k, v in SETTINGS.items() if k != "perWord"},
            "unknown key": {**SETTINGS, "extra": 1},
            "spelled per_word": {"time": 1, "base44": 1, "base65": 1, "per_word": 1},
            "a string": {**SETTINGS, "base44": "39168"},
            "a float": {**SETTINGS, "base44": 39168.0},
            "a bool": {**SETTINGS, "base44": True},
            "negative": {**SETTINGS, "time": -1},
            "too big": {**SETTINGS, "time": 2**64},
            "not an object": [1, 2, 3, 4],
            "null": None,
        }
        for name, value in cases.items():
            self.path.write_text(GENESIS.read_text())
            self.with_field(value)
            code, _, err = run("check", self.path)
            self.assertNotEqual(code, 0, name)
            self.assertIn("ostiaMlDsa", err, name)

    def test_check_refuses_a_misspelled_key_in_config(self):
        for key in ("ostiamldsa", "OstiaMlDsa", "ostia_mldsa", "ostiaMLDSA", "ostia-ml-dsa"):
            g = json.loads(GENESIS.read_text())
            g["config"][key] = SETTINGS
            self.path.write_text(json.dumps(g, indent=2) + "\n")
            code, _, err = run("check", self.path)
            self.assertNotEqual(code, 0, key)
            self.assertIn(key, err)

    def test_the_field_must_be_in_config_not_beside_it(self):
        g = json.loads(GENESIS.read_text())
        g["ostiaMlDsa"] = SETTINGS
        self.path.write_text(json.dumps(g, indent=2) + "\n")
        self.assertNotEqual(run("check", self.path)[0], 0)

    def test_check_against_a_base_allows_only_the_field(self):
        base = Path(self.dir.name) / "base.json"
        base.write_text(GENESIS.read_text())
        run("add", self.path, *ARGS)
        self.assertEqual(run("check", self.path, "--present", "--base", base)[0], 0)
        g = self.doc()
        g["config"]["shanghaiTime"] = 1
        self.path.write_text(json.dumps(g, indent=2) + "\n")
        code, _, err = run("check", self.path, "--base", base)
        self.assertNotEqual(code, 0)
        self.assertIn("differs", err)
        g = self.doc()
        g["config"]["shanghaiTime"] = 0
        g["alloc"]["0x" + "11" * 20] = {"balance": "0x1"}
        self.path.write_text(json.dumps(g, indent=2) + "\n")
        self.assertNotEqual(run("check", self.path, "--base", base)[0], 0)

    def test_a_file_that_is_not_a_genesis_is_refused(self):
        self.path.write_text("not json")
        self.assertNotEqual(run("check", self.path)[0], 0)
        self.path.write_text("[]")
        self.assertNotEqual(run("check", self.path)[0], 0)
        self.path.write_text("{}")
        self.assertNotEqual(run("check", self.path)[0], 0)

    def test_add_refuses_when_a_misspelled_key_is_already_in_config(self):
        g = self.doc()
        g["config"]["ostia_mldsa"] = SETTINGS
        self.path.write_text(json.dumps(g, indent=2) + "\n")
        before = self.path.read_text()
        code, _, err = run("add", self.path, *ARGS)
        self.assertNotEqual(code, 0)
        self.assertIn("ostia_mldsa", err)
        self.assertEqual(self.path.read_text(), before)

    def test_add_and_remove_keep_the_file_mode(self):
        for mode in (0o644, 0o600):
            self.path.chmod(mode)
            run("add", self.path, *ARGS)
            self.assertEqual(self.path.stat().st_mode & 0o777, mode)
            run("remove", self.path)
            self.assertEqual(self.path.stat().st_mode & 0o777, mode)

    def test_check_against_a_base_refuses_a_base_that_has_the_field(self):
        run("add", self.path, *ARGS)
        base = Path(self.dir.name) / "base.json"
        base.write_text(self.path.read_text())
        code, _, err = run("check", self.path, "--base", base)
        self.assertNotEqual(code, 0)
        self.assertIn("base", err)

    def test_present_and_absent_together_are_refused_as_arguments(self):
        code, _, err = run("check", self.path, "--present", "--absent")
        self.assertEqual(code, 2)
        self.assertIn("not allowed with", err)

    def test_a_failed_write_leaves_the_file_as_it_was(self):
        before = self.path.read_text()
        code, _, _ = run("add", self.path, "--time", "x", *ARGS[2:])
        self.assertNotEqual(code, 0)
        self.assertEqual(self.path.read_text(), before)


if __name__ == "__main__":
    unittest.main()
