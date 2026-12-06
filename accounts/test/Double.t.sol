// SPDX-License-Identifier: Apache-2.0
pragma solidity ^0.8.28;

import {MldsaDouble} from "./MldsaDouble.sol";
import {MlDsaKat} from "../src/MlDsaKat.sol";

/// The double itself: it answers what the vector file says, and nothing for any other input.
contract DoubleTest is MldsaDouble {
    function _ask(bytes memory input) internal view returns (bool ok, bytes memory ret) {
        (ok, ret) = ML_DSA_65.staticcall(input);
    }

    function test_vectorFileIsThePinnedOne() public {
        string memory json = vm.readFile("../guest/mldsa/vectors/mldsa.json");
        // PINS holds the SHA-256 of the file.
        string memory pins = vm.readFile("PINS");
        string[] memory lines = vm.split(pins, "\n");
        bytes32 pinned;
        for (uint256 i; i < lines.length; ++i) {
            if (vm.contains(lines[i], "MLDSA_VECTORS_SHA256=")) pinned = vm.parseBytes32(string.concat("0x", vm.split(lines[i], "=")[1]));
        }
        assertEq(sha256(bytes(json)), pinned);
    }

    function test_noCodeAtThe13Address_unlistedInputGetsNoData() public {
        assertEq(ML_DSA_65.code.length, 0);
        (bool ok, bytes memory ret) = _ask(hex"1234");
        assertTrue(ok);
        assertEq(ret.length, 0);
        installFileVectors();
        (ok, ret) = _ask(hex"1234");
        assertTrue(ok);
        assertEq(ret.length, 0);
    }

    function test_fileVectorsAnswerAsTheFileSays() public {
        uint256 n = installFileVectors();
        assertGt(n, 20);
        (uint256[] memory addrs, bytes[] memory inputs, bytes[] memory outputs) = fileVectors();
        uint256 valid;
        for (uint256 i; i < addrs.length; ++i) {
            if (addrs[i] != 0x13) continue;
            (bool ok, bytes memory ret) = _ask(inputs[i]);
            assertTrue(ok);
            assertEq(ret, outputs[i], "same word as the file");
            assertEq(ret.length, 32);
            if (uint256(bytes32(ret)) == 1) ++valid;
        }
        assertGt(valid, 5);
    }

    function test_unlistedInputGetsNoDataEvenWhenCloseToAFileVector() public {
        installFileVectors();
        bytes memory valid = MlDsaKat.VALID;
        (bool ok, bytes memory ret) = _ask(valid);
        assertTrue(ok);
        assertEq(uint256(bytes32(ret)), 1);
        (ok, ret) = _ask(bytes.concat(valid, hex"00")); // the same key and signature, a 33-byte message: the file has no vector for it
        
        assertTrue(ok);
        assertEq(ret.length, 0, "unlisted input: no data");
    }

    function test_acceptIsOneExactInput() public {
        bytes memory k = fakeKey("a");
        bytes memory s = fakeSignature("a");
        accept(k, s, hex"01");
        (bool ok, bytes memory ret) = _ask(bytes.concat(k, s, hex"01"));
        assertTrue(ok);
        assertEq(uint256(bytes32(ret)), 1);
        (ok, ret) = _ask(bytes.concat(k, s, hex"02"));
        assertEq(ret.length, 0);
        assertEq(fakeKey("a").length, 1952);
        assertEq(fakeSignature("a").length, 3309);
    }

    function test_katVectorsAreInTheFile() public {
        installFileVectors();
        (bool ok, bytes memory ret) = _ask(MlDsaKat.VALID);
        assertTrue(ok);
        assertEq(uint256(bytes32(ret)), 1);
        (ok, ret) = _ask(MlDsaKat.INVALID);
        assertTrue(ok);
        assertEq(ret.length, 32);
        assertEq(uint256(bytes32(ret)), 0);
    }
}
