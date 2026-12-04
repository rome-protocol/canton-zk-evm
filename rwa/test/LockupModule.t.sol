// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {RuleFixture} from "./helpers/RuleFixture.sol";
import {ITrexToken, ITrexCompliance} from "./helpers/TrexFixture.sol";
import {LockupModule} from "../src/LockupModule.sol";
import {IERC3643Compliance} from "../src/interfaces/IERC3643.sol";

// The module inside a real T-REX 4.1.3 ModularCompliance: until the issuer's date no holder moves the token out of its wallet.
contract LockupModuleTest is RuleFixture {
    LockupModule internal m;
    uint256 internal until_;

    function setUp() public {
        _setUpSuite("lockup");
        m = new LockupModule();
        _bind(address(m));
        vm.warp(1_000_000);
        until_ = 2_000_000;
    }

    function _lock(uint256 t) internal {
        _set(address(m), abi.encodeCall(LockupModule.setLockupUntil, (t)));
    }

    function test_noDateSetLocksNothing() public {
        _mint(alice, 10e18);
        _send(alice, bob, 1e18);
        assertEq(_bal(bob), 1e18);
    }

    function test_beforeTheDateATransferIsRefused() public {
        _mint(alice, 10e18);
        _lock(until_);
        vm.prank(alice);
        vm.expectRevert("Transfer not possible");
        ITrexToken(s.token).transfer(bob, 1e18);
    }

    function test_aMintIsNotLocked() public {
        _lock(until_);
        _mint(alice, 10e18);
        assertEq(_bal(alice), 10e18);
    }

    function test_theComplianceRefusesTheMoveToTheGateToo() public {
        _mint(alice, 10e18);
        _lock(until_);
        assertFalse(IERC3643Compliance(s.compliance).canTransfer(alice, gate, 1e18));
    }

    function test_atAndAfterTheDateATransferPasses() public {
        _mint(alice, 10e18);
        _lock(until_);
        vm.warp(until_ - 1);
        vm.prank(alice);
        vm.expectRevert("Transfer not possible");
        ITrexToken(s.token).transfer(bob, 1e18);
        vm.warp(until_);
        _send(alice, bob, 1e18);
        assertEq(_bal(bob), 1e18);
    }

    function test_theIssuerMovesTheDate() public {
        _mint(alice, 10e18);
        _lock(until_);
        _lock(until_ + 100);
        assertEq(m.lockupUntil(s.compliance), until_ + 100);
        vm.warp(until_);
        assertFalse(IERC3643Compliance(s.compliance).canTransfer(alice, bob, 1));
        _lock(0);
        assertTrue(IERC3643Compliance(s.compliance).canTransfer(alice, bob, 1));
    }

    function test_theIssuersForcedTransferIsNotLocked() public {
        _mint(alice, 10e18);
        _lock(until_);
        ITrexToken(s.token).forcedTransfer(alice, bob, 1e18);
        assertEq(_bal(bob), 1e18);
    }

    function test_theSettingAndHooksAreTheBoundCompliancesAlone() public {
        vm.prank(issuer);
        vm.expectRevert("only bound compliance can call");
        m.setLockupUntil(1);
        vm.expectRevert("only bound compliance can call");
        m.moduleMintAction(alice, 1);
        vm.expectRevert("only bound compliance can call");
        m.moduleBurnAction(alice, 1);
        vm.expectRevert("only bound compliance can call");
        m.moduleTransferAction(alice, bob, 1);
        vm.expectRevert("only bound compliance can call");
        m.unbindCompliance(s.compliance);
    }

    function test_removingTheModuleForgetsTheDate() public {
        _lock(until_);
        vm.prank(issuer);
        ITrexCompliance(s.compliance).removeModule(address(m));
        _bind(address(m));
        assertEq(m.lockupUntil(s.compliance), 0);
    }

    function test_oneModuleServesManyCompliancesEachWithItsOwnDate() public {
        Suite memory s2 = _newSuite(18, "lockup2");
        _approveIn(s2, alice, 276);
        _approveIn(s2, bob, 250);
        vm.prank(issuer);
        ITrexCompliance(s2.compliance).addModule(address(m));
        _lock(until_);
        ITrexToken(s2.token).mint(alice, 1e18);
        vm.prank(alice);
        ITrexToken(s2.token).transfer(bob, 1e18);
        assertEq(m.lockupUntil(s2.compliance), 0);
    }

    function test_moduleDescribesItself() public view {
        assertEq(m.name(), "LockupModule");
        assertTrue(m.isPlugAndPlay());
        assertTrue(m.canComplianceBind(address(1)));
    }

    function testFuzz_aMoveOutPassesExactlyFromTheDate(uint32 date, uint32 now_) public {
        _lock(date);
        vm.warp(now_);
        assertEq(m.moduleCheck(alice, bob, 1, s.compliance), now_ >= date);
        assertTrue(m.moduleCheck(address(0), bob, 1, s.compliance));
    }
}
