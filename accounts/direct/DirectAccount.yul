// SPDX-License-Identifier: Apache-2.0
// The account a user signs EIP-8141 frame transactions with: it approves a VERIFY frame only on its own key's claim, and accepts a plain transfer. One template serves every scheme and level.
// The creation code is followed by two arguments, the verifier V (20 bytes, the protocol verifier's address) and KEY (32 bytes, keccak256 of the public key). Both are written into the runtime code as the operands of its
// PUSH20 (at byte 61) and PUSH32 (at byte 28), so the address follows from V and KEY alone. No storage, no call, no create, no log, no admin, no upgrade.
// The runtime, with the opcodes APPROVE 0xaa, TXPARAM 0xb0, FRAMEPARAM 0xb3 and HASCLAIM 0xb4 carried by verbatim (solc has no names for them):
//   if caller() == 0xaa {                               the top-level call of a DEFAULT or VERIFY frame is made by the entry point
//     cur := TXPARAM(0x0a)                              the frame that runs
//     if FRAMEPARAM(cur, 0x02) != 1 { revert }          mode 1 is VERIFY
//     APPROVE(0, 0, FRAMEPARAM(cur, 0x06) * HASCLAIM(V, KEY, TXPARAM(0x08)))   the scope the frame allows, times 1 if the transaction proves this key's claim
//   }
//   if calldatasize() { revert }                        a call with data is not a transfer
//   stop                                                a plain transfer, with or without value
// Compile without the optimizer: check-frame-account.sh.
object "DirectAccount" {
    code {
        if iszero(eq(codesize(), add(datasize("DirectAccount"), 52))) { revert(0, 0) }
        datacopy(0, dataoffset("runtime"), datasize("runtime"))
        codecopy(61, datasize("DirectAccount"), 20)
        codecopy(28, add(datasize("DirectAccount"), 20), 32)
        return(0, datasize("runtime"))
    }
    object "runtime" {
        code {
            if eq(caller(), 0xaa) {
                let cur := verbatim_1i_1o(hex"b0", 0x0a)
                if iszero(eq(verbatim_2i_1o(hex"b3", cur, 0x02), 1)) { revert(0, 0) }
                verbatim_3i_0o(hex"aa", 0, 0,
                    mul(
                        verbatim_2i_1o(hex"b3", cur, 0x06),
                        verbatim_3i_1o(
                            hex"b4",
                            0x1111111111111111111111111111111111111111, // placeholder: the creation argument V replaces it
                            0x2222222222222222222222222222222222222222222222222222222222222222, // placeholder: the creation argument KEY replaces it
                            verbatim_1i_1o(hex"b0", 0x08))))
            }
            if calldatasize() { revert(0, 0) }
            stop()
        }
    }
}
