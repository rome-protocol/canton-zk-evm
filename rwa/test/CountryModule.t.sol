// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {RuleFixture, ITrexCountry} from "./helpers/RuleFixture.sol";
import {ITrexToken, ITrexCompliance} from "./helpers/TrexFixture.sol";
import {CountryModule} from "../src/CountryModule.sol";
import {ReceiverRuleModule} from "../src/RuleModule.sol";

// The module inside a real T-REX 4.1.3 ModularCompliance: the receiver's country, as the identity registry holds it, decides.
contract CountryModuleTest is RuleFixture {
    CountryModule internal m;

    function setUp() public {
        _setUpSuite("country");
        m = new CountryModule();
        _bind(address(m));
    }

    function _list(uint16 country) internal {
        uint16[] memory c = new uint16[](1);
        c[0] = country;
        _set(address(m), abi.encodeCall(CountryModule.addCountries, (c)));
    }

    function test_boundWithNoSettingsItRefusesNothing() public {
        _mint(alice, 10e18);
        _send(alice, bob, 1e18);
        assertEq(_bal(bob), 1e18);
    }

    function test_denyModeRefusesAReceiverFromAListedCountry() public {
        _list(250);
        _mint(alice, 10e18);
        vm.expectRevert("Compliance not followed");
        _mint(bob, 1e18);
        vm.prank(alice);
        vm.expectRevert("Transfer not possible");
        ITrexToken(s.token).transfer(bob, 1e18);
        _send(alice, carol, 1e18);
        assertEq(_bal(carol), 1e18);
    }

    function test_allowModeRefusesEveryCountryButTheListed() public {
        _list(250);
        _set(address(m), abi.encodeCall(CountryModule.setAllowMode, (true)));
        _mint(bob, 5e18);
        vm.expectRevert("Compliance not followed");
        _mint(alice, 1e18);
        vm.prank(bob);
        vm.expectRevert("Transfer not possible");
        ITrexToken(s.token).transfer(carol, 1e18);
    }

    function test_allowModeWithNoCountryRefusesEveryReceiver() public {
        _set(address(m), abi.encodeCall(CountryModule.setAllowMode, (true)));
        vm.expectRevert("Compliance not followed");
        _mint(alice, 1e18);
    }

    function test_theSendersCountryIsNotAsked() public {
        _mint(bob, 5e18);
        _list(250);
        _send(bob, alice, 1e18);
        assertEq(_bal(alice), 1e18);
    }

    function test_aBurnIsNeverRefused() public {
        _mint(bob, 5e18);
        _set(address(m), abi.encodeCall(CountryModule.setAllowMode, (true)));
        ITrexToken(s.token).burn(bob, 1e18);
        assertEq(_bal(bob), 4e18);
    }

    function test_removingACountryOpensItAgain() public {
        _list(250);
        _set(address(m), abi.encodeCall(CountryModule.removeCountries, (_one(250))));
        _mint(bob, 1e18);
        assertEq(_bal(bob), 1e18);
    }

    function test_theIssuerSetsSeveralCountriesAtOnce() public {
        uint16[] memory c = new uint16[](2);
        c[0] = 250;
        c[1] = 840;
        _set(address(m), abi.encodeCall(CountryModule.addCountries, (c)));
        assertTrue(m.isCountryListed(s.compliance, 250));
        assertTrue(m.isCountryListed(s.compliance, 840));
        assertFalse(m.isCountryListed(s.compliance, 276));
    }

    function test_anExemptReceiverIsNotAskedItsCountry() public {
        _set(address(m), abi.encodeCall(CountryModule.setAllowMode, (true)));
        assertFalse(m.moduleCheck(alice, gate, 1e18, s.compliance));
        _set(address(m), abi.encodeCall(ReceiverRuleModule.setReceiverExempt, (gate, true)));
        assertTrue(m.moduleCheck(alice, gate, 1e18, s.compliance));
        assertTrue(m.isReceiverExempt(s.compliance, gate));
        _set(address(m), abi.encodeCall(ReceiverRuleModule.setReceiverExempt, (gate, false)));
        assertFalse(m.moduleCheck(alice, gate, 1e18, s.compliance));
    }

    function test_theSettingsAreTheBoundCompliancesAlone() public {
        uint16[] memory c = _one(250);
        vm.expectRevert("only bound compliance can call");
        m.addCountries(c);
        vm.prank(issuer);
        vm.expectRevert("only bound compliance can call");
        m.setAllowMode(true);
        vm.expectRevert("only bound compliance can call");
        m.removeCountries(c);
        vm.expectRevert("only bound compliance can call");
        m.setReceiverExempt(gate, true);
    }

    function test_theHooksAreTheBoundCompliancesAlone() public {
        vm.expectRevert("only bound compliance can call");
        m.moduleMintAction(alice, 1);
        vm.expectRevert("only bound compliance can call");
        m.moduleBurnAction(alice, 1);
        vm.expectRevert("only bound compliance can call");
        m.moduleTransferAction(alice, bob, 1);
        vm.expectRevert("only bound compliance can call");
        m.unbindCompliance(s.compliance);
    }

    function test_removingTheModuleForgetsItsSettingsForGood() public {
        _list(250);
        _set(address(m), abi.encodeCall(CountryModule.setAllowMode, (true)));
        vm.prank(issuer);
        ITrexCompliance(s.compliance).removeModule(address(m));
        assertFalse(m.isComplianceBound(s.compliance));
        _bind(address(m));
        assertFalse(m.isCountryListed(s.compliance, 250));
        assertFalse(m.allowMode(s.compliance));
        _mint(bob, 1e18);
    }

    function test_oneModuleServesManyCompliancesEachWithItsOwnSettings() public {
        Suite memory s2 = _newSuite(18, "country2");
        _approveIn(s2, bob, 250);
        vm.prank(issuer);
        ITrexCompliance(s2.compliance).addModule(address(m));
        _list(250);
        vm.expectRevert("Compliance not followed");
        _mint(bob, 1e18);
        ITrexToken(s2.token).mint(bob, 1e18);
    }

    function test_moduleDescribesItself() public view {
        assertEq(m.name(), "CountryModule");
        assertTrue(m.isPlugAndPlay());
        assertTrue(m.canComplianceBind(address(1)));
    }

    function testFuzz_theCheckIsTheListAndTheMode(uint16 listed, uint16 countryOfBob, bool allow) public {
        _list(listed);
        _set(address(m), abi.encodeCall(CountryModule.setAllowMode, (allow)));
        ITrexCountry(s.registry).updateCountry(bob, countryOfBob);
        assertEq(m.moduleCheck(alice, bob, 1, s.compliance), allow ? listed == countryOfBob : listed != countryOfBob);
    }

    function _one(uint16 c) private pure returns (uint16[] memory a) {
        a = new uint16[](1);
        a[0] = c;
    }
}
