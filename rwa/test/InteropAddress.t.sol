// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {Test} from "forge-std/Test.sol";
import {InteroperableAddress} from "oz7786/utils/draft-InteroperableAddress.sol";
import {InteropAddress} from "../src/InteropAddress.sol";

contract InteropAddressHarness {
    function format(uint256 chainId, address addr) external pure returns (bytes memory) {
        return InteropAddress.formatEvm(chainId, addr);
    }

    function parse(bytes calldata data) external pure returns (uint256 chainId, address addr) {
        return InteropAddress.parseEvm(data);
    }
}

// Our EVM-only ERC-7930 encoding is the one OpenZeppelin 5.7.0 ships, and it takes no other form of the same address.
contract InteropAddressTest is Test {
    InteropAddressHarness internal h = new InteropAddressHarness();
    address internal constant ADDR = address(0x1234567890123456789012345678901234567890);

    function test_formatIsOpenZeppelinsEncoding() public view {
        assertEq(h.format(770101, ADDR), InteroperableAddress.formatEvmV1(770101, ADDR));
        assertEq(h.format(11155111, ADDR), InteroperableAddress.formatEvmV1(11155111, ADDR));
        assertEq(h.format(1, ADDR), InteroperableAddress.formatEvmV1(1, ADDR));
        assertEq(h.format(256, ADDR), InteroperableAddress.formatEvmV1(256, ADDR));
    }

    function testFuzz_formatAndParseMatchOpenZeppelin(uint256 chainId, address addr) public view {
        chainId = bound(chainId, 1, type(uint256).max);
        bytes memory ours = h.format(chainId, addr);
        assertEq(ours, InteroperableAddress.formatEvmV1(chainId, addr));
        (uint256 c, address a) = h.parse(ours);
        assertEq(c, chainId);
        assertEq(a, addr);
    }

    function test_sepoliaBytes() public view {
        assertEq(h.format(11155111, ADDR), bytes.concat(hex"0001000003aa36a714", abi.encodePacked(ADDR)));
    }

    function test_formatRefusesChainZero() public {
        vm.expectRevert("bad chain");
        h.format(0, ADDR);
    }

    function test_parseRefusesOtherForms() public {
        bytes memory ok = InteroperableAddress.formatEvmV1(770101, ADDR);
        // a wrong version, a wrong chain type
        _refuses(bytes.concat(hex"0002", _cut(ok, 2)));
        _refuses(bytes.concat(hex"00010001", _cut(ok, 4)));
        // trailing bytes, truncated, empty
        _refuses(bytes.concat(ok, hex"00"));
        _refuses(_head(ok, ok.length - 1));
        _refuses("");
        // a chain reference with a leading zero is not the canonical form of the same chain
        _refuses(bytes.concat(hex"000100000400", hex"0bc035", hex"14", abi.encodePacked(ADDR)));
        // an empty chain reference, a chain reference longer than 32 bytes
        _refuses(bytes.concat(hex"0001000000", hex"14", abi.encodePacked(ADDR)));
        _refuses(bytes.concat(hex"0001000021", bytes32(uint256(1)), hex"01", hex"14", abi.encodePacked(ADDR)));
        // an address that is not 20 bytes, or no address
        _refuses(bytes.concat(hex"00010000030bc035", hex"13", _head(abi.encodePacked(ADDR), 19)));
        _refuses(hex"00010000030bc03500");
        // a chain reference alone
        _refuses(InteroperableAddress.formatEvmV1(770101));
    }

    function _refuses(bytes memory data) internal {
        vm.expectRevert("bad address");
        h.parse(data);
    }

    function _cut(bytes memory data, uint256 from) internal pure returns (bytes memory out) {
        out = new bytes(data.length - from);
        for (uint256 i = 0; i < out.length; i++) out[i] = data[from + i];
    }

    function _head(bytes memory data, uint256 n) internal pure returns (bytes memory out) {
        out = new bytes(n);
        for (uint256 i = 0; i < n; i++) out[i] = data[i];
    }
}
