// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {ReceiverRuleModule} from "./RuleModule.sol";
import {IERC3643CountryRegistry} from "./interfaces/IERC3643Country.sol";

/// @notice Country rule: a receiver's country, as the token's identity registry holds it, must be on the allow list, or must not be on the deny list.
contract CountryModule is ReceiverRuleModule {
    mapping(bytes32 => bool) private _allowMode;
    mapping(bytes32 => mapping(uint16 => bool)) private _listed;

    event AllowModeSet(address indexed compliance, bool allowMode);
    event CountryListed(address indexed compliance, uint16 indexed country, bool listed);

    /// @notice True: only the listed countries may receive. False (the default): the listed countries may not.
    function setAllowMode(bool allowMode_) external onlyComplianceCall {
        _allowMode[_scope(msg.sender)] = allowMode_;
        emit AllowModeSet(msg.sender, allowMode_);
    }

    function addCountries(uint16[] calldata countries) external onlyComplianceCall {
        _setListed(countries, true);
    }

    function removeCountries(uint16[] calldata countries) external onlyComplianceCall {
        _setListed(countries, false);
    }

    function allowMode(address compliance) external view returns (bool) {
        return _allowMode[_scope(compliance)];
    }

    function isCountryListed(address compliance, uint16 country) external view returns (bool) {
        return _listed[_scope(compliance)][country];
    }

    /// @notice A receiver passes when its country is allowed; a registry that cannot answer refuses.
    function moduleCheck(address, address to, uint256, address compliance) external view returns (bool) {
        if (!_applies(compliance, to)) return true;
        bytes32 scope = _scope(compliance);
        try IERC3643CountryRegistry(_token(compliance).identityRegistry()).investorCountry(to) returns (uint16 country) {
            return _allowMode[scope] == _listed[scope][country];
        } catch {
            return false;
        }
    }

    function name() external pure returns (string memory) {
        return "CountryModule";
    }

    function _setListed(uint16[] calldata countries, bool listed) private {
        bytes32 scope = _scope(msg.sender);
        for (uint256 i = 0; i < countries.length; i++) {
            _listed[scope][countries[i]] = listed;
            emit CountryListed(msg.sender, countries[i], listed);
        }
    }
}
