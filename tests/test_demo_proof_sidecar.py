"""Unit tests of the stand-in sidecar (tests/demo_proof_sidecar.py) and the line builders (tests/demo_proof_lines.py), on the real block-1 and block-2 headers of
prover/fixtures/stark-blake3. Run: python3 -m unittest tests/test_demo_proof_sidecar.py"""
import hashlib, json, os, sys, tempfile, unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import demo_proof_lines as lines
import demo_proof_sidecar as sc

FIX = HERE.parent / "prover" / "fixtures" / "stark-blake3"
CASES = {c["number"]: c for c in json.loads((FIX / "manifest.json").read_text())["cases"]}
VK, RC = "11" * 32, "22" * 32
PVK, PRC = "cd" * 32, "ef" * 32


def stark(block_hash: str, vk=VK, rc=RC) -> bytes:
    return f"STANDIN-STARK {vk} {rc} {block_hash} n1\n".encode()


class StandIn(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        os.environ["FAKE_LOG"] = str(self.dir / "calls")
        self.archive = self.dir / "archive"

    def archived(self, data: bytes) -> str:
        sha = hashlib.sha256(data).hexdigest()
        (self.archive / "leaf" / sha[:2]).mkdir(parents=True, exist_ok=True)
        (self.archive / "leaf" / sha[:2] / sha).write_bytes(data)
        return sha

    def sidecar(self, *keys, archive=True):
        return sc.Sidecar([sc.Key(k) for k in keys], archive_dir=str(self.archive) if archive else None)

    def v3(self, sidecar, number=1, sha=None, data=None, header=None):
        case = CASES[number]
        sha = sha or self.archived(data if data is not None else stark(case["blockHash"]))
        return sidecar.verify3(lines.main(["verify3", sha, header or case["header"], case["txs"]]), 9)

    def expected(self, number=1, vk=VK, rc=RC):
        b = json.loads((FIX / f"block{number}.json").read_text())
        return " ".join(["ok", vk, rc, b["hash"], b["parentHash"], str(b["number"]), b["stateRoot"], str(b["timestamp"]), str(b["gasLimit"]), str(b["gasUsed"]), str(b["txCount"])])

    def test_verify3_answers_like_the_real_sidecar(self):
        self.assertEqual(self.v3(self.sidecar(f"{VK}:{RC}:stark")), self.expected())
        self.assertEqual(self.v3(self.sidecar(f"{VK}:{RC}:stark@2.."), number=2), self.expected(2))

    def test_verify3_refusals(self):
        s = self.sidecar(f"{VK}:{RC}:stark")
        self.assertEqual(self.v3(s, sha="ab" * 32), "no the proof is not available")
        self.assertEqual(self.v3(self.sidecar(f"{VK}:{RC}:stark", archive=False)), "no the proof is not available")
        self.assertEqual(self.v3(s, header=CASES[2]["header"]), "no the header does not hash to the proven block hash")
        self.assertEqual(self.v3(s, data=b"not a proof"), "no the proof does not verify")
        self.assertEqual(self.v3(s, data=stark(CASES[1]["blockHash"], vk="33" * 32)), "no the proof was made by another program or ZisK release")
        self.assertEqual(self.v3(self.sidecar(f"{PVK}:{PRC}:plonk")), "no the proof was made by another program or ZisK release")   # old pins: no STARK key at all
        self.assertEqual(self.v3(self.sidecar(f"{VK}:{RC}:stark@2..")), "no the proof's key is not valid for this block number")
        self.assertEqual(self.v3(self.sidecar(f"{PVK}:{PRC}:plonk@..2", f"{VK}:{RC}:stark@2..")), "no a plain proof is not accepted for a block in a PLONK range")
        self.assertEqual(self.sidecar(f"{VK}:{RC}:stark").verify3("0" * 64 + "x", 9), "no malformed input")
        self.assertEqual(self.sidecar(f"{VK}:{RC}:stark").verify3("ab" * 32 + "x", 9), "no malformed input")

    def test_a_pulled_proof_is_noted(self):
        self.v3(self.sidecar(f"{VK}:{RC}:stark"))
        self.assertIn(" pull ", (self.dir / "calls.proofs").read_text())

    def test_verify2_plonk_in_a_stark_range(self):
        case = CASES[2]
        line = lines.main(["verify2-plonk", PVK, PRC, case["header"], case["txs"]])
        self.assertTrue(self.sidecar(f"{PVK}:{PRC}:plonk").verify2(line).startswith(f"ok {PVK} {PRC} {case['blockHash']} "))
        self.assertEqual(self.sidecar(f"{PVK}:{PRC}:plonk@..2", f"{VK}:{RC}:stark@2..").verify2(line), "no a PLONK proof is not accepted for a block in a STARK range")
        self.assertEqual(self.sidecar(f"{VK}:{RC}:stark@2..").verify2(line), "no a PLONK proof is not accepted for a block in a STARK range")
        self.assertEqual(self.sidecar(f"{PVK}:{PRC}:plonk@..2").verify2(line), "no the proof's key is not valid for this block number")
        self.assertEqual(self.sidecar(f"{VK}:{RC}:plonk").verify2(line), "no the proof was made by another program or ZisK release")
        self.assertEqual(self.sidecar(f"{PVK}:{PRC}:plonk").verify2(line[:-2] + "00"), "no malformed input")

    def test_line_builders(self):
        case = CASES[1]
        line = lines.main(["verify3", "ab" * 32, case["header"], case["txs"]])
        self.assertEqual(line[:64], hashlib.sha256(line[64:].encode()).hexdigest())
        self.assertEqual(lines.main(["header-of", line]).split("\n"), [case["header"], case["txs"]])
        vector = json.loads((HERE.parent / "daml" / "vectors" / "hash-chain-v1.json").read_text())
        seed = vector["seed"]
        self.assertEqual(lines.main(["chain-seed", str(seed["chainId"]), seed["parentHash"]]), seed["result"])
        for link in vector["links"]:
            self.assertEqual(lines.main(["chain-link", link["previous"], link["blockHash"]]), link["result"])


if __name__ == "__main__":
    unittest.main()
