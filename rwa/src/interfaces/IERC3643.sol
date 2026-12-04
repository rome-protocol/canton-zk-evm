// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

// The calls that every ERC-3643 version shares (T-REX 4.1.3 and 5.0.0, Chainlink ACE), as declared here. Nothing is imported from them.

interface IERC3643Token {
    function mint(address to, uint256 amount) external;
    function burn(address from, uint256 amount) external;
    function paused() external view returns (bool);
    function isFrozen(address wallet) external view returns (bool);
    function getFrozenTokens(address wallet) external view returns (uint256);
    function balanceOf(address wallet) external view returns (uint256);
    function totalSupply() external view returns (uint256);
    function decimals() external view returns (uint8);
    function identityRegistry() external view returns (address);
    function compliance() external view returns (address);
}

interface IERC3643IdentityRegistry {
    function isVerified(address wallet) external view returns (bool);
}

interface IERC3643Compliance {
    function canTransfer(address from, address to, uint256 amount) external view returns (bool);
    function getTokenBound() external view returns (address);
}
