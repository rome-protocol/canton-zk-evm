// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {TrexFixture, ITrexToken, ITrexCompliance} from "./TrexFixture.sol";
import {IERC3643Token, IERC3643Compliance} from "../../src/interfaces/IERC3643.sol";

interface ITrexCountry {
    function updateCountry(address wallet, uint16 country) external;
}

// A real T-REX 4.1.3 suite with three approved holders, for a rule module bound to its compliance and set through the compliance as the issuer would.
abstract contract RuleFixture is TrexFixture {
    Suite internal s;
    address internal alice = makeAddr("alice");
    address internal bob = makeAddr("bob");
    address internal carol = makeAddr("carol");
    address internal gate = makeAddr("gate");

    function _setUpSuite(string memory salt) internal {
        _deployKyc();
        s = _newSuite(18, salt);
        _approveIn(s, alice, 276);
        _approveIn(s, bob, 250);
        _approveIn(s, carol, 840);
    }

    function _approveIn(Suite memory suite, address wallet, uint16 country) internal {
        _approve(suite, wallet);
        ITrexCountry(suite.registry).updateCountry(wallet, country);
    }

    function _bind(address module) internal {
        vm.prank(issuer);
        ITrexCompliance(s.compliance).addModule(module);
    }

    function _set(address module, bytes memory data) internal {
        vm.prank(issuer);
        ITrexCompliance(s.compliance).callModuleFunction(data, module);
    }

    function _mint(address to, uint256 amount) internal {
        ITrexToken(s.token).mint(to, amount);
    }

    function _send(address from, address to, uint256 amount) internal {
        vm.prank(from);
        ITrexToken(s.token).transfer(to, amount);
    }

    function _bal(address wallet) internal view returns (uint256) {
        return IERC3643Token(s.token).balanceOf(wallet);
    }
}
