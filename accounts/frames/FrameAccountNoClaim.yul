// SPDX-License-Identifier: Apache-2.0
// Test-only account for EIP-8141 frame transactions that approves a VERIFY frame with no claim, for tests where an ML-DSA proof frame would change the rule under test.
// Straight-line runtime code: APPROVE(0, 0, FRAMEPARAM(TXPARAM(0x0a), 0x06)), the scope the frame allows. It takes no creation argument.
// Never deployed on a live network. Compile without the optimizer: check-frame-account.sh.
object "FrameAccountNoClaim" {
    code {
        if iszero(eq(codesize(), datasize("FrameAccountNoClaim"))) { revert(0, 0) }
        datacopy(0, dataoffset("runtime"), datasize("runtime"))
        return(0, datasize("runtime"))
    }
    object "runtime" {
        code {
            verbatim_3i_0o(hex"aa", 0, 0,
                verbatim_2i_1o(hex"b3", verbatim_1i_1o(hex"b0", 0x0a), 0x06))
        }
    }
}
