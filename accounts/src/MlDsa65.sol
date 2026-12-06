// SPDX-License-Identifier: Apache-2.0
pragma solidity 0.8.28;

import {MlDsaKat} from "./MlDsaKat.sol";

/// ML-DSA-65 at precompile 0x13 (EIP-8355 layout): input is public key (1,952 B) || signature (3,309 B) || message, empty context.
/// A check passes only if the call succeeds, returns exactly 32 bytes, and the word is 1. A call to an address with no code succeeds with no data
/// (before the precompile is active, in forge), so the size is always checked and a stale buffer is never read.
library MlDsa65 {
    address internal constant PRECOMPILE = address(0x13);
    uint256 internal constant PUBLIC_KEY_LENGTH = 1952;
    uint256 internal constant SIGNATURE_LENGTH = 3309;

    error KnownAnswerFailed();
    error BadKeyLength();
    error WriteFailed();

    /// The key is the code of `keyPointer` after its first byte (see `write`). A pointer with any other code length fails the check.
    function verify(address keyPointer, bytes calldata signature, bytes memory message) internal view returns (bool) {
        if (signature.length != SIGNATURE_LENGTH || keyPointer.code.length != PUBLIC_KEY_LENGTH + 1) return false;
        bytes memory key = new bytes(PUBLIC_KEY_LENGTH);
        assembly ("memory-safe") {
            extcodecopy(keyPointer, add(key, 32), 1, 1952)
        }
        (bool good, uint256 word) = _call(bytes.concat(key, signature, message));
        return good && word == 1;
    }

    /// Writes `key` as the code of a new contract, behind one STOP byte so it cannot run, and returns its address (SSTORE2).
    function write(bytes calldata key) internal returns (address pointer) {
        if (key.length != PUBLIC_KEY_LENGTH) revert BadKeyLength();
        // PUSH2 1953; DUP1; PUSH1 10; RETURNDATASIZE (0); CODECOPY; RETURNDATASIZE (0); RETURN. Then the code: 0x00 || key.
        bytes memory code = bytes.concat(hex"6107a180600a3d393df3", hex"00", key);
        assembly ("memory-safe") {
            pointer := create(0, add(code, 32), mload(code))
        }
        if (pointer == address(0)) revert WriteFailed();
    }

    /// The same, for a key in memory.
    function writeMemory(bytes memory key) internal returns (address pointer) {
        if (key.length != PUBLIC_KEY_LENGTH) revert BadKeyLength();
        bytes memory code = bytes.concat(hex"6107a180600a3d393df3", hex"00", key);
        assembly ("memory-safe") {
            pointer := create(0, add(code, 32), mload(code))
        }
        if (pointer == address(0)) revert WriteFailed();
    }

    /// Deploy-time known-answer check: the built-in valid vector must answer 1 and the built-in invalid one 0, each with 32 bytes.
    /// Otherwise the contract cannot be deployed (the precompile is missing, or answers something else).
    function knownAnswerCheck() internal view {
        (bool good, uint256 word) = _call(MlDsaKat.VALID);
        if (!good || word != 1) revert KnownAnswerFailed();
        (good, word) = _call(MlDsaKat.INVALID);
        if (!good || word != 0) revert KnownAnswerFailed();
    }

    function _call(bytes memory input) private view returns (bool good, uint256 word) {
        assembly ("memory-safe") {
            // The answer goes to the scratch space; it is read only when exactly 32 bytes came back.
            let ok := staticcall(gas(), 0x13, add(input, 32), mload(input), 0, 32)
            good := and(ok, eq(returndatasize(), 32))
            word := mload(0)
        }
    }
}
