// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {ReceiverRuleModule} from "./RuleModule.sol";

/// @notice Maximum number of holders: a receipt that would make a new wallet a holder above the issuer's maximum is refused. A holder is a wallet with a balance.
contract MaxHoldersModule is ReceiverRuleModule {
    mapping(bytes32 => uint256) private _max;
    mapping(bytes32 => uint256) private _holders;

    event MaxHoldersSet(address indexed compliance, uint256 maxHolders);
    event HoldersSet(address indexed compliance, uint256 holders);

    /// @notice The most wallets that may hold the token; unset is zero and refuses every new holder.
    function setMaxHolders(uint256 maxHolders_) external onlyComplianceCall {
        _max[_scope(msg.sender)] = maxHolders_;
        emit MaxHoldersSet(msg.sender, maxHolders_);
    }

    /// @notice Sets the count when the module is bound to a token that already has holders.
    function setHolders(uint256 holders_) external onlyComplianceCall {
        _holders[_scope(msg.sender)] = holders_;
        emit HoldersSet(msg.sender, holders_);
    }

    function maxHolders(address compliance) external view returns (uint256) {
        return _max[_scope(compliance)];
    }

    function holders(address compliance) external view returns (uint256) {
        return _holders[_scope(compliance)];
    }

    function moduleCheck(address from, address to, uint256 value, address compliance) external view returns (bool) {
        if (!_applies(compliance, to) || value == 0) return true;
        if (_token(compliance).balanceOf(to) > 0) return true;
        if (from != address(0) && _token(compliance).balanceOf(from) == value) return true;
        bytes32 scope = _scope(compliance);
        return _holders[scope] < _max[scope];
    }

    function moduleTransferAction(address from, address to, uint256 value) external override onlyComplianceCall {
        if (from == to || value == 0) return;
        bytes32 scope = _scope(msg.sender);
        if (_token(msg.sender).balanceOf(to) == value) _holders[scope]++;
        if (_token(msg.sender).balanceOf(from) == 0) _decrement(scope);
    }

    function moduleMintAction(address to, uint256 value) external override onlyComplianceCall {
        if (value == 0) return;
        if (_token(msg.sender).balanceOf(to) == value) _holders[_scope(msg.sender)]++;
    }

    function moduleBurnAction(address from, uint256 value) external override onlyComplianceCall {
        if (value == 0) return;
        if (_token(msg.sender).balanceOf(from) == 0) _decrement(_scope(msg.sender));
    }

    function name() external pure returns (string memory) {
        return "MaxHoldersModule";
    }

    function _decrement(bytes32 scope) private {
        if (_holders[scope] > 0) _holders[scope]--;
    }
}
