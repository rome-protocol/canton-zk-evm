// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {TrexFixture, ITrexToken, ITrexCompliance} from "./helpers/TrexFixture.sol";
import {MockFeed} from "./helpers/Mocks.sol";
import {ReserveCapModule} from "../src/ReserveCapModule.sol";
import {IComplianceModule} from "../src/interfaces/IComplianceModule.sol";
import {IERC3643Token} from "../src/interfaces/IERC3643.sol";

// The module inside a real T-REX 4.1.3 ModularCompliance: ERC-3643 asks it before every mint.
contract ReserveCapModuleTest is TrexFixture {
    Suite internal s;
    ReserveCapModule internal cap;
    MockFeed internal feed;
    address internal alice = makeAddr("alice");
    address internal bob = makeAddr("bob");

    function setUp() public {
        _deployKyc();
        s = _newSuite(18, "cap");
        cap = new ReserveCapModule();
        feed = new MockFeed();
        vm.prank(issuer);
        ITrexCompliance(s.compliance).addModule(address(cap));
        _approve(s, alice);
        _approve(s, bob);
    }

    function _setFeed(address f) internal {
        vm.prank(issuer);
        ITrexCompliance(s.compliance).callModuleFunction(abi.encodeCall(ReserveCapModule.setFeed, (f)), address(cap));
    }

    function test_aMintUpToTheFeedPasses() public {
        _setFeed(address(feed));
        feed.set(100e18);
        ITrexToken(s.token).mint(alice, 60e18);
        ITrexToken(s.token).mint(bob, 40e18); // exactly the feed
        assertEq(IERC3643Token(s.token).totalSupply(), 100e18);
    }

    function test_aMintAboveTheFeedIsRefused() public {
        _setFeed(address(feed));
        feed.set(100e18);
        ITrexToken(s.token).mint(alice, 60e18);
        vm.expectRevert("Compliance not followed");
        ITrexToken(s.token).mint(bob, 40e18 + 1);
    }

    function test_aBurnMakesRoomAndAFallingFeedClosesIt() public {
        _setFeed(address(feed));
        feed.set(100e18);
        ITrexToken(s.token).mint(alice, 100e18);
        ITrexToken(s.token).burn(alice, 30e18);
        ITrexToken(s.token).mint(alice, 30e18);
        feed.set(90e18);
        vm.expectRevert("Compliance not followed");
        ITrexToken(s.token).mint(alice, 1);
    }

    function test_transfersAreNotTheCapsBusinessEvenAboveTheFeed() public {
        _setFeed(address(feed));
        feed.set(100e18);
        ITrexToken(s.token).mint(alice, 100e18);
        feed.set(0);
        vm.prank(alice);
        ITrexToken(s.token).transfer(bob, 10e18);
        assertEq(IERC3643Token(s.token).balanceOf(bob), 10e18);
    }

    function test_noFeedSetRefusesEveryMint() public {
        vm.expectRevert("Compliance not followed");
        ITrexToken(s.token).mint(alice, 1);
    }

    function test_aFeedThatRevertsRefusesTheMint() public {
        _setFeed(address(feed));
        feed.set(100e18);
        feed.setBroken(true);
        vm.expectRevert("Compliance not followed");
        ITrexToken(s.token).mint(alice, 1);
    }

    function test_aNegativeAnswerRefusesTheMint() public {
        _setFeed(address(feed));
        feed.set(-1);
        vm.expectRevert("Compliance not followed");
        ITrexToken(s.token).mint(alice, 1);
    }

    function test_theFeedIsSetOnlyByTheBoundCompliance() public {
        vm.expectRevert("only bound compliance can call");
        cap.setFeed(address(feed));
        vm.prank(issuer);
        vm.expectRevert("only bound compliance can call");
        cap.setFeed(address(feed));
    }

    function test_oneModuleServesManyCompliancesEachWithItsOwnFeed() public {
        Suite memory s2 = _newSuite(18, "cap2");
        vm.prank(issuer);
        ITrexCompliance(s2.compliance).addModule(address(cap));
        _approve(s2, alice);
        MockFeed feed2 = new MockFeed();
        _setFeed(address(feed));
        vm.prank(issuer);
        ITrexCompliance(s2.compliance).callModuleFunction(abi.encodeCall(ReserveCapModule.setFeed, (address(feed2))), address(cap));
        feed.set(10e18);
        feed2.set(1e18);
        ITrexToken(s.token).mint(alice, 10e18);
        ITrexToken(s2.token).mint(alice, 1e18);
        vm.expectRevert("Compliance not followed");
        ITrexToken(s2.token).mint(alice, 1);
    }

    function test_bindingIsTheCompliancesOwnCall() public {
        vm.expectRevert("only compliance contract can call");
        cap.bindCompliance(address(0x1234));
        assertTrue(cap.isComplianceBound(s.compliance));
        vm.prank(s.compliance);
        vm.expectRevert("compliance already bound");
        cap.bindCompliance(s.compliance);
    }

    function test_removingTheModuleUnbindsItAndTheMintIsFree() public {
        _setFeed(address(feed));
        feed.set(0);
        vm.expectRevert("Compliance not followed");
        ITrexToken(s.token).mint(alice, 1);
        vm.prank(issuer);
        ITrexCompliance(s.compliance).removeModule(address(cap));
        assertFalse(cap.isComplianceBound(s.compliance));
        ITrexToken(s.token).mint(alice, 1);
    }

    function test_theHooksAreTheBoundCompliancesAlone() public {
        vm.expectRevert("only bound compliance can call");
        cap.moduleMintAction(alice, 1);
        vm.expectRevert("only bound compliance can call");
        cap.moduleBurnAction(alice, 1);
        vm.expectRevert("only bound compliance can call");
        cap.moduleTransferAction(alice, bob, 1);
        vm.expectRevert("only bound compliance can call");
        cap.unbindCompliance(s.compliance);
    }

    function test_moduleDescribesItself() public view {
        assertEq(cap.name(), "ReserveCapModule");
        assertTrue(cap.isPlugAndPlay());
        assertTrue(cap.canComplianceBind(address(1)));
    }

    function testFuzz_mintPassesExactlyWhenSupplyPlusAmountIsWithinTheFeed(uint96 feedAmount, uint96 supply, uint96 amount) public {
        vm.assume(amount > 0 && supply > 0);
        _setFeed(address(feed));
        feed.set(int256(uint256(type(uint96).max)));
        ITrexToken(s.token).mint(alice, supply);
        feed.set(int256(uint256(feedAmount)));
        bool within = uint256(supply) + amount <= feedAmount;
        assertEq(cap.moduleCheck(address(0), alice, amount, s.compliance), within);
    }
}
