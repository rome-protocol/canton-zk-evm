"""network/mldsa-fields.py release-add, release-remove and release-check: the genesis fields of the frame transaction release (the price list of
ostiaMlDsa with the release's entry at T, time87 = T, and ostiaFrames with rule set 1 at T), and release2-add, release2-remove and release2-check: release 2's
(ostiaSlhDsa and the rev-2 entry of ostiaFrames, both at T2). The readers' side (the node's and the guest's own parsers
accept what the tool writes) is tested in node/tests/release_fields.rs and guest/rules/tests/release_fields.rs.
Run: python3 -m unittest discover -s tests -p 'test_mldsa_release_fields.py'"""
import importlib.util, json, re, subprocess, sys, tempfile, unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TOOL = ROOT / "network" / "mldsa-fields.py"
GENESIS = ROOT / "network" / "genesis.json"
LIVE = {"time": 1_796_650_920, "base44": 39168, "base65": 65720, "perWord": 42}   # the settings in force before the release
LIVE_ARGS = ["--time", str(LIVE["time"]), "--base44", "39168", "--base65", "65720", "--per-word", "42"]
T = LIVE["time"] + 3600 * 24 * 14
T2 = T + 3600 * 24 * 14


def run(*args):
    p = subprocess.run([sys.executable, str(TOOL), *map(str, args)], capture_output=True, text=True)
    return p.returncode, p.stdout, p.stderr


def code_values():
    """The release's prices and the verifiers' gas, read from the code and its vector files (never typed here)."""
    prices = json.loads((ROOT / "guest/mldsa/vectors/mldsa-prices.json").read_text())["settings"]
    frames = json.loads((ROOT / "guest/frames/vectors/frames.json").read_text())["settings"]
    release = json.loads((ROOT / "tests/frames/differential/prices-release.json").read_text())
    vectors_rs = (ROOT / "guest/mldsa/src/bin/mldsa-vectors.rs").read_text()
    consts = {m.group(1): int(m.group(2).replace("_", "")) for m in re.finditer(r"^const (\w+): u64 = ([0-9_]+);", vectors_rs, re.M)}
    # release 2's five figures: the head of the SLH-DSA claim vectors (written from the vector tool's constants, the figures' one owner) and the cost measurement's fit for the crate the engines run
    head = json.loads((ROOT / "guest/frames/vectors/claims-slh128s.json").read_text())["settings"]
    fit = json.loads((ROOT / "tests/slhdsa_cost/data/fit.json").read_text())["slh-dsa"]
    return prices, frames, release, consts, head, fit


def set_t(config, t):
    """The release's one moment, set to t in its three places."""
    config["ostiaMlDsa"]["time87"] = t
    config["ostiaMlDsa"]["prices"][0]["time"] = t
    config["ostiaFrames"][0]["time"] = t


