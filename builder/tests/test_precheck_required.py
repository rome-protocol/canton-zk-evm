"""The builder does not start without its pre-check once the chain's genesis carries the release (the price list of ostiaMlDsa, or ostiaFrames): there the
pre-check, not gas, is what bounds a block's proving work (README.md, "Pre-check"). A genesis without them starts as it always did. "The release is present" is
network/mldsa-fields.py's own notion (its release_time), read through the module, not a second copy of the rule.
Run: python3 -m unittest discover -s builder/tests"""
import importlib.util, json, os, sys, unittest
from unittest import mock
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent))
import builder as b
import test_builder as tb
import test_precheck_wiring as tw
from fakes import tx

ALICE = tb.ALICE
ROOT = HERE.parent.parent
LIVE = {"time": 1_796_650_920, "base44": 39168, "base65": 65720, "perWord": 42}   # the settings in force before the release
T = LIVE["time"] + 3600 * 24 * 14

spec = importlib.util.spec_from_file_location("mldsa_fields", ROOT / "network" / "mldsa-fields.py")
fields = importlib.util.module_from_spec(spec)
spec.loader.exec_module(fields)


def genesis(release=False, live=True, **config) -> dict:
    """A genesis document: the live ML-DSA settings (when `live`), the release at T (when `release`, written by the tool's own release_entries), and `config`."""
    doc = {"config": {"chainId": 7, **config}}
    if live:
        doc["config"][fields.KEY] = dict(LIVE)
    if release:
        added, frames = fields.release_entries(T)
        doc["config"][fields.KEY].update(added)
        doc["config"][fields.FRAMES] = frames
    return doc


class Start(tw.Checked, tb.Case):
    run_main = tb.CommandLine.run_main
    assert_failure = tb.CommandLine.assert_failure

    def with_genesis(self, doc, checked=False):
        s = self.setup({ALICE: [tx(ALICE, 0)]})
        Path(s.cfg.genesis).write_text(json.dumps(doc))
        if checked:
            self.checked(s)
        return s

    def precheck_args(self, s):
        return ["--precheck", "--ziskemu", s.cfg.precheck.emu.cmd, "--guest-elf", s.cfg.precheck.emu.elf]

    def no_block_was_built(self, s):
        self.assertEqual([m for m, _ in s.reth.ws_calls if m == "testing_buildBlockV1"], [])

    def test_the_release_in_the_genesis_and_no_precheck_is_refused_at_start_with_a_reason(self):
        s = self.with_genesis(genesis(release=True))
        self.assert_failure(self.run_main(s), "--precheck", "ostiaFrames", "ostiaMlDsa.prices")
        self.no_block_was_built(s)

    def test_the_release_in_the_genesis_with_the_precheck_starts(self):
        s = self.with_genesis(genesis(release=True), checked=True)
        code, out = self.run_main(s, *self.precheck_args(s))
        self.assertEqual((code, out["committed"]), (0, True), out)

    def test_the_setting_that_turns_the_precheck_on_is_the_switch_too(self):
        s = self.with_genesis(genesis(release=True), checked=True)
        with mock.patch.dict(os.environ, {"CZE_PRECHECK": "1", "CZE_ZISKEMU": s.cfg.precheck.emu.cmd, "CZE_GUEST_ELF": s.cfg.precheck.emu.elf}):
            code, out = self.run_main(s)
        self.assertEqual((code, out["committed"]), (0, True), out)

    def test_a_genesis_with_only_a_part_of_the_release_is_refused_too(self):
        for name, doc in (("ostiaFrames", genesis(ostiaFrames=[{"rev": 1, "time": T, "mldsa65Gas": 37800, "mldsa87Gas": 57300}])),
                          ("ostiaMlDsa.prices", genesis(release=True))):
            if name == "ostiaMlDsa.prices":
                del doc["config"][fields.FRAMES]
            with self.subTest(name):
                s = self.with_genesis(doc)
                self.assert_failure(self.run_main(s), "--precheck")
                self.no_block_was_built(s)

    def test_a_genesis_without_the_release_starts_with_no_precheck_as_today(self):
        for name, doc in (("the live settings only", genesis()), ("no settings", genesis(live=False)), ("no config at all", {})):
            with self.subTest(name):
                s = self.with_genesis(doc)
                code, out = self.run_main(s)
                self.assertEqual((code, out["committed"]), (0, True), out)

    def test_the_start_check_is_the_tools_notion_of_a_release(self):
        for release in (True, False):
            self.assertEqual(b.release_in_genesis(self.write(genesis(release=release))), release)

    def write(self, doc) -> str:
        s = self.setup({})
        path = Path(s.dir) / "g.json"
        path.write_text(json.dumps(doc))
        return str(path)


if __name__ == "__main__":
    unittest.main()
