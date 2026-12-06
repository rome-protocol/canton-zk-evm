import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(__file__))
import probe


def word(n: int) -> bytes:
    return n.to_bytes(32, "big")


class ProbeTest(unittest.TestCase):
    def test_a_precompile_that_answers(self):
        seen = []

        def call(addr, gas, data):
            seen.append((addr, gas, data))
            return True, word(1)

        out, storage = probe.run(probe.code(), probe.calldata(0x13, 123456, b"hello"), call)
        self.assertEqual(seen, [(0x13, 123456, b"hello")])
        self.assertEqual(out, word(1) + word(32) + word(102) + word(1))
        self.assertEqual(storage, {0: 1, 1: 32, 2: 1, 3: 102})

    def test_a_plain_account_answers_with_nothing(self):
        out, storage = probe.run(probe.code(), probe.calldata(0x12, 1000, b"\x07" * 5000), lambda a, g, d: (True, b""))
        self.assertEqual(out, word(1) + word(0) + word(102) + word(0))
        self.assertEqual(storage, {0: 1, 1: 0, 2: 0, 3: 102})

    def test_a_failed_call(self):
        out, _ = probe.run(probe.code(), probe.calldata(0x12, 1, b""), lambda a, g, d: (False, b""))
        self.assertEqual(out, word(0) + word(0) + word(102) + word(0))

    def test_an_empty_input_and_a_long_one(self):
        for data in (b"", bytes(range(256)) * 400):
            got = []
            probe.run(probe.code(), probe.calldata(0x13, 2**63, data), lambda a, g, d: (got.append((a, g, d)) or True, word(0)))
            self.assertEqual(got, [(0x13, 2**63, data)])


if __name__ == "__main__":
    unittest.main()
