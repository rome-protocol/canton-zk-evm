// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {RuleModule} from "./RuleModule.sol";

/// @notice Lockup until a date: before it, no holder moves the token out of its wallet, to another holder or to the issuer gate. A mint is not locked.
contract LockupModule is RuleModule {
    mapping(bytes32 => uint256) private _until;

    event LockupUntilSet(address indexed compliance, uint256 until);

    /// @notice The first second a holder may move the token; unset is zero and locks nothing.
    function setLockupUntil(uint256 until) external onlyComplianceCall {
        _until[_scope(msg.sender)] = until;
        emit LockupUntilSet(msg.sender, until);
    }

    function lockupUntil(address compliance) external view returns (uint256) {
        return _until[_scope(compliance)];
    }

    function moduleCheck(address from, address, uint256, address compliance) external view returns (bool) {
        return from == address(0) || block.timestamp >= _until[_scope(compliance)];
    }

    function name() external pure returns (string memory) {
        return "LockupModule";
    }
}
