// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {RuleFixture} from "./helpers/RuleFixture.sol";
import {ITrexToken, ITrexCompliance} from "./helpers/TrexFixture.sol";
import {DenyListModule} from "../src/DenyListModule.sol";
import {IERC3643Compliance} from "../src/interfaces/IERC3643.sol";

// The module inside a real T-REX 4.1.3 ModularCompliance: a wallet on the issuer's own list neither sends nor receives.
contract DenyListModuleTest is RuleFixture {
    DenyListModule internal m;

    function setUp() public {
        _setUpSuite("deny");
        m = new DenyListModule();
        _bind(address(m));
    }

    function _deny(address w) internal {
        address[] memory a = new address[](1);
        a[0] = w;
        _set(address(m), abi.encodeCall(DenyListModule.addToDenyList, (a)));
    }

    function test_anEmptyListRefusesNothing() public {
        _mint(alice, 10e18);
        _send(alice, bob, 1e18);
        assertEq(_bal(bob), 1e18);
    }

    function test_aDeniedReceiverIsRefusedOnMintAndTransfer() public {
        _mint(alice, 10e18);
        _deny(bob);
        vm.expectRevert("Compliance not followed");
        _mint(bob, 1e18);
        vm.prank(alice);
        vm.expectRevert("Transfer not possible");
        ITrexToken(s.token).transfer(bob, 1e18);
        assertTrue(m.isDenied(s.compliance, bob));
    }

    function test_aDeniedSenderIsRefusedAndSoIsItsMoveToTheGate() public {
        _mint(alice, 10e18);
        _deny(alice);
        vm.prank(alice);
        vm.expectRevert("Transfer not possible");
        ITrexToken(s.token).transfer(bob, 1e18);
        assertFalse(IERC3643Compliance(s.compliance).canTransfer(alice, gate, 1e18));
    }

    function test_aBurnAndAForcedTransferByTheIssuerAreNotRefused() public {
        _mint(alice, 10e18);
        _deny(alice);
        ITrexToken(s.token).burn(alice, 1e18);
        ITrexToken(s.token).forcedTransfer(alice, bob, 1e18);
        assertEq(_bal(alice), 8e18);
    }

    function test_removingAWalletFromTheListOpensItAgain() public {
        _deny(bob);
        address[] memory a = new address[](1);
        a[0] = bob;
        _set(address(m), abi.encodeCall(DenyListModule.removeFromDenyList, (a)));
        assertFalse(m.isDenied(s.compliance, bob));
        _mint(bob, 1e18);
    }

    function test_theIssuerListsSeveralWalletsAtOnce() public {
        address[] memory a = new address[](2);
        a[0] = bob;
        a[1] = carol;
        _set(address(m), abi.encodeCall(DenyListModule.addToDenyList, (a)));
        assertTrue(m.isDenied(s.compliance, bob));
        assertTrue(m.isDenied(s.compliance, carol));
        assertFalse(m.isDenied(s.compliance, alice));
    }

    function test_theZeroAddressOnTheListDoesNotRefuseMintsOrBurns() public {
        _deny(address(0));
        _mint(alice, 1e18);
        assertTrue(m.moduleCheck(address(0), alice, 1, s.compliance));
        assertTrue(m.moduleCheck(alice, address(0), 1, s.compliance));
    }

    function test_theSettingsAndHooksAreTheBoundCompliancesAlone() public {
        address[] memory a = new address[](1);
        a[0] = bob;
        vm.prank(issuer);
        vm.expectRevert("only bound compliance can call");
        m.addToDenyList(a);
        vm.expectRevert("only bound compliance can call");
        m.removeFromDenyList(a);
        vm.expectRevert("only bound compliance can call");
        m.moduleMintAction(alice, 1);
        vm.expectRevert("only bound compliance can call");
        m.moduleBurnAction(alice, 1);
        vm.expectRevert("only bound compliance can call");
        m.moduleTransferAction(alice, bob, 1);
        vm.expectRevert("only bound compliance can call");
        m.unbindCompliance(s.compliance);
    }

    function test_removingTheModuleForgetsTheList() public {
        _deny(bob);
        vm.prank(issuer);
        ITrexCompliance(s.compliance).removeModule(address(m));
        _bind(address(m));
        assertFalse(m.isDenied(s.compliance, bob));
        _mint(bob, 1e18);
    }

    function test_oneModuleServesManyCompliancesEachWithItsOwnList() public {
        Suite memory s2 = _newSuite(18, "deny2");
        _approveIn(s2, bob, 250);
        vm.prank(issuer);
        ITrexCompliance(s2.compliance).addModule(address(m));
        _deny(bob);
        ITrexToken(s2.token).mint(bob, 1e18);
        assertFalse(m.isDenied(s2.compliance, bob));
    }

    function test_moduleDescribesItself() public view {
        assertEq(m.name(), "DenyListModule");
        assertTrue(m.isPlugAndPlay());
        assertTrue(m.canComplianceBind(address(1)));
    }

    function testFuzz_aMoveIsRefusedExactlyWhenAPartyIsListed(address from, address to, address listed) public {
        vm.assume(listed != address(0));
        _deny(listed);
        bool refused = (from != address(0) && from == listed) || (to != address(0) && to == listed);
        assertEq(m.moduleCheck(from, to, 1, s.compliance), !refused);
    }
}
