// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {Gateway} from "gateway/Gateway.sol";
import {TrexFixture, ITrexToken, ITrexRegistry, ITrexCompliance} from "./helpers/TrexFixture.sol";
import {MockMessageGateway, BlockModule} from "./helpers/Mocks.sol";
import {IssuerGate} from "../src/IssuerGate.sol";
import {BackingFeed} from "../src/BackingFeed.sol";
import {ReserveCapModule} from "../src/ReserveCapModule.sol";
import {IERC3643Token} from "../src/interfaces/IERC3643.sol";
import {IERC7786Recipient} from "../src/interfaces/IERC7786.sol";

// The issuer gate against a real Gateway and a real T-REX 4.1.3 suite (18 decimals), with the reserve cap bound, as an issuer sets it up.
contract IssuerGateTest is TrexFixture {
    Gateway internal gw;
    address internal wrapped;
    Suite internal s;
    IssuerGate internal g;
    BackingFeed internal feed;
    ReserveCapModule internal cap;
    MockMessageGateway internal mg;
    address internal alice = makeAddr("alice");
    address internal bob = makeAddr("bob");
    address internal eve = makeAddr("eve");
    string internal constant PARTY = "alice::1220aa";
    string internal constant TREASURY = "acme-treasury::1220bb";
    uint256 internal constant ONE = 1e10; // one ACME on Canton, in the gateway's 10 decimals
    uint256 internal constant ONE18 = 1e18; // the same, in the token's units

    function setUp() public virtual {
        _deployKyc();
        s = _newSuite(18, "acme");
        gw = new Gateway();
        wrapped = gw.register("Wrapped ACME", "ACME");
        g = new IssuerGate(issuer, s.token, address(gw), wrapped);
        mg = new MockMessageGateway();
        feed = new BackingFeed(issuer, 18, "ACME backing on Ostia");
        cap = new ReserveCapModule();
        vm.startPrank(issuer);
        ITrexToken(s.token).addAgent(address(g));
        ITrexToken(s.token).addAgent(issuer); // the issuer's own operations agent
        feed.addChannel(address(g));
        ITrexCompliance(s.compliance).addModule(address(cap));
        ITrexCompliance(s.compliance).callModuleFunction(abi.encodeCall(ReserveCapModule.setFeed, (address(feed))), address(cap));
        vm.stopPrank();
        _approve(s, alice);
        _approve(s, bob);
    }

    function _label(address holder) internal view returns (string memory) {
        return string.concat("h1:", vm.toLowercase(vm.toString(holder)), ":n1");
    }

    function _claim(address holder, uint256 wrappedAmount) internal {
        g.claimIn(PARTY, _label(holder), wrappedAmount);
    }

    function _fund(address holder, uint256 acme) internal {
        _claim(holder, acme * ONE);
    }

    function _bal(address who) internal view returns (uint256) {
        return IERC3643Token(s.token).balanceOf(who);
    }

    function _route(uint8 length, bool preCheck) internal {
        vm.prank(issuer);
        g.setRoute(1, address(mg), abi.encodePacked(address(0xBEEF)), length, preCheck);
    }

    function _allow(address wallet, string memory party) internal {
        vm.prank(issuer);
        g.setParty(wallet, party, true);
    }

    // ----- claimIn

    function test_claimIn_mintsToTheLabelsHolderAndKeepsTheBacking() public {
        _fund(alice, 100);
        assertEq(_bal(alice), 100 * ONE18);
        assertEq(IERC3643Token(s.token).totalSupply(), 100 * ONE18);
        assertEq(IERC3643Token(wrapped).balanceOf(address(g)), 100 * ONE);
        assertEq(g.netInflow(), int256(100 * ONE18));
    }

    function test_claimIn_anyoneCanClaimButTheLabelFixesTheHolder() public {
        vm.prank(eve);
        g.claimIn(PARTY, _label(bob), 5 * ONE);
        assertEq(_bal(bob), 5 * ONE18);
        assertEq(_bal(eve), 0);
    }

    function test_claimIn_usesTheDepositIdOfTheGateway() public {
        _fund(alice, 1);
        bytes32 id = sha256(abi.encodePacked("deposit,", PARTY, ",", _label(alice)));
        assertTrue(gw.used(id));
    }

    function test_claimIn_theSameDepositCannotBeClaimedTwice() public {
        _fund(alice, 1);
        vm.expectRevert("id used");
        _fund(alice, 1);
    }

    function test_claimIn_anUnverifiedHolderRevertsTheWholeClaim() public {
        string memory label = _label(eve);
        vm.expectRevert();
        g.claimIn(PARTY, label, ONE);
        assertFalse(gw.used(sha256(abi.encodePacked("deposit,", PARTY, ",", label))), "the deposit id stays free");
        assertEq(IERC3643Token(wrapped).balanceOf(address(g)), 0, "no backing is kept");
        _approve(s, eve);
        g.claimIn(PARTY, label, ONE);
        assertEq(_bal(eve), ONE18);
    }

    function test_claimIn_theIssuersComplianceRefuses() public {
        BlockModule blocker = new BlockModule();
        vm.prank(issuer);
        ITrexCompliance(s.compliance).addModule(address(blocker));
        blocker.setBlocked(true);
        vm.expectRevert();
        _fund(alice, 1);
    }

    function test_claimIn_refusesABadLabel() public {
        string memory hexPart = vm.toLowercase(vm.toString(alice));
        string[7] memory bad = [
            string.concat("h2:", hexPart, ":n1"), // another form
            string.concat("h1:", hexPart), // no nonce
            string.concat("h1:", hexPart, ":"), // empty nonce
            string.concat("h1:", vm.toString(alice), ":n1"), // not lowercase
            string.concat("h1:0x", "12", ":n1"), // short
            string.concat("h1:0xzz", vm.toLowercase(vm.toString(alice)), ":n1"), // not hex
            string.concat("h1:", hexPart, "x:n1") // a character where the colon belongs
        ];
        for (uint256 i; i < bad.length; ++i) {
            vm.expectRevert("bad label");
            g.claimIn(PARTY, bad[i], ONE);
        }
    }

    function test_claimIn_isRefusedWhilePaused() public {
        vm.prank(issuer);
        g.pause();
        vm.expectRevert("paused");
        _fund(alice, 1);
    }

    function test_claimIn_pausedTokenDoesNotStopTheMint() public {
        // ERC-3643 pause blocks transfers only; the gate's own pause is the issuer's stop for new mints (design 1.3, 2.2).
        vm.prank(issuer);
        ITrexToken(s.token).pause();
        _fund(alice, 1);
        assertEq(_bal(alice), ONE18);
    }

    function test_claimIn_refusesAnAmountThatDoesNotConvertExactly() public {
        _deployOtherDecimals(6);
        vm.expectRevert("inexact amount");
        g2.claimIn(PARTY, _label(alice), 12345); // 12345 / 10^4 is not whole
    }

    IssuerGate internal g2;

    function _deployOtherDecimals(uint8 decimals) internal {
        Suite memory s2 = _newSuite(decimals, "six");
        g2 = new IssuerGate(issuer, s2.token, address(gw), wrapped);
        vm.prank(issuer);
        ITrexToken(s2.token).addAgent(address(g2));
        _approve(s2, alice);
    }

    function test_claimIn_scalesDownToFewerDecimals() public {
        _deployOtherDecimals(6);
        g2.claimIn(PARTY, _label(alice), 7 * ONE);
        assertEq(IERC3643Token(g2.issuerToken()).balanceOf(alice), 7e6);
        assertEq(g2.netInflow(), int256(7e6));
    }

    // ----- redeem

    function test_redeem_burnsAndWithdrawsToTheAllowedParty() public {
        _fund(alice, 10);
        _allow(alice, PARTY);
        vm.expectEmit(address(gw));
        emit Gateway.Leg(2, keccak256(abi.encode(block.chainid, address(gw), uint256(1))), wrapped, address(g), 4 * ONE, PARTY);
        vm.prank(alice);
        g.redeem(4 * ONE18, PARTY);
        assertEq(_bal(alice), 6 * ONE18);
        assertEq(IERC3643Token(s.token).totalSupply(), 6 * ONE18);
        assertEq(IERC3643Token(wrapped).balanceOf(address(g)), 6 * ONE);
        assertEq(g.netInflow(), int256(6 * ONE18));
    }

    function test_redeem_thePartyIsBoundToTheWallet() public {
        _fund(alice, 10);
        _fund(bob, 10);
        _allow(alice, PARTY);
        vm.prank(bob);
        vm.expectRevert("party not allowed");
        g.redeem(ONE18, PARTY);
    }

    function test_redeem_aPartyAllowedForEveryWalletWorksForAll() public {
        _fund(bob, 10);
        _allow(address(0), TREASURY);
        vm.prank(bob);
        g.redeem(ONE18, TREASURY);
        assertEq(_bal(bob), 9 * ONE18);
    }

    function test_redeem_aPartyThatIsNotAllowedIsRefusedBeforeAnythingBurns() public {
        _fund(alice, 10);
        vm.prank(alice);
        vm.expectRevert("party not allowed");
        g.redeem(ONE18, PARTY);
        assertEq(_bal(alice), 10 * ONE18);
    }

    function test_redeem_aFrozenHolderCannotLeave() public {
        _fund(alice, 10);
        _allow(alice, PARTY);
        ITrexToken(s.token).setAddressFrozen(alice, true);
        vm.prank(alice);
        vm.expectRevert("frozen");
        g.redeem(ONE18, PARTY);
    }

    function test_redeem_frozenTokensDoNotLeave() public {
        _fund(alice, 10);
        _allow(alice, PARTY);
        ITrexToken(s.token).freezePartialTokens(alice, 8 * ONE18);
        vm.prank(alice);
        vm.expectRevert("amount above free balance");
        g.redeem(3 * ONE18, PARTY); // an agent burn would unfreeze them
        vm.prank(alice);
        g.redeem(2 * ONE18, PARTY);
        assertEq(_bal(alice), 8 * ONE18);
    }

    function test_redeem_isRefusedWhileTheTokenIsPaused() public {
        _fund(alice, 10);
        _allow(alice, PARTY);
        vm.prank(issuer);
        ITrexToken(s.token).pause();
        vm.prank(alice);
        vm.expectRevert("token paused");
        g.redeem(ONE18, PARTY);
    }

    function test_redeem_isRefusedWhileTheGateIsPaused() public {
        _fund(alice, 10);
        _allow(alice, PARTY);
        vm.prank(issuer);
        g.pause();
        vm.prank(alice);
        vm.expectRevert("paused");
        g.redeem(ONE18, PARTY);
    }

    function test_redeem_theTokensComplianceIsAsked() public {
        _fund(alice, 10);
        _allow(alice, PARTY);
        BlockModule blocker = new BlockModule();
        vm.prank(issuer);
        ITrexCompliance(s.compliance).addModule(address(blocker));
        blocker.setBlocked(true); // an agent burn would not ask it
        vm.prank(alice);
        vm.expectRevert("compliance refuses");
        g.redeem(ONE18, PARTY);
        blocker.setBlocked(false);
        vm.prank(alice);
        g.redeem(ONE18, PARTY);
    }

    function test_redeem_aMoreThanBalanceRevertsAndZeroIsRefused() public {
        _fund(alice, 1);
        _allow(alice, PARTY);
        vm.startPrank(alice);
        vm.expectRevert("amount above free balance");
        g.redeem(2 * ONE18, PARTY);
        vm.expectRevert("zero amount");
        g.redeem(0, PARTY);
        vm.stopPrank();
    }

    function test_redeem_refusesAnAmountThatDoesNotConvertExactly() public {
        // An 18-decimal token has units below the gateway's smallest (10 decimals).
        _fund(alice, 1);
        _allow(alice, PARTY);
        vm.prank(alice);
        vm.expectRevert("inexact amount");
        g.redeem(ONE18 / 1e8 + 1, PARTY);
    }

    // ----- forceRedeem

    function test_forceRedeem_isTheOwnersAlone() public {
        _fund(alice, 10);
        vm.prank(alice);
        vm.expectRevert("only owner");
        g.forceRedeem(alice, ONE18, PARTY);
    }

    function test_forceRedeem_burnsWithoutTheHoldersSignatureToAnyParty() public {
        _fund(alice, 10);
        vm.prank(issuer);
        g.forceRedeem(alice, 3 * ONE18, TREASURY);
        assertEq(_bal(alice), 7 * ONE18);
        assertEq(IERC3643Token(wrapped).balanceOf(address(g)), 7 * ONE);
        assertEq(g.netInflow(), int256(7 * ONE18));
    }

    function test_netInflow_isNegativeWhenMoreWentOutThanIsBacked() public {
        _route(20, false);
        vm.startPrank(issuer);
        ITrexCompliance(s.compliance).removeModule(address(cap)); // supply that did not come in through a deposit needs the cap off
        ITrexToken(s.token).mint(alice, 5 * ONE18);
        vm.stopPrank();
        vm.prank(alice);
        g.sendOut(1, abi.encodePacked(alice), 5 * ONE18);
        assertEq(g.netInflow(), -5 * int256(ONE18));
    }

    function test_forceRedeem_worksForAFrozenHolderAndWhenPaused() public {
        _fund(alice, 10);
        ITrexToken(s.token).setAddressFrozen(alice, true);
        vm.startPrank(issuer);
        ITrexToken(s.token).pause();
        g.pause();
        g.forceRedeem(alice, 10 * ONE18, TREASURY); // the wind-down: pause everywhere, then redeem every holder
        vm.stopPrank();
        assertEq(_bal(alice), 0);
        assertEq(g.netInflow(), 0);
    }

    // ----- sendOut

    function test_sendOut_burnsCountsOutAndSendsTheMessage() public {
        _fund(alice, 10);
        _route(20, true);
        vm.prank(alice);
        g.sendOut(1, abi.encodePacked(alice), 4 * ONE18);
        assertEq(_bal(alice), 6 * ONE18);
        assertEq(g.routeOut(1), 4 * ONE18);
        assertEq(g.totalOut(), 4 * ONE18);
        assertEq(IERC3643Token(wrapped).balanceOf(address(g)), 10 * ONE, "the backing never moves");
        assertEq(g.netInflow(), int256(6 * ONE18), "what is out on another chain leaves this chain's backing");
        assertEq(mg.count(), 1);
        (address from, bytes memory recipient, bytes memory payload) = mg.sent(0);
        assertEq(from, address(g));
        assertEq(recipient, abi.encodePacked(address(0xBEEF)));
        (uint8 version, bytes memory wallet, uint256 amount, uint256 nonce) = abi.decode(payload, (uint8, bytes, uint256, uint256));
        assertEq(version, 1);
        assertEq(wallet, abi.encodePacked(alice));
        assertEq(amount, 4 * ONE18);
        assertEq(nonce, 1);
    }

    function test_sendOut_nonceIsNewEveryTime() public {
        _fund(alice, 10);
        _route(20, false);
        vm.startPrank(alice);
        g.sendOut(1, abi.encodePacked(alice), ONE18);
        g.sendOut(1, abi.encodePacked(alice), ONE18);
        vm.stopPrank();
        (,, bytes memory p1) = mg.sent(0);
        (,, bytes memory p2) = mg.sent(1);
        (,,, uint256 n1) = abi.decode(p1, (uint8, bytes, uint256, uint256));
        (,,, uint256 n2) = abi.decode(p2, (uint8, bytes, uint256, uint256));
        assertEq(n2, n1 + 1);
    }

    function test_sendOut_aRouteThatIsNotSetIsRefused() public {
        _fund(alice, 10);
        vm.prank(alice);
        vm.expectRevert("no route");
        g.sendOut(1, abi.encodePacked(alice), ONE18);
    }

    function test_sendOut_theRecipientHasTheRoutesLength() public {
        _fund(alice, 10);
        _route(20, false);
        vm.prank(alice);
        vm.expectRevert("bad recipient");
        g.sendOut(1, new bytes(32), ONE18);
    }

    function test_sendOut_preCheckRefusesAWalletNotVerifiedOnThisChain() public {
        _fund(alice, 10);
        _route(20, true);
        vm.prank(alice);
        vm.expectRevert("not verified");
        g.sendOut(1, abi.encodePacked(eve), ONE18);
    }

    function test_sendOut_withoutThePreCheckAnyRecipientOfTheRightLengthPasses() public {
        _fund(alice, 10);
        _route(32, false); // a Solana wallet: no address here to check
        bytes memory solanaWallet = abi.encodePacked(keccak256("a solana wallet"));
        vm.prank(alice);
        g.sendOut(1, solanaWallet, ONE18);
        (,, bytes memory payload) = mg.sent(0);
        (, bytes memory wallet,,) = abi.decode(payload, (uint8, bytes, uint256, uint256));
        assertEq(wallet, solanaWallet);
        assertEq(g.routeOut(1), ONE18);
    }

    function test_sendOut_aFrozenHolderPausedTokenOrPausedGateCannotSend() public {
        _fund(alice, 10);
        _route(20, false);
        ITrexToken(s.token).freezePartialTokens(alice, 9 * ONE18);
        vm.prank(alice);
        vm.expectRevert("amount above free balance");
        g.sendOut(1, abi.encodePacked(alice), 2 * ONE18);
        ITrexToken(s.token).setAddressFrozen(alice, true);
        vm.prank(alice);
        vm.expectRevert("frozen");
        g.sendOut(1, abi.encodePacked(alice), ONE18);
        ITrexToken(s.token).setAddressFrozen(alice, false);
        vm.prank(issuer);
        ITrexToken(s.token).pause();
        vm.prank(alice);
        vm.expectRevert("token paused");
        g.sendOut(1, abi.encodePacked(alice), ONE18);
        vm.prank(issuer);
        ITrexToken(s.token).unpause(); // the issuer is an agent as well
        vm.prank(issuer);
        g.pause();
        vm.prank(alice);
        vm.expectRevert("paused");
        g.sendOut(1, abi.encodePacked(alice), ONE18);
    }

    // ----- receiveMessage

    function _payload(address wallet, uint256 amount, uint256 nonce) internal pure returns (bytes memory) {
        return abi.encode(uint8(1), abi.encodePacked(wallet), amount, nonce);
    }

    function _sendOut(address holder, uint256 amount) internal {
        _route(20, false);
        vm.prank(holder);
        g.sendOut(1, abi.encodePacked(holder), amount);
    }

    function test_receive_mintsAndCountsTheAmountBackIn() public {
        _fund(alice, 10);
        _sendOut(alice, 4 * ONE18);
        bytes4 ret = mg.deliver(address(g), abi.encodePacked(address(0xBEEF)), _payload(bob, 3 * ONE18, 1));
        assertEq(ret, IERC7786Recipient.receiveMessage.selector);
        assertEq(_bal(bob), 3 * ONE18);
        assertEq(g.routeIn(1), 3 * ONE18);
        assertEq(g.totalIn(), 3 * ONE18);
        assertEq(g.netInflow(), int256(9 * ONE18));
    }

    function test_receive_onlyTheRoutesGatewayMayDeliver() public {
        _fund(alice, 10);
        _sendOut(alice, 4 * ONE18);
        vm.prank(eve);
        vm.expectRevert("unknown sender");
        g.receiveMessage(bytes32(uint256(1)), abi.encodePacked(address(0xBEEF)), _payload(bob, ONE18, 1));
    }

    function test_receive_theSenderMustBeTheRoutesPeer() public {
        _fund(alice, 10);
        _sendOut(alice, 4 * ONE18);
        vm.expectRevert("unknown sender");
        mg.deliver(address(g), abi.encodePacked(address(0xBAD)), _payload(bob, ONE18, 1));
    }

    function test_receive_aNonceIsUsedOnce() public {
        _fund(alice, 10);
        _sendOut(alice, 4 * ONE18);
        mg.deliver(address(g), abi.encodePacked(address(0xBEEF)), _payload(bob, ONE18, 7));
        vm.expectRevert("nonce used");
        mg.deliver(address(g), abi.encodePacked(address(0xBEEF)), _payload(bob, ONE18, 7));
    }

    function test_receive_neverMoreThanWasSentOutOnThatRoute() public {
        _fund(alice, 10);
        _sendOut(alice, 4 * ONE18);
        vm.expectRevert("above amount sent");
        mg.deliver(address(g), abi.encodePacked(address(0xBEEF)), _payload(bob, 4 * ONE18 + 1, 1));
        mg.deliver(address(g), abi.encodePacked(address(0xBEEF)), _payload(bob, 4 * ONE18, 2));
        vm.expectRevert("above amount sent");
        mg.deliver(address(g), abi.encodePacked(address(0xBEEF)), _payload(bob, 1, 3));
    }

    function test_receive_anUnverifiedWalletRevertsAndTheMessageCanBeRetried() public {
        _fund(alice, 10);
        _sendOut(alice, 4 * ONE18);
        vm.expectRevert();
        mg.deliver(address(g), abi.encodePacked(address(0xBEEF)), _payload(eve, ONE18, 1));
        assertEq(g.routeIn(1), 0, "nothing is counted");
        _approve(s, eve);
        mg.deliver(address(g), abi.encodePacked(address(0xBEEF)), _payload(eve, ONE18, 1));
        assertEq(_bal(eve), ONE18);
    }

    function test_receive_isRefusedWhilePausedAndWaitsForTheIssuer() public {
        _fund(alice, 10);
        _sendOut(alice, 4 * ONE18);
        vm.prank(issuer);
        g.pause();
        vm.expectRevert("paused");
        mg.deliver(address(g), abi.encodePacked(address(0xBEEF)), _payload(bob, ONE18, 1));
        vm.prank(issuer);
        g.unpause();
        mg.deliver(address(g), abi.encodePacked(address(0xBEEF)), _payload(bob, ONE18, 1));
    }

    function test_receive_refusesBadMessages() public {
        _fund(alice, 10);
        _sendOut(alice, 4 * ONE18);
        bytes memory peer = abi.encodePacked(address(0xBEEF));
        vm.expectRevert("bad message");
        mg.deliver(address(g), peer, abi.encode(uint8(2), abi.encodePacked(bob), ONE18, uint256(1))); // another version
        vm.expectRevert("bad message");
        mg.deliver(address(g), peer, abi.encode(uint8(1), new bytes(32), ONE18, uint256(1))); // not a wallet of this chain
        vm.expectRevert("bad message");
        mg.deliver(address(g), peer, _payload(bob, 0, 1)); // nothing
    }

    function test_receive_takesNoValue() public {
        _fund(alice, 10);
        _sendOut(alice, 4 * ONE18);
        vm.deal(address(mg), 1);
        vm.prank(address(mg));
        vm.expectRevert("no value");
        g.receiveMessage{value: 1}(bytes32(uint256(1)), abi.encodePacked(address(0xBEEF)), _payload(bob, ONE18, 1));
    }

    // ----- the cap, as the sole-minter rule

    function test_cap_theIssuersOwnAgentCannotMintMoreThanIsBacked() public {
        _fund(alice, 10);
        vm.prank(issuer);
        vm.expectRevert("Compliance not followed");
        ITrexToken(s.token).mint(alice, 1); // the supply already equals the backing
        ITrexToken(s.token).burn(alice, 2 * ONE18); // the issuer's agent burns without touching the backing
        vm.prank(issuer);
        ITrexToken(s.token).mint(alice, 2 * ONE18); // that much is backed again
        vm.prank(issuer);
        vm.expectRevert("Compliance not followed");
        ITrexToken(s.token).mint(alice, 1);
    }

    // ----- routes, parties, pause, ownership

    function test_setRoute_isTheOwnersAndChecked() public {
        vm.expectRevert("only owner");
        g.setRoute(1, address(mg), hex"01", 20, false);
        vm.startPrank(issuer);
        vm.expectRevert("bad route");
        g.setRoute(0, address(mg), hex"01", 20, false); // id 0 means no route
        vm.expectRevert("bad route");
        g.setRoute(1, address(0), hex"01", 20, false);
        vm.expectRevert("bad route");
        g.setRoute(1, address(mg), "", 20, false);
        vm.expectRevert("bad route");
        g.setRoute(1, address(mg), hex"01", 0, false);
        vm.expectRevert("bad route");
        g.setRoute(1, address(mg), hex"01", 32, true); // the pre-check needs a 20-byte wallet
        vm.stopPrank();
    }

    function test_setRoute_aPeerBelongsToOneRouteForGood() public {
        vm.startPrank(issuer);
        g.setRoute(1, address(mg), hex"01", 20, false);
        vm.expectRevert("route peer in use");
        g.setRoute(2, address(mg), hex"01", 20, false);
        g.setRoute(1, address(mg), hex"02", 20, false); // the peer changes; the old one stays route 1's, for a receipt still in flight from it
        vm.expectRevert("route peer in use");
        g.setRoute(2, address(mg), hex"01", 32, false);
        g.setRoute(1, address(mg), hex"01", 20, false); // route 1 can go back to it
        vm.stopPrank();
    }

    function _beef() internal pure returns (bytes memory) {
        return abi.encodePacked(address(0xBEEF));
    }

    function test_setRoute_aReceiptInFlightFromTheFormerPeerStillLandsOnTheRoute() public {
        _fund(alice, 10);
        _sendOut(alice, 4 * ONE18); // route 1 to peer 0xBEEF; 4 is out
        vm.prank(issuer);
        g.setRoute(1, address(mg), abi.encodePacked(address(0xCAFE)), 20, false); // the peer is replaced while the message is on its way
        mg.deliver(address(g), _beef(), _payload(bob, 3 * ONE18, 1));
        assertEq(_bal(bob), 3 * ONE18);
        assertEq(g.routeIn(1), 3 * ONE18, "counted on the route it was sent over");
        // still bound by what was sent out on that route
        vm.expectRevert("above amount sent");
        mg.deliver(address(g), _beef(), _payload(bob, 2 * ONE18, 2));
        // the new peer is received too
        mg.deliver(address(g), abi.encodePacked(address(0xCAFE)), _payload(bob, ONE18, 1));
        assertEq(g.routeIn(1), 4 * ONE18);
    }

    function test_setRoute_aReceiptInFlightViaTheFormerGatewayStillLands() public {
        _fund(alice, 10);
        _sendOut(alice, 4 * ONE18);
        MockMessageGateway other = new MockMessageGateway();
        vm.prank(issuer);
        g.setRoute(1, address(other), _beef(), 20, false); // the same peer over another gateway
        mg.deliver(address(g), _beef(), _payload(bob, ONE18, 1)); // the message the old gateway still holds
        other.deliver(address(g), _beef(), _payload(bob, ONE18, 2));
        assertEq(g.routeIn(1), 2 * ONE18);
    }

    function test_setRoute_reusingARouteIdDoesNotCollideWithARecordedNonce() public {
        _fund(alice, 10);
        _sendOut(alice, 4 * ONE18);
        mg.deliver(address(g), _beef(), _payload(bob, ONE18, 1)); // nonce 1 of the first peer is recorded
        vm.prank(issuer);
        g.setRoute(1, address(mg), abi.encodePacked(address(0xCAFE)), 20, false); // the id is reused for a new peer, whose counter starts at 1
        mg.deliver(address(g), abi.encodePacked(address(0xCAFE)), _payload(bob, ONE18, 1));
        assertEq(g.routeIn(1), 2 * ONE18);
        vm.expectRevert("nonce used"); // a replay from the same peer is still refused
        mg.deliver(address(g), abi.encodePacked(address(0xCAFE)), _payload(bob, ONE18, 1));
        vm.expectRevert("nonce used");
        mg.deliver(address(g), _beef(), _payload(bob, ONE18, 1));
    }

    function test_closeRoute_stopsSendingButAReceiptInFlightStillLands() public {
        _fund(alice, 10);
        _sendOut(alice, 4 * ONE18);
        vm.prank(issuer);
        g.closeRoute(1);
        vm.prank(alice);
        vm.expectRevert("no route");
        g.sendOut(1, abi.encodePacked(alice), ONE18);
        assertEq(g.routeOut(1), 4 * ONE18);
        mg.deliver(address(g), _beef(), _payload(bob, 3 * ONE18, 1)); // burnt at the source: it lands and is counted
        assertEq(_bal(bob), 3 * ONE18);
        assertEq(g.routeIn(1), 3 * ONE18);
        vm.expectRevert("unknown sender"); // a peer no route ever named is still refused
        mg.deliver(address(g), abi.encodePacked(address(0xDEAD)), _payload(bob, ONE18, 1));
    }

    function test_endInbound_stopsAFormerPeerOnceTheOwnerSaysSo() public {
        _fund(alice, 10);
        _sendOut(alice, 4 * ONE18);
        vm.expectRevert("only owner");
        g.endInbound(_beef(), address(mg));
        vm.startPrank(issuer);
        vm.expectRevert("route is open");
        g.endInbound(_beef(), address(mg)); // the route still sends to it
        vm.expectRevert("not received");
        g.endInbound(abi.encodePacked(address(0xDEAD)), address(mg));
        g.closeRoute(1);
        g.endInbound(_beef(), address(mg));
        vm.expectRevert("not received");
        g.endInbound(_beef(), address(mg));
        vm.stopPrank();
        vm.expectRevert("unknown sender");
        mg.deliver(address(g), _beef(), _payload(bob, ONE18, 1));
        // opening the route again receives from it again
        vm.prank(issuer);
        g.setRoute(1, address(mg), _beef(), 20, false);
        mg.deliver(address(g), _beef(), _payload(bob, ONE18, 1));
        assertEq(_bal(bob), ONE18);
    }

    function test_closeRoute_isTheOwnersAlone() public {
        _route(20, false);
        vm.expectRevert("only owner");
        g.closeRoute(1);
    }

    function test_setParty_isTheOwnersAloneAndCanBeUndone() public {
        vm.expectRevert("only owner");
        g.setParty(alice, PARTY, true);
        _allow(alice, PARTY);
        assertTrue(g.allowedParty(alice, keccak256(bytes(PARTY))));
        vm.prank(issuer);
        g.setParty(alice, PARTY, false);
        assertFalse(g.allowedParty(alice, keccak256(bytes(PARTY))));
    }

    function test_pause_isTheOwnersAlone() public {
        vm.expectRevert("only owner");
        g.pause();
        vm.expectRevert("only owner");
        g.unpause();
        vm.prank(issuer);
        g.pause();
        assertTrue(g.paused());
        vm.prank(issuer);
        g.unpause();
        assertFalse(g.paused());
    }

    function test_ownership_movesToAnotherWallet() public {
        vm.expectRevert("only owner");
        g.transferOwnership(eve);
        vm.prank(issuer);
        vm.expectRevert("zero address");
        g.transferOwnership(address(0));
        vm.prank(issuer);
        g.transferOwnership(bob);
        assertEq(g.owner(), bob);
        vm.prank(issuer);
        vm.expectRevert("only owner");
        g.pause();
    }

    function test_constructor_readsTheDecimalsAndRefusesAWrapperTheGatewayDidNotMake() public {
        assertEq(g.tokenDecimals(), 18);
        assertEq(g.wrappedDecimals(), 10);
        vm.expectRevert("not a gateway wrapper");
        new IssuerGate(issuer, s.token, address(gw), address(0xCAFE));
    }

    function test_theGateKeepsNoImmutables() public view {
        // Settings sit in storage so that every instance has the same runtime code (design section 7).
        assertEq(g.issuerToken(), s.token);
        assertEq(g.gateway(), address(gw));
        assertEq(g.wrappedToken(), wrapped);
    }
}
