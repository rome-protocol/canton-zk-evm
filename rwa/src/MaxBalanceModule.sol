// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {ReceiverRuleModule} from "./RuleModule.sol";

/// @notice Maximum balance per holder: a receipt that would leave the receiving wallet above the issuer's maximum is refused. A holder is a wallet.
contract MaxBalanceModule is ReceiverRuleModule {
    mapping(bytes32 => uint256) private _max;

    event MaxBalanceSet(address indexed compliance, uint256 maxBalance);

    /// @notice The most one wallet may hold; unset is zero and refuses every receipt.
    function setMaxBalance(uint256 maxBalance_) external onlyComplianceCall {
        _max[_scope(msg.sender)] = maxBalance_;
        emit MaxBalanceSet(msg.sender, maxBalance_);
    }

    function maxBalance(address compliance) external view returns (uint256) {
        return _max[_scope(compliance)];
    }

    function moduleCheck(address, address to, uint256 value, address compliance) external view returns (bool) {
        if (!_applies(compliance, to)) return true;
        return _token(compliance).balanceOf(to) + value <= _max[_scope(compliance)];
    }

    function name() external pure returns (string memory) {
        return "MaxBalanceModule";
    }
}
