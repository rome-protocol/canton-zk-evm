"""tests/demo_mldsa.py: the probe's creation code, the vector choice and the call data the ML-DSA switch demo sends."""
import json, sys, unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tests"))
sys.path.insert(0, str(ROOT / "node" / "tests"))
import demo_mldsa
import probe

VECTORS = ROOT / "node" / "stub-mldsa" / "vectors" / "mldsa.json"


class Demo(unittest.TestCase):
    def test_the_creation_code_returns_the_probe_code(self):
        init = demo_mldsa.initcode()
        runtime = probe.code()
        self.assertEqual(init[0], 0x61)                                   # PUSH2 <size>
        self.assertEqual(int.from_bytes(init[1:3], "big"), len(runtime))
        self.assertEqual(init[3:12], bytes.fromhex("80600c6000396000f3"))  # DUP1 PUSH1 12 PUSH1 0 CODECOPY PUSH1 0 RETURN
        self.assertEqual(init[12:], runtime)                              # the code starts where CODECOPY reads (offset 12)

    def test_the_vector_is_chosen_by_address_kind_and_message_size(self):
        for addr, size in ((0x12, 3732 + 32), (0x13, 5261 + 32)):
            for kind, last in (("invalid", "0"), ("valid", "1")):
                v = demo_mldsa.vector(VECTORS, addr, kind, 32)
                self.assertEqual(len(v["input"]) // 2, size)
                self.assertTrue(v["output"].endswith(last))
                self.assertEqual(v["addr"], hex(addr))
                self.assertGreater(v["gas"], 0)

    def test_a_vector_that_is_not_there_is_an_error(self):
        with self.assertRaises(SystemExit):
            demo_mldsa.vector(VECTORS, 0x12, "invalid", 31337)

    def test_the_call_data_is_the_probes(self):
        v = demo_mldsa.vector(VECTORS, 0x13, "invalid", 32)
        cd = demo_mldsa.call(0x13, 1_000_000, v["input"])
        self.assertEqual(cd, probe.calldata(0x13, 1_000_000, bytes.fromhex(v["input"])).hex())

    def test_the_command_line_prints_json(self):
        out = demo_mldsa.main(["vector", str(VECTORS), "0x12", "invalid", "32"])
        self.assertEqual(set(json.loads(out)), {"addr", "input", "output", "gas"})


if __name__ == "__main__":
    unittest.main()
