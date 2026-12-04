// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {IssuerGateTest} from "./IssuerGate.t.sol";
import {ITrexCompliance} from "./helpers/TrexFixture.sol";
import {CountryModule} from "../src/CountryModule.sol";
import {MaxBalanceModule} from "../src/MaxBalanceModule.sol";
import {MaxHoldersModule} from "../src/MaxHoldersModule.sol";
import {LockupModule} from "../src/LockupModule.sol";
import {DenyListModule} from "../src/DenyListModule.sol";
import {ReceiverRuleModule} from "../src/RuleModule.sol";

// The five rule modules bound next to the reserve cap on the issuer gate's suite: a claim mints under them, and the redemption check of the gate asks them.
contract RulesWithGateTest is IssuerGateTest {
    CountryModule internal country;
    MaxBalanceModule internal maxBalance;
    MaxHoldersModule internal maxHolders;
    LockupModule internal lockup;
    DenyListModule internal deny;

    function setUp() public override {
        super.setUp();
        country = new CountryModule();
        maxBalance = new MaxBalanceModule();
        maxHolders = new MaxHoldersModule();
        lockup = new LockupModule();
        deny = new DenyListModule();
        _bindAll();
        vm.warp(1_000_000);
    }

    function _bindAll() internal {
        address[5] memory modules = [address(country), address(maxBalance), address(maxHolders), address(lockup), address(deny)];
        vm.startPrank(issuer);
        for (uint256 i = 0; i < modules.length; i++) {
            ITrexCompliance(s.compliance).addModule(modules[i]);
        }
        ITrexCompliance(s.compliance).callModuleFunction(abi.encodeCall(MaxBalanceModule.setMaxBalance, (100 * ONE18)), address(maxBalance));
        ITrexCompliance(s.compliance).callModuleFunction(abi.encodeCall(MaxHoldersModule.setMaxHolders, (2)), address(maxHolders));
        vm.stopPrank();
    }

    function _call(address module, bytes memory data) internal {
        vm.prank(issuer);
        ITrexCompliance(s.compliance).callModuleFunction(data, module);
    }

    function _exemptTheGate() internal {
        _call(address(country), abi.encodeCall(ReceiverRuleModule.setReceiverExempt, (address(g), true)));
        _call(address(maxBalance), abi.encodeCall(ReceiverRuleModule.setReceiverExempt, (address(g), true)));
        _call(address(maxHolders), abi.encodeCall(ReceiverRuleModule.setReceiverExempt, (address(g), true)));
    }

    function test_aClaimMintsWithinTheRules() public {
        _fund(alice, 100);
        assertEq(_bal(alice), 100 * ONE18);
        assertEq(maxHolders.holders(s.compliance), 1);
    }

    function test_aClaimAboveTheMaximumBalanceReverts() public {
        _fund(alice, 100);
        string memory label = _label(alice);
        vm.expectRevert();
        g.claimIn("alice::1220cc", label, ONE);
    }

    function test_redeemPassesWhenTheGateIsExemptEvenAtTheHolderMaximumAndInAllowMode() public {
        _fund(alice, 10);
        _fund(bob, 10);
        _call(address(country), abi.encodeCall(CountryModule.setAllowMode, (true)));
        _allow(alice, PARTY);
        vm.prank(alice);
        vm.expectRevert("compliance refuses");
        g.redeem(ONE18, PARTY);
        _exemptTheGate();
        vm.prank(alice);
        g.redeem(ONE18, PARTY);
        assertEq(_bal(alice), 9 * ONE18);
    }

    function test_redeemIsRefusedByTheLockupAndTheDenyList() public {
        _fund(alice, 10);
        _exemptTheGate();
        _allow(alice, PARTY);
        _call(address(lockup), abi.encodeCall(LockupModule.setLockupUntil, (block.timestamp + 1 days)));
        vm.prank(alice);
        vm.expectRevert("compliance refuses");
        g.redeem(ONE18, PARTY);
        vm.warp(block.timestamp + 1 days);
        address[] memory list = new address[](1);
        list[0] = alice;
        _call(address(deny), abi.encodeCall(DenyListModule.addToDenyList, (list)));
        vm.prank(alice);
        vm.expectRevert("compliance refuses");
        g.redeem(ONE18, PARTY);
    }

    function test_sendOutIsRefusedByTheLockupAndTheDenyListLikeARedemption() public {
        _fund(alice, 10);
        _exemptTheGate();
        _route(20, false);
        _call(address(lockup), abi.encodeCall(LockupModule.setLockupUntil, (block.timestamp + 1 days)));
        vm.prank(alice);
        vm.expectRevert("compliance refuses"); // before the date no holder moves the token, a send to another chain included
        g.sendOut(1, abi.encodePacked(bob), ONE18);
        assertEq(_bal(alice), 10 * ONE18, "nothing is burnt");
        assertEq(g.totalOut(), 0);
        vm.warp(block.timestamp + 1 days);
        address[] memory list = new address[](1);
        list[0] = alice;
        _call(address(deny), abi.encodeCall(DenyListModule.addToDenyList, (list)));
        vm.prank(alice);
        vm.expectRevert("compliance refuses"); // a denied wallet sends nothing, its whole balance included
        g.sendOut(1, abi.encodePacked(bob), 10 * ONE18);
        _call(address(deny), abi.encodeCall(DenyListModule.removeFromDenyList, (list)));
        vm.prank(alice);
        g.sendOut(1, abi.encodePacked(bob), ONE18);
        assertEq(g.totalOut(), ONE18);
    }

    function test_sendOutPassesWhenTheGateIsExemptEvenAtTheHolderMaximum() public {
        _fund(alice, 10);
        _fund(bob, 10);
        _route(20, false);
        vm.prank(alice);
        vm.expectRevert("compliance refuses"); // two holders is the maximum, and the gate is not yet exempt as a receiver
        g.sendOut(1, abi.encodePacked(alice), ONE18);
        _exemptTheGate();
        vm.prank(alice);
        g.sendOut(1, abi.encodePacked(alice), ONE18);
        assertEq(_bal(alice), 9 * ONE18);
    }
}

