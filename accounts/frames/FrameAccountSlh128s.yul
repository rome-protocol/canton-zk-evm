// SPDX-License-Identifier: Apache-2.0
// Test-only account for EIP-8141 frame transactions: approves a VERIFY frame on an SLH-DSA-SHA2-128s claim (HASCLAIM at 0x7715).
// Straight-line runtime code: APPROVE(0, 0, FRAMEPARAM(TXPARAM(0x0a), 0x06) * HASCLAIM(0x7715, keyHash, TXPARAM(0x08))).
// A claim that does not hold makes the scope 0 and APPROVE reverts, so there is no branch. solc has no names for these opcodes: verbatim carries them (APPROVE 0xaa, TXPARAM 0xb0, FRAMEPARAM 0xb3, HASCLAIM 0xb4).
// The creation takes one 32-byte argument, the key hash (keccak256 of the SLH-DSA-SHA2-128s public key), and writes it into the runtime code as the PUSH32 operand at byte 4.
// Compile without the optimizer (it would add a DUP and a STOP): check-frame-account.sh.
object "FrameAccountSlh128s" {
    code {
        if iszero(eq(codesize(), add(datasize("FrameAccountSlh128s"), 32))) { revert(0, 0) }
        datacopy(0, dataoffset("runtime"), datasize("runtime"))
        codecopy(0x80, datasize("FrameAccountSlh128s"), 32)
        mstore(4, mload(0x80))
        return(0, datasize("runtime"))
    }
    object "runtime" {
        code {
            verbatim_3i_0o(hex"aa", 0, 0,
                mul(
                    verbatim_2i_1o(hex"b3", verbatim_1i_1o(hex"b0", 0x0a), 0x06),
                    verbatim_3i_1o(
                        hex"b4",
                        0x7715,
                        0x1111111111111111111111111111111111111111111111111111111111111111, // placeholder: the creation argument replaces it
                        verbatim_1i_1o(hex"b0", 0x08))))
        }
    }
}