class Release(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        self.path = Path(self.dir.name) / "genesis.json"
        self.path.write_text(GENESIS.read_text())
        self.assertEqual(run("add", self.path, *LIVE_ARGS)[0], 0)
        self.live_text = self.path.read_text()   # the chain's genesis as it is before the release: the settings in force, no price list, no rule set

    def doc(self):
        return json.loads(self.path.read_text())

    def release(self, t=T):
        return run("release-add", self.path, "--time", t)

    # What is written

    def test_the_release_writes_the_price_list_time87_and_the_rule_set(self):
        code, out, err = self.release()
        self.assertEqual(code, 0, err)
        prices, frames, _, _, _, _ = code_values()
        config = self.doc()["config"]
        self.assertEqual(config["ostiaMlDsa"], {
            **LIVE, "time87": T, "base87": code_values()[3]["BASE87"],
            "prices": [{"time": T, "base44": prices["base44"], "base65": prices["base65"], "base87": prices["base87"], "perWord": prices["perWord"]}]})
        self.assertEqual(config["ostiaFrames"], [{"rev": 1, "time": T, "mldsa65Gas": frames["mldsa65Gas"], "mldsa87Gas": frames["mldsa87Gas"]}])
        self.assertEqual(json.loads(out), {"time": T})

    def test_the_existing_entry_stays_the_first_entry_and_nothing_else_changes(self):
        self.release()
        got = self.doc()
        for key in ("time87", "base87", "prices"):
            del got["config"]["ostiaMlDsa"][key]
        del got["config"]["ostiaFrames"]
        self.assertEqual(got, json.loads(self.live_text))
        self.assertEqual(list(self.doc()["config"]["ostiaMlDsa"]), ["time", "base44", "base65", "perWord", "time87", "base87", "prices"])
        self.assertEqual(list(self.doc()["config"])[-2:], ["ostiaMlDsa", "ostiaFrames"])

    def test_the_layout_is_the_files(self):
        self.release()
        self.assertEqual(self.path.read_text(), json.dumps(self.doc(), indent=2) + "\n")

    def test_prices_and_gas_are_the_merged_constants(self):
        prices, frames, release, consts, _, _ = code_values()
        self.release()
        entry = self.doc()["config"]["ostiaMlDsa"]["prices"][0]
        rule = self.doc()["config"]["ostiaFrames"][0]
        # the schedule's vector file, the frame vectors' settings, the differential run's release file and the vector tool's constants say the same
        self.assertEqual((prices["base44"], prices["base65"], prices["base87"], prices["perWord"]), (consts["NEW_BASE44"], consts["NEW_BASE65"], consts["NEW_BASE87"], consts["NEW_PER_WORD"]))
        self.assertEqual({k: entry[k] for k in ("base44", "base65", "base87", "perWord")}, release["prices"][0])
        self.assertEqual({k: entry[k] for k in ("base44", "base65", "base87", "perWord")}, {k: frames[k] for k in ("base44", "base65", "base87", "perWord")})
        self.assertEqual((rule["mldsa65Gas"], rule["mldsa87Gas"]), (release["mldsa65Gas"], release["mldsa87Gas"]))
        self.assertEqual((rule["mldsa65Gas"], rule["mldsa87Gas"]), (frames["mldsa65Gas"], frames["mldsa87Gas"]))
        # the first entry's ML-DSA-87 price (never in force: 0x14 starts at T) is today's, the one the differential run and the vector tool use
        self.assertEqual(self.doc()["config"]["ostiaMlDsa"]["base87"], release["base87"])
        self.assertEqual(release["base87"], consts["BASE87"])

    def test_every_time_in_the_release_is_the_one_moment(self):
        self.release()
        config = self.doc()["config"]
        self.assertEqual({config["ostiaMlDsa"]["time87"], config["ostiaMlDsa"]["prices"][0]["time"], config["ostiaFrames"][0]["time"]}, {T})

    # The way back

    def test_remove_gives_back_the_same_bytes(self):
        self.release()
        code, out, err = run("release-remove", self.path)
        self.assertEqual(code, 0, err)
        self.assertEqual(json.loads(out), None)
        self.assertEqual(self.path.read_text(), self.live_text)
        self.assertEqual(run("remove", self.path)[0], 0)
        self.assertEqual(self.path.read_text(), GENESIS.read_text())

    def test_add_then_remove_twice_is_the_same_both_times(self):
        for t in (T, T + 1):
            self.release(t)
            run("release-remove", self.path)
            self.assertEqual(self.path.read_text(), self.live_text)

    def test_remove_refuses_when_there_is_no_release(self):
        code, _, err = run("release-remove", self.path)
        self.assertNotEqual(code, 0)
        self.assertIn("no release", err)
        self.assertEqual(self.path.read_text(), self.live_text)

    def test_remove_refuses_what_the_tool_did_not_write(self):
        self.release()
        for name, edit in {
            "another price": lambda c: c["ostiaMlDsa"]["prices"][0].update(base65=1),
            "another gas": lambda c: c["ostiaFrames"][0].update(mldsa87Gas=1),
            "a second price entry": lambda c: c["ostiaMlDsa"]["prices"].append({**c["ostiaMlDsa"]["prices"][0], "time": T + 1}),
            "a second rule set": lambda c: c["ostiaFrames"].append({**c["ostiaFrames"][0], "rev": 2, "time": T + 1}),
            "time87 apart": lambda c: c["ostiaMlDsa"].update(time87=T + 1),
            "a rule set apart": lambda c: c["ostiaFrames"][0].update(time=T + 1),
            "an extra key": lambda c: c["ostiaFrames"][0].update(extra=1),
            "no rule set": lambda c: c.pop("ostiaFrames"),
            "no price list": lambda c: c["ostiaMlDsa"].pop("prices"),
            "no time87": lambda c: c["ostiaMlDsa"].pop("time87"),
        }.items():
            doc = self.doc()
            edit(doc["config"])
            text = json.dumps(doc, indent=2) + "\n"
            self.path.write_text(text)
            code, _, err = run("release-remove", self.path)
            self.assertNotEqual(code, 0, name)
            self.assertEqual(self.path.read_text(), text, name)
            self.path.write_text(self.live_text)
            self.release()

    def test_the_plain_remove_refuses_a_genesis_with_the_release(self):
        self.release()
        before = self.path.read_text()
        code, _, err = run("remove", self.path)
        self.assertNotEqual(code, 0)
        self.assertIn("release-remove", err)
        self.assertEqual(self.path.read_text(), before)

    # What is refused

    def test_a_time_before_the_existing_entry_is_refused(self):
        for t in (0, LIVE["time"] - 1, LIVE["time"]):   # the price list's times start above the first entry's: T = its time is no later than it
            code, _, err = self.release(t)
            self.assertNotEqual(code, 0, t)
            self.assertIn("ostiaMlDsa.time", err)
            self.assertEqual(self.path.read_text(), self.live_text, t)

    def test_the_first_time_after_the_existing_entry_is_taken(self):
        self.assertEqual(self.release(LIVE["time"] + 1)[0], 0)

    def test_a_time_that_is_not_an_unsigned_64_bit_whole_number_is_refused(self):
        for bad in ("-1", "1.5", "1e3", "abc", str(2**64), "0x10", ""):
            code, _, _ = run("release-add", self.path, "--time", bad)
            self.assertNotEqual(code, 0, bad)
            self.assertEqual(self.path.read_text(), self.live_text, bad)
        self.assertEqual(run("release-add", self.path)[0], 2)   # --time is required

    def test_a_genesis_without_the_existing_entry_is_refused(self):
        self.path.write_text(GENESIS.read_text())
        code, _, err = self.release()
        self.assertNotEqual(code, 0)
        self.assertIn("no ostiaMlDsa", err)
        self.assertEqual(self.path.read_text(), GENESIS.read_text())

    def test_a_second_release_is_refused(self):
        self.release()
        before = self.path.read_text()
        code, _, err = self.release(T + 1)
        self.assertNotEqual(code, 0)
        self.assertIn("already", err)
        self.assertEqual(self.path.read_text(), before)

    def test_an_entry_that_is_not_just_the_four_keys_is_refused(self):
        for name, edit in {
            "time87": lambda c: c["ostiaMlDsa"].update(time87=T),
            "base87": lambda c: c["ostiaMlDsa"].update(base87=1),
            "a price list": lambda c: c["ostiaMlDsa"].update(prices=[]),
            "a rule set": lambda c: c.update(ostiaFrames=[]),
            "a misspelled rule set": lambda c: c.update(ostia_frames=[]),
        }.items():
            doc = json.loads(self.live_text)
            edit(doc["config"])
            text = json.dumps(doc, indent=2) + "\n"
            self.path.write_text(text)
            code, _, err = self.release()
            self.assertNotEqual(code, 0, name)
            self.assertEqual(self.path.read_text(), text, name)

    def test_the_four_keys_in_another_order_are_taken_and_given_back(self):
        # check and the settings reader take the four keys in any order, so the release is added to, checked on and removed from such an entry as well
        doc = self.doc()
        entry = doc["config"]["ostiaMlDsa"]
        doc["config"]["ostiaMlDsa"] = {"base44": entry["base44"], "time": entry["time"], "base65": entry["base65"], "perWord": entry["perWord"]}
        text = json.dumps(doc, indent=2) + "\n"
        self.path.write_text(text)
        self.assertEqual(run("check", self.path, "--present")[0], 0)
        code, out, err = self.release()
        self.assertEqual(code, 0, err)
        self.assertEqual(json.loads(out), {"time": T})
        self.assertEqual(run("release-check", self.path, "--present", "--time", T)[0], 0)
        code, _, err = run("release-remove", self.path)
        self.assertEqual(code, 0, err)
        self.assertEqual(self.path.read_text(), text)
        self.assertEqual(run("remove", self.path)[0], 0)

    def test_a_refused_release_never_leaves_the_file_changed(self):
        doc = self.doc()
        doc["config"]["ostiaMlDsa"] = {"base44": LIVE["base44"], "time": LIVE["time"], "base65": LIVE["base65"], "perWord": LIVE["perWord"]}
        text = json.dumps(doc, indent=2) + "\n"
        self.path.write_text(text)
        for t in (0, LIVE["time"]):
            self.assertNotEqual(self.release(t)[0], 0, t)
            self.assertEqual(self.path.read_text(), text, t)

    # The check reads the release in full: the first entry and T, not only the added parts

    def test_check_refuses_a_release_that_release_add_does_not_write(self):
        for name, edit in {
            "T below the first entry's time": lambda c: set_t(c, 100),
            "T at the first entry's time": lambda c: set_t(c, LIVE["time"]),
            "T negative in all three places": lambda c: set_t(c, -5),
            "T beyond 64 bits": lambda c: set_t(c, 2**64),
            "a first entry price that is text": lambda c: c["ostiaMlDsa"].update(base44="x"),
            "a first entry time that is text": lambda c: c["ostiaMlDsa"].update(time="x"),
            "a first entry price beyond 64 bits": lambda c: c["ostiaMlDsa"].update(perWord=2**64),
            "a release price written as a float": lambda c: c["ostiaMlDsa"]["prices"][0].update(base87=float(c["ostiaMlDsa"]["prices"][0]["base87"])),
            "the price of ML-DSA-87 before the release written as a float": lambda c: c["ostiaMlDsa"].update(base87=float(c["ostiaMlDsa"]["base87"])),
            "the rule set's revision written as true": lambda c: c["ostiaFrames"][0].update(rev=True),
            "a verifier gas written in exponent form": lambda c: c["ostiaFrames"][0].update(mldsa65Gas=3.77e4),
            "the price list's time written as a float": lambda c: c["ostiaMlDsa"]["prices"][0].update(time=float(c["ostiaMlDsa"]["prices"][0]["time"])),
            "the rule set's time written as a float": lambda c: c["ostiaFrames"][0].update(time=float(c["ostiaFrames"][0]["time"])),
        }.items():
            doc = json.loads(self.live_text)
            doc["config"]["ostiaMlDsa"], doc["config"]["ostiaFrames"] = self.released()
            edit(doc["config"])
            text = json.dumps(doc, indent=2) + "\n"
            self.path.write_text(text)
            for cmd in (("release-check", self.path, "--present"), ("release-remove", self.path)):
                code, _, err = run(*cmd)
                self.assertNotEqual(code, 0, f"{name}: {cmd[0]}")
                self.assertTrue(err.startswith("mldsa-fields:"), f"{name}: {err}")
            self.assertEqual(self.path.read_text(), text, name)

    def released(self):
        """ostiaMlDsa and ostiaFrames of the genesis as release-add writes them for T (read back from the tool)."""
        self.path.write_text(self.live_text)
        self.assertEqual(self.release()[0], 0)
        config = self.doc()["config"]
        return config["ostiaMlDsa"], config["ostiaFrames"]

    def test_a_file_that_is_not_a_genesis_is_refused(self):
        for text in ("not json", "[]", "{}"):
            self.path.write_text(text)
            self.assertNotEqual(self.release()[0], 0, text)
            self.assertNotEqual(run("release-remove", self.path)[0], 0, text)
            self.assertNotEqual(run("release-check", self.path)[0], 0, text)

    def test_the_mode_of_the_file_is_kept(self):
        for mode in (0o644, 0o600):
            self.path.chmod(mode)
            self.release()
            self.assertEqual(self.path.stat().st_mode & 0o777, mode)
            run("release-remove", self.path)
            self.assertEqual(self.path.stat().st_mode & 0o777, mode)

    # The check

    def test_check_without_and_with_the_release(self):
        code, out, err = run("release-check", self.path)
        self.assertEqual(code, 0, err)
        self.assertEqual(json.loads(out), None)
        self.assertEqual(run("release-check", self.path, "--absent")[0], 0)
        self.assertNotEqual(run("release-check", self.path, "--present")[0], 0)
        self.release()
        code, out, err = run("release-check", self.path, "--present", "--time", T)
        self.assertEqual(code, 0, err)
        self.assertEqual(json.loads(out), {"time": T})
        self.assertNotEqual(run("release-check", self.path, "--absent")[0], 0)
        code, _, err = run("release-check", self.path, "--time", T + 1)
        self.assertNotEqual(code, 0)
        self.assertIn("expected", err)

    def test_check_against_a_base_allows_only_the_release(self):
        base = Path(self.dir.name) / "base.json"
        base.write_text(self.live_text)
        self.release()
        self.assertEqual(run("release-check", self.path, "--present", "--base", base)[0], 0)
        doc = self.doc()
        doc["config"]["shanghaiTime"] = 1
        self.path.write_text(json.dumps(doc, indent=2) + "\n")
        code, _, err = run("release-check", self.path, "--base", base)
        self.assertNotEqual(code, 0)
        self.assertIn("differs", err)
        base.write_text(self.path.read_text())
        code, _, err = run("release-check", self.path, "--base", base)
        self.assertNotEqual(code, 0)
        self.assertIn("base", err)

    def test_the_four_key_check_names_the_release_tool_for_a_release_genesis(self):
        self.release()
        code, _, err = run("check", self.path)
        self.assertNotEqual(code, 0)
        self.assertIn("release-check", err)


class Release2(unittest.TestCase):
    """Release 2 on a genesis that holds release 1 at T."""

    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        self.path = Path(self.dir.name) / "genesis.json"
        self.path.write_text(GENESIS.read_text())
        self.assertEqual(run("add", self.path, *LIVE_ARGS)[0], 0)
        self.assertEqual(run("release-add", self.path, "--time", T)[0], 0)
        self.one_text = self.path.read_text()   # release 1 only

    def doc(self):
        return json.loads(self.path.read_text())

    def release2(self, t2=T2):
        return run("release2-add", self.path, "--time", t2)

    def put(self, doc):
        text = json.dumps(doc, indent=2) + "\n"
        self.path.write_text(text)
        return text

    def edited(self, edit):
        """Release 2 added, then one hand edit of the config, written back; the text."""
        self.path.write_text(self.one_text)
        self.assertEqual(self.release2()[0], 0)
        doc = self.doc()
        edit(doc["config"])
        return self.put(doc)

    # What is written

    def test_release2_writes_the_two_fields_at_one_time(self):
        code, out, err = self.release2()
        self.assertEqual(code, 0, err)
        self.assertEqual(json.loads(out), {"time": T2})
        *_, head, _ = code_values()
        config = self.doc()["config"]
        self.assertEqual(config["ostiaSlhDsa"], {"time": T2, **{k: head["ostiaSlhDsa"][k] for k in ("base128s", "base192s", "base256s", "perWord")}})
        self.assertEqual(config["ostiaFrames"][1], {"rev": 2, "time": T2, "verifiers": head["verifiers"]})
        self.assertEqual(config["ostiaFrames"][0], {"rev": 1, "time": T, "mldsa65Gas": head["verifiers"]["0x7713"], "mldsa87Gas": head["verifiers"]["0x7714"]})
        self.assertEqual(list(config)[-2:], ["ostiaFrames", "ostiaSlhDsa"])
        self.assertEqual(self.path.read_text(), json.dumps(self.doc(), indent=2) + "\n")

    def test_the_figures_are_the_vector_tools_and_held_to_the_cost_measurement(self):
        self.release2()
        *_, head, fit = code_values()
        slh, rule = self.doc()["config"]["ostiaSlhDsa"], self.doc()["config"]["ostiaFrames"][1]
        self.assertEqual({k: v for k, v in slh.items() if k != "time"}, {k: v for k, v in head["ostiaSlhDsa"].items() if k != "time"})
        self.assertEqual(rule["verifiers"], head["verifiers"])
        # 0x7713 and 0x7714 carry rule set 1's gas
        self.assertEqual((rule["verifiers"]["0x7713"], rule["verifiers"]["0x7714"]), (code_values()[1]["mldsa65Gas"], code_values()[1]["mldsa87Gas"]))
        # each base is at least the set's base in the fit, a word costs what the fit says, and 0x7715's gas is at least the fit's
        for k in ("base128s", "base192s", "base256s"):
            self.assertGreaterEqual(slh[k], fit[k], k)
        self.assertEqual(slh["perWord"], fit["perWord"])
        self.assertGreaterEqual(rule["verifiers"]["0x7715"], fit["G"])

    def test_release_1_is_untouched(self):
        self.release2()
        got = self.doc()
        del got["config"]["ostiaSlhDsa"]
        del got["config"]["ostiaFrames"][1]
        self.assertEqual(json.dumps(got, indent=2) + "\n", self.one_text)

    # The way back

    def test_remove_gives_back_release_1_bytes_and_then_the_genesis_as_before(self):
        for t2 in (T2, T2 + 1):
            self.release2(t2)
            code, out, err = run("release2-remove", self.path)
            self.assertEqual(code, 0, err)
            self.assertEqual(json.loads(out), None)
            self.assertEqual(self.path.read_text(), self.one_text)
        self.assertEqual(run("release-remove", self.path)[0], 0)

    def test_remove_refuses_a_genesis_without_release_2(self):
        code, _, err = run("release2-remove", self.path)
        self.assertNotEqual(code, 0)
        self.assertIn("no release 2", err)
        self.assertEqual(self.path.read_text(), self.one_text)

    def test_release_1_remove_refuses_a_genesis_that_holds_release_2(self):
        self.release2()
        before = self.path.read_text()
        code, _, err = run("release-remove", self.path)
        self.assertNotEqual(code, 0)
        self.assertIn("release2-remove", err)
        self.assertEqual(self.path.read_text(), before)
        self.assertEqual(run("remove", self.path)[0] != 0, True)
        self.assertEqual(self.path.read_text(), before)

    # What is refused

    def test_a_t2_not_above_t_is_refused(self):
        for t2 in (0, LIVE["time"], T - 1, T):
            code, _, err = self.release2(t2)
            self.assertNotEqual(code, 0, t2)
            self.assertIn("T2", err)
            self.assertEqual(self.path.read_text(), self.one_text, t2)
        self.assertEqual(self.release2(T + 1)[0], 0)

    def test_a_t2_that_is_not_an_unsigned_64_bit_whole_number_is_refused(self):
        for bad in ("-1", "1.5", "1e3", "abc", str(2**64), "0x10", ""):
            self.assertNotEqual(run("release2-add", self.path, "--time", bad)[0], 0, bad)
            self.assertEqual(self.path.read_text(), self.one_text, bad)
        self.assertEqual(run("release2-add", self.path)[0], 2)   # --time is required

    def test_a_genesis_without_release_1_is_refused(self):
        live = Path(self.dir.name) / "live.json"
        live.write_text(GENESIS.read_text())
        run("add", live, *LIVE_ARGS)
        before = live.read_text()
        code, _, err = run("release2-add", live, "--time", T2)
        self.assertNotEqual(code, 0)
        self.assertIn("no release", err)
        self.assertEqual(live.read_text(), before)
        live.write_text(GENESIS.read_text())
        self.assertNotEqual(run("release2-add", live, "--time", T2)[0], 0)

    def test_a_genesis_with_release_2_or_a_part_of_it_is_refused(self):
        self.release2()
        for text in (self.path.read_text(),
                     self.edited(lambda c: c.pop("ostiaSlhDsa")),
                     self.edited(lambda c: c["ostiaFrames"].pop())):
            self.path.write_text(text)
            code, _, err = self.release2(T2 + 1)
            self.assertNotEqual(code, 0)
            self.assertEqual(self.path.read_text(), text)

    # Release 2 is read in full: one T2, the figures, the gas, the shape

    def test_check_and_remove_refuse_what_release2_add_does_not_write(self):
        edits = {
            "T2 apart in ostiaSlhDsa": lambda c: c["ostiaSlhDsa"].update(time=T2 + 1),
            "T2 apart in the entry": lambda c: c["ostiaFrames"][1].update(time=T2 + 1),
            "T2 at T in both": lambda c: (c["ostiaSlhDsa"].update(time=T), c["ostiaFrames"][1].update(time=T)),
            "T2 below T in both": lambda c: (c["ostiaSlhDsa"].update(time=T - 1), c["ostiaFrames"][1].update(time=T - 1)),
            "T2 beyond 64 bits in both": lambda c: (c["ostiaSlhDsa"].update(time=2**64), c["ostiaFrames"][1].update(time=2**64)),
            "T2 written as a float": lambda c: c["ostiaSlhDsa"].update(time=float(T2)),
            "T2 written as a float in both": lambda c: (c["ostiaSlhDsa"].update(time=float(T2)), c["ostiaFrames"][1].update(time=float(T2))),
            "a changed base128s": lambda c: c["ostiaSlhDsa"].update(base128s=c["ostiaSlhDsa"]["base128s"] + 1),
            "a changed base192s": lambda c: c["ostiaSlhDsa"].update(base192s=1),
            "a changed base256s": lambda c: c["ostiaSlhDsa"].update(base256s=1),
            "a changed perWord": lambda c: c["ostiaSlhDsa"].update(perWord=1),
            "a base written as a float": lambda c: c["ostiaSlhDsa"].update(base128s=float(c["ostiaSlhDsa"]["base128s"])),
            "another key in ostiaSlhDsa": lambda c: c["ostiaSlhDsa"].update(extra=1),
            "a changed 0x7715 gas": lambda c: c["ostiaFrames"][1]["verifiers"].update({"0x7715": 1_000_000}),
            "a changed 0x7713 gas": lambda c: c["ostiaFrames"][1]["verifiers"].update({"0x7713": 1_000_000}),
            "a gas written as a float": lambda c: c["ostiaFrames"][1]["verifiers"].update({"0x7715": float(c["ostiaFrames"][1]["verifiers"]["0x7715"])}),
            "0x7714 left out": lambda c: c["ostiaFrames"][1]["verifiers"].pop("0x7714"),
            "another verifier key spelling": lambda c: c["ostiaFrames"][1]["verifiers"].update({"0x07715": c["ostiaFrames"][1]["verifiers"].pop("0x7715")}),
            "the entry's revision 3": lambda c: c["ostiaFrames"][1].update(rev=3),
            "another key in the entry": lambda c: c["ostiaFrames"][1].update(extra=1),
            "a third entry": lambda c: c["ostiaFrames"].append({**c["ostiaFrames"][1], "rev": 3, "time": T2 + 1}),
            "ostiaSlhDsa only": lambda c: c["ostiaFrames"].pop(),
            "the entry only": lambda c: c.pop("ostiaSlhDsa"),
            "ostiaSlhDsa that is not an object": lambda c: c.update(ostiaSlhDsa=[]),
            "a misspelled ostia_slh_dsa": lambda c: c.update(ostia_slh_dsa=c.pop("ostiaSlhDsa")),
        }
        for name, edit in edits.items():
            text = self.edited(edit)
            for cmd in (("release2-check", self.path), ("release2-remove", self.path)):
                code, _, err = run(*cmd)
                self.assertNotEqual(code, 0, f"{name}: {cmd[0]}")
                self.assertTrue(err.startswith("mldsa-fields:"), f"{name}: {err}")
            self.assertEqual(self.path.read_text(), text, name)

    def test_a_misspelled_ostia_slh_dsa_alone_is_refused(self):
        doc = self.doc()
        doc["config"]["ostiaSlhdsa"] = {**code_values()[4]["ostiaSlhDsa"], "time": T2}
        text = self.put(doc)
        for cmd in (("release2-check", self.path), ("release2-add", self.path, "--time", T2 + 1)):
            code, _, err = run(*cmd)
            self.assertNotEqual(code, 0, cmd[0])
            self.assertTrue(err.startswith("mldsa-fields:"), f"{cmd[0]}: {err}")
        self.assertEqual(self.path.read_text(), text)

    def test_release_2_without_release_1_is_refused(self):
        self.release2()
        doc = self.doc()
        for k in ("time87", "base87", "prices"):
            del doc["config"]["ostiaMlDsa"][k]
        self.put(doc)
        self.assertNotEqual(run("release2-check", self.path)[0], 0)

    def test_the_release_1_tools_read_release_1_through_release_2(self):
        self.release2()
        code, out, err = run("release-check", self.path, "--present", "--time", T)
        self.assertEqual(code, 0, err)
        self.assertEqual(json.loads(out), {"time": T})
        spec = importlib.util.spec_from_file_location("mldsa_fields", TOOL)
        fields = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(fields)
        self.assertEqual(fields.release_time(self.doc()), T)

    def test_release_1_check_refuses_a_second_entry_that_is_not_release_2s(self):
        for name, edit in {
            "a changed figure": lambda c: c["ostiaSlhDsa"].update(base256s=1),
            "a changed gas": lambda c: c["ostiaFrames"][1]["verifiers"].update({"0x7715": 1}),
            "T2 apart": lambda c: c["ostiaFrames"][1].update(time=T2 + 1),
            "no ostiaSlhDsa": lambda c: c.pop("ostiaSlhDsa"),
            "a revision 3 entry": lambda c: c["ostiaFrames"][1].update(rev=3),
        }.items():
            self.edited(edit)
            code, _, err = run("release-check", self.path)
            self.assertNotEqual(code, 0, name)
            self.assertTrue(err.startswith("mldsa-fields:"), f"{name}: {err}")
        # a lone ostiaSlhDsa is not read by release 1's check; release 2's check refuses it
        self.path.write_text(self.one_text)
        doc = self.doc()
        doc["config"]["ostiaSlhDsa"] = {**code_values()[4]["ostiaSlhDsa"], "time": T2}
        self.put(doc)
        self.assertEqual(run("release-check", self.path, "--present")[0], 0)
        self.assertNotEqual(run("release2-check", self.path)[0], 0)
        self.assertNotEqual(run("release-remove", self.path)[0], 0)

    # The check

    def test_check_without_and_with_release_2(self):
        code, out, err = run("release2-check", self.path)
        self.assertEqual(code, 0, err)
        self.assertEqual(json.loads(out), None)
        self.assertEqual(run("release2-check", self.path, "--absent")[0], 0)
        self.assertNotEqual(run("release2-check", self.path, "--present")[0], 0)
        self.release2()
        code, out, err = run("release2-check", self.path, "--present", "--time", T2)
        self.assertEqual(code, 0, err)
        self.assertEqual(json.loads(out), {"time": T2})
        self.assertNotEqual(run("release2-check", self.path, "--absent")[0], 0)
        code, _, err = run("release2-check", self.path, "--time", T2 + 1)
        self.assertNotEqual(code, 0)
        self.assertIn("expected", err)

    def test_check_against_a_base_allows_only_release_2(self):
        base = Path(self.dir.name) / "base.json"
        base.write_text(self.one_text)
        self.release2()
        self.assertEqual(run("release2-check", self.path, "--present", "--base", base)[0], 0)
        doc = self.doc()
        doc["config"]["shanghaiTime"] = 1
        self.put(doc)
        code, _, err = run("release2-check", self.path, "--base", base)
        self.assertNotEqual(code, 0)
        self.assertIn("differs", err)
        base.write_text(self.edited(lambda c: None))
        code, _, err = run("release2-check", self.path, "--base", base)
        self.assertNotEqual(code, 0)
        self.assertIn("base", err)


if __name__ == "__main__":
    unittest.main()
