// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

/// @notice The ERC-7930 version 1 address of an EVM account, in its one canonical form, so that an address can be compared as bytes.
library InteropAddress {
    function formatEvm(uint256 chainId, address addr) internal pure returns (bytes memory) {
        require(chainId != 0, "bad chain");
        uint256 length;
        for (uint256 v = chainId; v != 0; v >>= 8) ++length;
        bytes memory ref = new bytes(length);
        for (uint256 i = 0; i < length; i++) ref[length - 1 - i] = bytes1(uint8(chainId >> (8 * i)));
        return abi.encodePacked(bytes2(0x0001), bytes2(0x0000), uint8(length), ref, uint8(20), addr);
    }

    function parseEvm(bytes calldata data) internal pure returns (uint256 chainId, address addr) {
        require(data.length >= 8 && bytes2(data[0:2]) == 0x0001 && bytes2(data[2:4]) == 0x0000, "bad address");
        uint256 length = uint8(data[4]);
        require(length != 0 && length <= 32 && data.length == 6 + length + 20 && data[5] != 0 && uint8(data[5 + length]) == 20, "bad address");
        for (uint256 i = 0; i < length; i++) chainId = (chainId << 8) | uint8(data[5 + i]);
        addr = address(bytes20(data[6 + length:]));
    }
}
