"""The input tool is given reth's raw block (the reply of debug_getRawBlock), never the JSON of eth_getBlockByNumber: that JSON cannot hold a type 0x06
transaction, so a block that has one could not get its input. The builder writes the reply as block.json (the tool reads it under the same name); the stand-in
tools read the block hash and the transaction hashes from the raw block's own bytes. Run: python3 -m unittest discover -s builder/tests"""
import json, subprocess, sys, unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent))
import builder as b
import test_builder as tb
import test_frames as tf
import test_precheck_wiring as tw
from fakes import HEAD_NUMBER, raw_of, tx

ALICE, BOB = tb.ALICE, tb.BOB
FIRST = HEAD_NUMBER + 1


def block_files(s) -> list:
    return sorted(Path(s.cfg.work_dir).glob("block-*/attempt-*/block.json"))


def full_block_reads(s) -> list:
    """The reads of a block with its transactions as JSON: what could not carry a frame transaction."""
    return [p for m, p in s.reth.ws_calls if m == "eth_getBlockByNumber" and len(p) > 1 and p[1] is True]


class RawBlock(tb.Case):
    def test_the_saved_block_is_the_raw_block_reth_gave_and_the_tool_gets_that_file(self):
        s = self.setup({ALICE: [tx(ALICE, 0)], BOB: [tx(BOB, 0, price=5)]})
        result = self.build(s)
        (path,) = block_files(s)
        self.assertEqual(json.loads(path.read_text()), s.reth.raw_blocks[result["number"]])
        self.assertEqual(full_block_reads(s), [])
        # the stand-in tool read the block hash out of the raw block's header: the prover's input, and so its proof, are for this block
        self.assertEqual((path.parent / "input.bin").read_text().strip(), result["blockHash"])

    def test_a_block_with_a_frame_transaction_gets_its_raw_bytes_to_the_tool(self):
        frame = {**tf.json_frame_tx(sender=BOB), "_raw": tf.BuildWithFrameTransactions.RAW, "_used": 21000}
        s = self.setup({ALICE: [tx(ALICE, 0, price=10**12)], BOB: [frame]})
        result = self.build(s)
        self.assertEqual(result["transactions"][1], frame["hash"])
        (path,) = block_files(s)
        text = json.loads(path.read_text())
        self.assertEqual(text, s.reth.raw_blocks[result["number"]])
        self.assertIn(tf.BuildWithFrameTransactions.RAW[2:], text)   # the type 0x06 bytes are in the file the tool reads
        self.assertEqual(full_block_reads(s), [])
        self.assertEqual((path.parent / "input.bin").read_text().strip(), result["blockHash"])

    def test_the_block_is_read_once_for_the_header_and_the_input(self):
        s = self.setup({ALICE: [tx(ALICE, 0)]})
        self.build(s)
        self.assertEqual([m for m, _ in s.reth.ws_calls].count("debug_getRawBlock"), 1)


class StandIns(unittest.TestCase):
    def test_the_stand_in_reads_the_raw_block_with_the_standard_library_only(self):
        # the stand-in tools run under the system python, which has no websockets (builder.py imports it): -S leaves out site-packages
        s = tb.Setup({ALICE: [tx(ALICE, 0)], BOB: [tx(BOB, 0, price=5)]})
        self.addCleanup(s.close)
        result = b.build_block(s.cfg)
        (path,) = block_files(s)
        out = subprocess.run([sys.executable, "-S", str(HERE / "fake_block.py"), str(path), "hash"], capture_output=True, text=True)
        self.assertEqual((out.returncode, out.stdout.strip()), (0, result["blockHash"]), out.stderr)


class RawBlockInPrecheck(tw.Checked, tb.Case):
    def test_the_precheck_and_the_proof_use_the_raw_block_too(self):
        s = self.checked(self.setup({ALICE: [tx(ALICE, 0)], BOB: [tx(BOB, 0)]}))
        result = self.block(s)
        self.assertTrue(result["committed"])
        self.assertEqual(self.lines(s, "precheck")[0]["verdict"], "ok")
        self.assertEqual(full_block_reads(s), [])
        (path,) = block_files(s)   # the pre-check's files are the ones the proof uses: one input made, from the raw block
        self.assertEqual(json.loads(path.read_text()), s.reth.raw_blocks[result["number"]])


if __name__ == "__main__":
    unittest.main()
