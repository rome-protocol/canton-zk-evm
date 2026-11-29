// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {RuleModule} from "./RuleModule.sol";

/// @notice The issuer's own deny list: a wallet on it neither sends nor receives the token.
contract DenyListModule is RuleModule {
    mapping(bytes32 => mapping(address => bool)) private _denied;

    event DenyListSet(address indexed compliance, address indexed wallet, bool denied);

    function addToDenyList(address[] calldata wallets) external onlyComplianceCall {
        _set(wallets, true);
    }

    function removeFromDenyList(address[] calldata wallets) external onlyComplianceCall {
        _set(wallets, false);
    }

    function isDenied(address compliance, address wallet) external view returns (bool) {
        return _denied[_scope(compliance)][wallet];
    }

    function moduleCheck(address from, address to, uint256, address compliance) external view returns (bool) {
        bytes32 scope = _scope(compliance);
        return !(from != address(0) && _denied[scope][from]) && !(to != address(0) && _denied[scope][to]);
    }

    function name() external pure returns (string memory) {
        return "DenyListModule";
    }

    function _set(address[] calldata wallets, bool denied) private {
        bytes32 scope = _scope(msg.sender);
        for (uint256 i = 0; i < wallets.length; i++) {
            _denied[scope][wallets[i]] = denied;
            emit DenyListSet(msg.sender, wallets[i], denied);
        }
    }
}
