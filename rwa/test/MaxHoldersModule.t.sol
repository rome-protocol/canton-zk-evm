// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {RuleFixture} from "./helpers/RuleFixture.sol";
import {ITrexToken, ITrexCompliance} from "./helpers/TrexFixture.sol";
import {MaxHoldersModule} from "../src/MaxHoldersModule.sol";
import {ReceiverRuleModule} from "../src/RuleModule.sol";

// The module inside a real T-REX 4.1.3 ModularCompliance: it counts the wallets that hold the token and refuses a new holder above the issuer's maximum.
contract MaxHoldersModuleTest is RuleFixture {
    MaxHoldersModule internal m;

    function setUp() public {
        _setUpSuite("maxholders");
        m = new MaxHoldersModule();
        _bind(address(m));
    }

    function _max(uint256 v) internal {
        _set(address(m), abi.encodeCall(MaxHoldersModule.setMaxHolders, (v)));
    }

    function _holders() internal view returns (uint256) {
        return m.holders(s.compliance);
    }

    function test_noMaximumSetRefusesEveryNewHolder() public {
        vm.expectRevert("Compliance not followed");
        _mint(alice, 1);
    }

    function test_mintsAndTransfersToNewWalletsAreCounted() public {
        _max(3);
        _mint(alice, 10e18);
        assertEq(_holders(), 1);
        _mint(alice, 5e18);
        assertEq(_holders(), 1);
        _send(alice, bob, 1e18);
        assertEq(_holders(), 2);
        _send(alice, carol, 1e18);
        assertEq(_holders(), 3);
    }

    function test_aNewHolderAboveTheMaximumIsRefused() public {
        _max(2);
        _mint(alice, 10e18);
        _mint(bob, 10e18);
        vm.expectRevert("Compliance not followed");
        _mint(carol, 1);
        vm.prank(alice);
        vm.expectRevert("Transfer not possible");
        ITrexToken(s.token).transfer(carol, 1);
    }

    function test_anExistingHolderCanStillReceiveAtTheMaximum() public {
        _max(2);
        _mint(alice, 10e18);
        _mint(bob, 10e18);
        _send(alice, bob, 1e18);
        _mint(bob, 1e18);
        assertEq(_holders(), 2);
    }

    function test_aSenderThatLeavesMakesRoomForTheNewHolder() public {
        _max(2);
        _mint(alice, 10e18);
        _mint(bob, 10e18);
        _send(alice, carol, 10e18);
        assertEq(_holders(), 2);
        assertEq(_bal(alice), 0);
    }

    function test_aBurnToZeroFreesASlot() public {
        _max(2);
        _mint(alice, 10e18);
        _mint(bob, 10e18);
        ITrexToken(s.token).burn(bob, 4e18);
        assertEq(_holders(), 2);
        ITrexToken(s.token).burn(bob, 6e18);
        assertEq(_holders(), 1);
        _mint(carol, 1);
        assertEq(_holders(), 2);
    }

    function test_aForcedTransferIsCounted() public {
        _max(5);
        _mint(alice, 10e18);
        ITrexToken(s.token).forcedTransfer(alice, bob, 10e18);
        assertEq(_holders(), 1);
        assertEq(_bal(bob), 10e18);
    }

    function test_aTransferToSelfChangesNothing() public {
        _max(5);
        _mint(alice, 10e18);
        _send(alice, alice, 10e18);
        assertEq(_holders(), 1);
    }

    function test_theIssuerSetsTheCountWhenTokensAlreadyExist() public {
        _max(5);
        _mint(alice, 10e18);
        vm.prank(issuer);
        ITrexCompliance(s.compliance).removeModule(address(m));
        _bind(address(m));
        _max(2);
        assertEq(_holders(), 0);
        _set(address(m), abi.encodeCall(MaxHoldersModule.setHolders, (1)));
        assertEq(_holders(), 1);
        _mint(bob, 1);
        vm.expectRevert("Compliance not followed");
        _mint(carol, 1);
    }

    // T-REX 4.1.3's ModularCompliance refuses a zero value before any module sees it. The module is plug-and-play for any compliance that binds it,
    // so these tests bind one that passes a zero value on, and the hooks must leave the count alone.
    function _lax() internal returns (LaxCompliance c) {
        c = new LaxCompliance(s.token);
        c.bind(address(m));
        c.call(address(m), abi.encodeCall(MaxHoldersModule.setMaxHolders, (2)));
    }

    function test_aZeroValueTransferMintOrBurnLeavesTheCountAlone() public {
        LaxCompliance c = _lax();
        _max(2);
        _mint(alice, 10e18);
        c.call(address(m), abi.encodeCall(MaxHoldersModule.moduleMintAction, (alice, 10e18)));
        assertEq(m.holders(address(c)), 1);
        c.call(address(m), abi.encodeCall(MaxHoldersModule.moduleTransferAction, (alice, bob, 0))); // bob holds nothing: a zero transfer to him would have counted him
        assertEq(m.holders(address(c)), 1);
        c.call(address(m), abi.encodeCall(MaxHoldersModule.moduleMintAction, (carol, 0)));
        assertEq(m.holders(address(c)), 1);
        c.call(address(m), abi.encodeCall(MaxHoldersModule.moduleBurnAction, (carol, 0))); // a zero burn from a wallet with nothing would have taken a slot away
        assertEq(m.holders(address(c)), 1);
        c.call(address(m), abi.encodeCall(MaxHoldersModule.moduleBurnAction, (bob, 0)));
        assertEq(m.holders(address(c)), 1);
        // Repeated zero moves did not use the cap up.
        for (uint256 i = 0; i < 5; i++) {
            c.call(address(m), abi.encodeCall(MaxHoldersModule.moduleTransferAction, (alice, carol, 0)));
            c.call(address(m), abi.encodeCall(MaxHoldersModule.moduleMintAction, (bob, 0)));
        }
        assertEq(m.holders(address(c)), 1);
        assertTrue(m.moduleCheck(alice, bob, 1, address(c)));
    }

    function test_theCountNeverGoesBelowZero() public {
        _max(5);
        _mint(alice, 10e18);
        _set(address(m), abi.encodeCall(MaxHoldersModule.setHolders, (0)));
        ITrexToken(s.token).burn(alice, 10e18);
        assertEq(_holders(), 0);
    }

    function test_anExemptReceiverIsNotLimited() public {
        _max(1);
        _mint(alice, 2);
        assertFalse(m.moduleCheck(alice, gate, 1, s.compliance));
        _set(address(m), abi.encodeCall(ReceiverRuleModule.setReceiverExempt, (gate, true)));
        assertTrue(m.moduleCheck(alice, gate, 1, s.compliance));
        assertTrue(m.isReceiverExempt(s.compliance, gate));
    }

    function test_theSettingsAndHooksAreTheBoundCompliancesAlone() public {
        vm.prank(issuer);
        vm.expectRevert("only bound compliance can call");
        m.setMaxHolders(1);
        vm.expectRevert("only bound compliance can call");
        m.setHolders(1);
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

    function test_removingTheModuleForgetsTheMaximumAndTheCount() public {
        _max(5);
        _mint(alice, 1);
        vm.prank(issuer);
        ITrexCompliance(s.compliance).removeModule(address(m));
        _bind(address(m));
        assertEq(m.maxHolders(s.compliance), 0);
        assertEq(_holders(), 0);
    }

    function test_oneModuleServesManyCompliancesEachWithItsOwnCount() public {
        Suite memory s2 = _newSuite(18, "maxholders2");
        _approveIn(s2, alice, 276);
        vm.prank(issuer);
        ITrexCompliance(s2.compliance).addModule(address(m));
        _max(1);
        vm.prank(issuer);
        ITrexCompliance(s2.compliance).callModuleFunction(abi.encodeCall(MaxHoldersModule.setMaxHolders, (1)), address(m));
        _mint(alice, 1);
        ITrexToken(s2.token).mint(alice, 1);
        assertEq(_holders(), 1);
        assertEq(m.holders(s2.compliance), 1);
    }

    function test_moduleDescribesItself() public view {
        assertEq(m.name(), "MaxHoldersModule");
        assertTrue(m.isPlugAndPlay());
        assertTrue(m.canComplianceBind(address(1)));
    }

    function testFuzz_theCountIsTheNumberOfWalletsWithABalance(uint8[12] calldata moves) public {
        _max(3);
        address[3] memory w = [alice, bob, carol];
        for (uint256 i = 0; i < moves.length; i++) {
            address a = w[moves[i] % 3];
            address b = w[(moves[i] / 3) % 3];
            uint256 amount = (uint256(moves[i]) % 4) + 1;
            if (moves[i] % 5 == 0 && _bal(a) >= amount) {
                ITrexToken(s.token).burn(a, amount);
            } else if (moves[i] % 5 == 1) {
                _mint(a, amount);
            } else if (_bal(a) >= amount) {
                _send(a, b, amount);
            }
            uint256 held;
            for (uint256 j = 0; j < 3; j++) {
                if (_bal(w[j]) > 0) held++;
            }
            assertEq(_holders(), held);
        }
    }
}

// A compliance that hands every hook to the module as it is called, with no check of its own (a zero value included).
contract LaxCompliance {
    address public getTokenBound;

    constructor(address bound) {
        getTokenBound = bound;
    }

    function bind(address module) external {
        MaxHoldersModule(module).bindCompliance(address(this));
    }

    function call(address module, bytes calldata data) external {
        (bool ok, bytes memory out) = module.call(data);
        if (!ok) {
            assembly {
                revert(add(out, 32), mload(out))
            }
        }
    }
}
