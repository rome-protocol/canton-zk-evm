// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {RuleFixture} from "./helpers/RuleFixture.sol";
import {ITrexToken, ITrexCompliance} from "./helpers/TrexFixture.sol";
import {MaxBalanceModule} from "../src/MaxBalanceModule.sol";
import {ReceiverRuleModule} from "../src/RuleModule.sol";

// The module inside a real T-REX 4.1.3 ModularCompliance: no receiver ends above the issuer's maximum.
contract MaxBalanceModuleTest is RuleFixture {
    MaxBalanceModule internal m;

    function setUp() public {
        _setUpSuite("maxbalance");
        m = new MaxBalanceModule();
        _bind(address(m));
    }

    function _max(uint256 v) internal {
        _set(address(m), abi.encodeCall(MaxBalanceModule.setMaxBalance, (v)));
    }

    function test_noMaximumSetRefusesEveryReceipt() public {
        vm.expectRevert("Compliance not followed");
        _mint(alice, 1);
    }

    function test_aReceiptUpToTheMaximumPasses() public {
        _max(100e18);
        _mint(alice, 60e18);
        _mint(alice, 40e18);
        assertEq(_bal(alice), 100e18);
    }

    function test_aMintAboveTheMaximumIsRefused() public {
        _max(100e18);
        _mint(alice, 60e18);
        vm.expectRevert("Compliance not followed");
        _mint(alice, 40e18 + 1);
    }

    function test_aTransferAboveTheReceiversMaximumIsRefused() public {
        _max(100e18);
        _mint(alice, 100e18);
        _mint(bob, 60e18);
        vm.prank(alice);
        vm.expectRevert("Transfer not possible");
        ITrexToken(s.token).transfer(bob, 40e18 + 1);
        _send(alice, bob, 40e18);
        assertEq(_bal(bob), 100e18);
    }

    function test_theSenderIsNotLimitedAndABurnIsNeverRefused() public {
        _max(100e18);
        _mint(alice, 100e18);
        _max(10e18);
        _send(alice, bob, 10e18);
        ITrexToken(s.token).burn(alice, 90e18);
        assertEq(_bal(alice), 0);
    }

    function test_raisingTheMaximumOpensRoom() public {
        _max(10e18);
        vm.expectRevert("Compliance not followed");
        _mint(alice, 11e18);
        _max(11e18);
        _mint(alice, 11e18);
        assertEq(m.maxBalance(s.compliance), 11e18);
    }

    function test_anExemptReceiverIsNotLimited() public {
        _max(1e18);
        assertFalse(m.moduleCheck(alice, gate, 5e18, s.compliance));
        _set(address(m), abi.encodeCall(ReceiverRuleModule.setReceiverExempt, (gate, true)));
        assertTrue(m.moduleCheck(alice, gate, 5e18, s.compliance));
        assertTrue(m.isReceiverExempt(s.compliance, gate));
    }

    function test_theSettingsAndHooksAreTheBoundCompliancesAlone() public {
        vm.prank(issuer);
        vm.expectRevert("only bound compliance can call");
        m.setMaxBalance(1);
        vm.expectRevert("only bound compliance can call");
        m.setReceiverExempt(gate, true);
        vm.expectRevert("only bound compliance can call");
        m.moduleMintAction(alice, 1);
        vm.expectRevert("only bound compliance can call");
        m.moduleBurnAction(alice, 1);
        vm.expectRevert("only bound compliance can call");
        m.moduleTransferAction(alice, bob, 1);
        vm.expectRevert("only bound compliance can call");
        m.unbindCompliance(s.compliance);
    }

    function test_removingTheModuleForgetsTheMaximum() public {
        _max(5e18);
        vm.prank(issuer);
        ITrexCompliance(s.compliance).removeModule(address(m));
        _bind(address(m));
        assertEq(m.maxBalance(s.compliance), 0);
    }

    function test_oneModuleServesManyCompliancesEachWithItsOwnMaximum() public {
        Suite memory s2 = _newSuite(18, "maxbalance2");
        _approveIn(s2, alice, 276);
        vm.prank(issuer);
        ITrexCompliance(s2.compliance).addModule(address(m));
        _max(1e18);
        vm.prank(issuer);
        ITrexCompliance(s2.compliance).callModuleFunction(abi.encodeCall(MaxBalanceModule.setMaxBalance, (5e18)), address(m));
        ITrexToken(s2.token).mint(alice, 5e18);
        vm.expectRevert("Compliance not followed");
        _mint(alice, 2e18);
    }

    function test_moduleDescribesItself() public view {
        assertEq(m.name(), "MaxBalanceModule");
        assertTrue(m.isPlugAndPlay());
        assertTrue(m.canComplianceBind(address(1)));
    }

    function testFuzz_aReceiptPassesExactlyWhenTheBalanceStaysWithinTheMaximum(uint96 maximum, uint96 held, uint96 amount) public {
        vm.assume(held > 0);
        _max(type(uint96).max);
        _mint(alice, held);
        _max(maximum);
        assertEq(m.moduleCheck(bob, alice, amount, s.compliance), uint256(held) + amount <= maximum);
    }
}
