// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {IComplianceModule} from "./interfaces/IComplianceModule.sol";
import {IERC3643Token, IERC3643Compliance} from "./interfaces/IERC3643.sol";

/// @notice The shared part of the issuer's rule modules: one module serves many compliances, each with its own settings, set by the compliance's owner through callModuleFunction.
abstract contract RuleModule is IComplianceModule {
    mapping(address => bool) public isComplianceBound;
    mapping(address => uint256) private _epoch;

    modifier onlyComplianceCall() {
        require(isComplianceBound[msg.sender], "only bound compliance can call");
        _;
    }

    /// @notice A compliance binds itself.
    function bindCompliance(address compliance) external {
        require(compliance != address(0), "invalid argument - zero address");
        require(!isComplianceBound[compliance], "compliance already bound");
        require(msg.sender == compliance, "only compliance contract can call");
        isComplianceBound[compliance] = true;
        emit ComplianceBound(compliance);
    }

    /// @notice A compliance unbinds itself and every setting it had here is forgotten.
    function unbindCompliance(address compliance) external onlyComplianceCall {
        require(msg.sender == compliance, "only compliance contract can call");
        isComplianceBound[compliance] = false;
        _epoch[compliance]++;
        emit ComplianceUnbound(compliance);
    }

    function moduleTransferAction(address, address, uint256) external virtual onlyComplianceCall {}

    function moduleMintAction(address, uint256) external virtual onlyComplianceCall {}

    function moduleBurnAction(address, uint256) external virtual onlyComplianceCall {}

    function canComplianceBind(address) external pure returns (bool) {
        return true;
    }

    function isPlugAndPlay() external pure returns (bool) {
        return true;
    }

    /// @dev The key of a compliance's settings: it changes when the compliance unbinds, so a later bind starts empty.
    function _scope(address compliance) internal view returns (bytes32) {
        return keccak256(abi.encode(compliance, _epoch[compliance]));
    }

    function _token(address compliance) internal view returns (IERC3643Token) {
        return IERC3643Token(IERC3643Compliance(compliance).getTokenBound());
    }
}

/// @notice A rule on the receiver: a receiver the issuer exempts is not asked, which is how the issuer gate's own redemption check passes.
abstract contract ReceiverRuleModule is RuleModule {
    mapping(bytes32 => mapping(address => bool)) private _exempt;

    event ReceiverExemptSet(address indexed compliance, address indexed wallet, bool exempt);

    /// @notice Exempts a wallet from this rule as a receiver; the issuer reaches it through the compliance's callModuleFunction.
    function setReceiverExempt(address wallet, bool exempt) external onlyComplianceCall {
        _exempt[_scope(msg.sender)][wallet] = exempt;
        emit ReceiverExemptSet(msg.sender, wallet, exempt);
    }

    function isReceiverExempt(address compliance, address wallet) external view returns (bool) {
        return _exempt[_scope(compliance)][wallet];
    }

    /// @dev True when the rule applies to this receiver: a burn has none and an exempt wallet is not asked.
    function _applies(address compliance, address to) internal view returns (bool) {
        return to != address(0) && !_exempt[_scope(compliance)][to];
    }
}
