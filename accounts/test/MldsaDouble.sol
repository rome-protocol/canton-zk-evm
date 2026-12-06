// SPDX-License-Identifier: Apache-2.0
pragma solidity ^0.8.27;

import {Test} from "forge-std/Test.sol";

/// The code etched at 0x13: answers the 32-byte word set for the exact keccak256 of the whole input, and no data at all for any other input
/// (the way an address with no code answers). vm.mockCall would not do: it matches any call whose data merely starts with the mocked bytes.
contract Mldsa65DoubleCode {
    mapping(bytes32 => uint256) public answers; // slot 0: keccak256(input) => 2 + word, 0 when none
    fallback() external {
        uint256 a = answers[keccak256(msg.data)];
        if (a == 0) return;
        assembly {
            mstore(0, sub(a, 2))
            return(0, 32)
        }
    }
}

/// A test double for the ML-DSA-65 precompile at 0x13, which forge does not have (phase 2 puts it on the chain).
/// - Every input of 0x13 in the core crate's vector file (guest/mldsa/vectors/mldsa.json, SHA-256 in PINS) answers the word the file gives for it.
/// - A test that needs another input to pass (a user operation hash only the test knows) says so with `accept`, one exact input at a time.
/// - Any other input gets no data at all; the contracts under test must refuse that.
/// The double holds no cryptography. What it cannot show (that real signatures verify) is the integration level on the real node.
abstract contract MldsaDouble is Test {
    address internal constant ML_DSA_65 = address(0x13);
    uint256 internal constant PK = 1952;
    uint256 internal constant SIG = 3309;

    /// The vectors of the file: for each one its address (0x12 or 0x13), its input and the 32-byte word the file gives.
    function fileVectors() internal view returns (uint256[] memory addrs, bytes[] memory inputs, bytes[] memory outputs) {
        string memory json = vm.readFile("../guest/mldsa/vectors/mldsa.json");
        uint256 count = abi.decode(vm.parseJson(json, ".vectors[*].gas"), (uint256[])).length;
        addrs = new uint256[](count);
        inputs = new bytes[](count);
        outputs = new bytes[](count);
        for (uint256 i; i < count; ++i) {
            string memory at = string.concat(".vectors[", vm.toString(i), "].");
            addrs[i] = vm.parseUint(vm.parseJsonString(json, string.concat(at, "addr"))) ;
            inputs[i] = vm.parseBytes(string.concat("0x", vm.parseJsonString(json, string.concat(at, "input"))));
            outputs[i] = vm.parseBytes(string.concat("0x", vm.parseJsonString(json, string.concat(at, "output"))));
        }
    }

    function _etch() private {
        if (ML_DSA_65.code.length == 0) vm.etch(ML_DSA_65, type(Mldsa65DoubleCode).runtimeCode);
    }

    function _answer(bytes memory input, uint256 word) private {
        _etch();
        vm.store(ML_DSA_65, keccak256(abi.encode(keccak256(input), uint256(0))), bytes32(2 + word));
    }

    /// Makes 0x13 answer every 0x13 vector of the file, with the word the file gives. Returns how many.
    function installFileVectors() internal returns (uint256 n) {
        (uint256[] memory addrs, bytes[] memory inputs, bytes[] memory outputs) = fileVectors();
        for (uint256 i; i < addrs.length; ++i) {
            if (addrs[i] != 0x13) continue;
            _answer(inputs[i], uint256(bytes32(outputs[i])));
            ++n;
        }
    }

    /// The exact input `publicKey || signature || message` passes (word 1), the one thing a test asks for.
    function accept(bytes memory publicKey, bytes memory signature, bytes memory message) internal {
        _answer(bytes.concat(publicKey, signature, message), 1);
    }

    /// 0x13 answers nothing, as it does before the precompile is active.
    function noPrecompile() internal {
        vm.etch(ML_DSA_65, "");
    }

    /// A public key or signature of the right size from a label (not a real key: only the size and the label matter to the double).
    function fakeBytes(string memory label, uint256 length) internal pure returns (bytes memory out) {
        out = new bytes(length);
        bytes32 h;
        for (uint256 i; i < length; i += 32) {
            h = keccak256(abi.encode(label, i));
            for (uint256 j; j < 32 && i + j < length; ++j) {
                out[i + j] = h[j];
            }
        }
    }

    function fakeKey(string memory label) internal pure returns (bytes memory) {
        return fakeBytes(string.concat("key ", label), PK);
    }

    function fakeSignature(string memory label) internal pure returns (bytes memory) {
        return fakeBytes(string.concat("sig ", label), SIG);
    }
}
