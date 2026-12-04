// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

// The Ostia gateway (gateway/Gateway.sol) and its wrapped token, as the issuer gate calls them.

interface IOstiaGateway {
    function claim(bytes32 id, address token, uint256 amount) external;
    function withdraw(address token, uint256 amount, string calldata party) external;
    function wrapped(address token) external view returns (bool);
}

interface IWrappedToken {
    function balanceOf(address wallet) external view returns (uint256);
    function decimals() external view returns (uint8);
}
