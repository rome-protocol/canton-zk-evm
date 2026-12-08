// SPDX-License-Identifier: Apache-2.0
// Test-only CREATE2 factory for the deploy frame of an EIP-8141 frame transaction: calldata is a 32-byte salt, then the creation code. It returns the address CREATE2 gives (0 if the creation failed).
// Straight-line, no storage, no GAS and no other banned opcode, so it passes the validation trace rules. Compile without the optimizer: check-frame-account.sh.
object "Create2Factory" {
    code {
        datacopy(0, dataoffset("runtime"), datasize("runtime"))
        return(0, datasize("runtime"))
    }
    object "runtime" {
        code {
            let size := sub(calldatasize(), 0x20)
            calldatacopy(0, 0x20, size)
            mstore(0, create2(0, 0, size, calldataload(0)))
            return(0, 0x20)
        }
    }
}
