// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {TrexFixture, ITrexToken, ITrexCompliance} from "./helpers/TrexFixture.sol";
import {MockMessageGateway, MockChannel} from "./helpers/Mocks.sol";
import {RemoteGate} from "../src/RemoteGate.sol";
import {BackingFeed} from "../src/BackingFeed.sol";
import {ReserveCapModule} from "../src/ReserveCapModule.sol";
import {LockupModule} from "../src/LockupModule.sol";
import {DenyListModule} from "../src/DenyListModule.sol";
import {IERC3643Token} from "../src/interfaces/IERC3643.sol";
import {IERC7786Recipient} from "../src/interfaces/IERC7786.sol";

// The remote gate on a second chain: its own real T-REX suite (6 decimals here), the cap bound to a feed of the gate.
contract RemoteGateTest is TrexFixture {
    Suite internal s;
    RemoteGate internal r;
    BackingFeed internal feed;
    ReserveCapModule internal cap;
    MockMessageGateway internal mg;
    address internal alice = makeAddr("alice");
    address internal eve = makeAddr("eve");
    bytes internal constant PEER = hex"00010000";

    function setUp() public {
        _deployKyc();
        s = _newSuite(18, "acme-sepolia");
        r = new RemoteGate(issuer, s.token);
        mg = new MockMessageGateway();
        feed = new BackingFeed(issuer, 18, "ACME backing on Sepolia");
        cap = new ReserveCapModule();
        vm.startPrank(issuer);
        ITrexToken(s.token).addAgent(address(r));
        ITrexToken(s.token).addAgent(issuer);
        r.setRoute(1, address(mg), PEER, 20, false);
        feed.addChannel(address(r));
        ITrexCompliance(s.compliance).addModule(address(cap));
        ITrexCompliance(s.compliance).callModuleFunction(abi.encodeCall(ReserveCapModule.setFeed, (address(feed))), address(cap));
        vm.stopPrank();
        _approve(s, alice);
    }

    function _payload(address wallet, uint256 amount, uint256 nonce) internal pure returns (bytes memory) {
        return abi.encode(uint8(1), abi.encodePacked(wallet), amount, nonce);
    }

    function _bal(address w) internal view returns (uint256) {
        return IERC3643Token(s.token).balanceOf(w);
    }

    function test_receive_mintsToTheWalletAndCountsItIn() public {
        bytes4 ret = mg.deliver(address(r), PEER, _payload(alice, 5e18, 1));
        assertEq(ret, IERC7786Recipient.receiveMessage.selector);
        assertEq(_bal(alice), 5e18);
        assertEq(r.totalIn(), 5e18);
        assertEq(r.routeIn(1), 5e18);
        assertEq(r.netInflow(), int256(5e18));
        (, int256 answer,,,) = feed.latestRoundData();
        assertEq(answer, 5e18);
    }

    function test_sendBack_tokensThatArrivedByAPoolGoBackByThePool() public {
        // 10 reached alice by another channel (the issuer's pool, listed in the feed); this gate refuses to burn them into a receipt the issuer gate could not take.
        MockChannel pool = new MockChannel();
        pool.set(10e18);
        vm.prank(issuer);
        feed.addChannel(address(pool));
        vm.prank(issuer);
        ITrexToken(s.token).mint(alice, 10e18);
        vm.prank(alice);
        vm.expectRevert("above amount received");
        r.sendBack(1, abi.encodePacked(alice), 4e18);
        assertEq(_bal(alice), 10e18, "nothing is burnt");
        assertEq(r.totalOut(), 0);
        assertEq(mg.count(), 0);
        assertEq(r.netInflow(), 0);
    }

    function test_sendBack_isBoundedPerRouteByWhatCameInOverIt() public {
        vm.prank(issuer);
        r.setRoute(2, address(mg), hex"00020000", 20, false);
        mg.deliver(address(r), PEER, _payload(alice, 5e18, 1)); // 5 in over route 1
        vm.startPrank(alice);
        vm.expectRevert("above amount received");
        r.sendBack(2, abi.encodePacked(alice), 1); // nothing came in over route 2
        vm.expectRevert("above amount received");
        r.sendBack(1, abi.encodePacked(alice), 5e18 + 1);
        r.sendBack(1, abi.encodePacked(alice), 3e18);
        vm.expectRevert("above amount received");
        r.sendBack(1, abi.encodePacked(alice), 2e18 + 1);
        r.sendBack(1, abi.encodePacked(alice), 2e18); // exactly what is left
        vm.stopPrank();
        assertEq(r.routeOut(1), 5e18);
        assertEq(r.netInflow(), 0);
    }

    function test_sendBack_theBoundIsTheRoutesNotTheHolders() public {
        // Tokens are fungible: eve holds 5 that a pool minted, alice 5 that came over the route; the route's 5 may go back through either, never more.
        _approve(s, eve);
        mg.deliver(address(r), PEER, _payload(alice, 5e18, 1));
        MockChannel pool = new MockChannel();
        pool.set(5e18);
        vm.startPrank(issuer);
        feed.addChannel(address(pool));
        ITrexToken(s.token).mint(eve, 5e18); // by the pool
        vm.stopPrank();
        vm.prank(eve);
        vm.expectRevert("above amount received");
        r.sendBack(1, abi.encodePacked(eve), 6e18);
        vm.prank(eve);
        r.sendBack(1, abi.encodePacked(eve), 5e18);
        assertEq(r.routeOut(1), 5e18);
    }

    function _bindRules() internal returns (LockupModule lockup, DenyListModule deny) {
        lockup = new LockupModule();
        deny = new DenyListModule();
        vm.startPrank(issuer);
        ITrexCompliance(s.compliance).addModule(address(lockup));
        ITrexCompliance(s.compliance).addModule(address(deny));
        vm.stopPrank();
    }

    function _rule(address module, bytes memory data) internal {
        vm.prank(issuer);
        ITrexCompliance(s.compliance).callModuleFunction(data, module);
    }

    function test_sendBack_isRefusedBeforeTheLockupEnds() public {
        (LockupModule lockup,) = _bindRules();
        mg.deliver(address(r), PEER, _payload(alice, 5e18, 1)); // a mint is not locked
        vm.warp(1_000_000);
        _rule(address(lockup), abi.encodeCall(LockupModule.setLockupUntil, (block.timestamp + 1 days)));
        vm.prank(alice);
        vm.expectRevert("compliance refuses");
        r.sendBack(1, abi.encodePacked(alice), 1e18);
        assertEq(_bal(alice), 5e18);
        vm.warp(block.timestamp + 1 days);
        vm.prank(alice);
        r.sendBack(1, abi.encodePacked(alice), 1e18);
        assertEq(_bal(alice), 4e18);
    }

    function test_sendBack_isRefusedForAWalletOnTheDenyList() public {
        (, DenyListModule deny) = _bindRules();
        mg.deliver(address(r), PEER, _payload(alice, 5e18, 1));
        address[] memory list = new address[](1);
        list[0] = alice;
        _rule(address(deny), abi.encodeCall(DenyListModule.addToDenyList, (list)));
        vm.prank(alice);
        vm.expectRevert("compliance refuses");
        r.sendBack(1, abi.encodePacked(alice), 1e18);
        _rule(address(deny), abi.encodeCall(DenyListModule.removeFromDenyList, (list)));
        vm.prank(alice);
        r.sendBack(1, abi.encodePacked(alice), 1e18);
    }

    function test_cap_aNegativePoolStopsTheAgentMintingWhatWentOutThroughIt() public {
        // R took in 100; the issuer's pool sent 40 on to another chain, so the supply here is 60 and only 60 is backed.
        mg.deliver(address(r), PEER, _payload(alice, 100e18, 1));
        vm.startPrank(issuer);
        ITrexToken(s.token).burn(alice, 40e18); // what the pool burns when it sends on
        MockChannel pool = new MockChannel();
        pool.set(-40e18);
        feed.addChannel(address(pool));
        (, int256 answer,,,) = feed.latestRoundData();
        assertEq(answer, 60e18);
        vm.expectRevert("Compliance not followed");
        ITrexToken(s.token).mint(alice, 1);
        vm.stopPrank();
    }

    function test_receive_onlyTheRoutesGatewayAndPeer() public {
        vm.prank(eve);
        vm.expectRevert("unknown sender");
        r.receiveMessage(bytes32(uint256(1)), PEER, _payload(alice, 1e18, 1));
        vm.expectRevert("unknown sender");
        mg.deliver(address(r), hex"00010001", _payload(alice, 1e18, 1));
    }

    function test_receive_aNonceIsUsedOnce() public {
        mg.deliver(address(r), PEER, _payload(alice, 1e18, 1));
        vm.expectRevert("nonce used");
        mg.deliver(address(r), PEER, _payload(alice, 1e18, 1));
    }

    function test_receive_anUnverifiedWalletRevertsAndCanBeRetriedOnceApproved() public {
        vm.expectRevert();
        mg.deliver(address(r), PEER, _payload(eve, 1e18, 1));
        assertEq(r.totalIn(), 0);
        _approve(s, eve);
        mg.deliver(address(r), PEER, _payload(eve, 1e18, 1));
        assertEq(_bal(eve), 1e18);
    }

    function test_receive_isRefusedWhilePaused() public {
        vm.prank(issuer);
        r.pause();
        vm.expectRevert("paused");
        mg.deliver(address(r), PEER, _payload(alice, 1e18, 1));
    }

    function test_cap_theIssuersAgentCannotMintBeyondWhatCameIn() public {
        mg.deliver(address(r), PEER, _payload(alice, 5e18, 1));
        vm.prank(issuer);
        vm.expectRevert("Compliance not followed");
        ITrexToken(s.token).mint(alice, 1);
    }

    function test_sendBack_burnsCountsOutAndSendsToThePeer() public {
        mg.deliver(address(r), PEER, _payload(alice, 5e18, 1));
        vm.prank(alice);
        r.sendBack(1, abi.encodePacked(alice), 2e18);
        assertEq(_bal(alice), 3e18);
        assertEq(r.totalOut(), 2e18);
        assertEq(r.netInflow(), int256(3e18));
        (address from, bytes memory recipient, bytes memory payload) = mg.sent(0);
        assertEq(from, address(r));
        assertEq(recipient, PEER);
        (uint8 version, bytes memory wallet, uint256 amount, uint256 nonce) = abi.decode(payload, (uint8, bytes, uint256, uint256));
        assertEq(version, 1);
        assertEq(wallet, abi.encodePacked(alice));
        assertEq(amount, 2e18);
        assertEq(nonce, 1);
    }

    function test_sendBack_sameRefusalsAsTheIssuerGate() public {
        mg.deliver(address(r), PEER, _payload(alice, 5e18, 1));
        ITrexToken(s.token).freezePartialTokens(alice, 4e18);
        vm.prank(alice);
        vm.expectRevert("amount above free balance");
        r.sendBack(1, abi.encodePacked(alice), 2e18);
        ITrexToken(s.token).setAddressFrozen(alice, true);
        vm.prank(alice);
        vm.expectRevert("frozen");
        r.sendBack(1, abi.encodePacked(alice), 1e18);
        ITrexToken(s.token).setAddressFrozen(alice, false);
        vm.prank(issuer);
        ITrexToken(s.token).pause();
        vm.prank(alice);
        vm.expectRevert("token paused");
        r.sendBack(1, abi.encodePacked(alice), 1e18);
        vm.prank(issuer);
        ITrexToken(s.token).unpause();
        vm.prank(issuer);
        r.pause();
        vm.prank(alice);
        vm.expectRevert("paused");
        r.sendBack(1, abi.encodePacked(alice), 1e18);
    }

    function test_sendBack_aRouteThatIsNotSetAndABadRecipient() public {
        mg.deliver(address(r), PEER, _payload(alice, 5e18, 1));
        vm.prank(alice);
        vm.expectRevert("no route");
        r.sendBack(2, abi.encodePacked(alice), 1e18);
        vm.prank(alice);
        vm.expectRevert("bad recipient");
        r.sendBack(1, new bytes(32), 1e18);
    }

    function test_receive_hasNoBoundOfItsOwn() public {
        // R has no record of what G sent to bound a message by: that bound is G's (IssuerGate: above amount sent), and the cap bounds the mint.
        mg.deliver(address(r), PEER, _payload(alice, 5e18, 1));
        mg.deliver(address(r), PEER, _payload(alice, 5e18, 2));
        assertEq(r.totalIn(), 10e18);
    }

    function test_theGateIsTheOwnersToSet() public {
        vm.expectRevert("only owner");
        r.setRoute(2, address(mg), hex"02", 20, false);
        vm.expectRevert("only owner");
        r.closeRoute(1);
        vm.expectRevert("only owner");
        r.pause();
        vm.expectRevert("only owner");
        r.transferOwnership(eve);
        vm.prank(issuer);
        r.transferOwnership(eve);
        assertEq(r.owner(), eve);
    }
}
