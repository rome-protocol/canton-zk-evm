// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {Gateway} from "gateway/Gateway.sol";
import {TrexFixture, ITrexToken, ITrexCompliance} from "./helpers/TrexFixture.sol";
import {MockMessageGateway} from "./helpers/Mocks.sol";
import {IssuerGate} from "../src/IssuerGate.sol";
import {RemoteGate} from "../src/RemoteGate.sol";
import {BackingFeed} from "../src/BackingFeed.sol";
import {ReserveCapModule} from "../src/ReserveCapModule.sol";
import {IERC3643Token} from "../src/interfaces/IERC3643.sol";

// Two chains, each with its own real T-REX suite, joined by the gates: a deposit, a send out, a send back and a redemption, with the supply rule
// (Canton holding = wrapped supply = the issuer's token on every chain plus what is in flight) checked after every step.
contract EndToEndTest is TrexFixture {
    Gateway internal gw;
    address internal wrapped;
    Suite internal a; // Ostia
    Suite internal b; // a remote chain
    IssuerGate internal g;
    RemoteGate internal r;
    BackingFeed internal feedA;
    BackingFeed internal feedB;
    MockMessageGateway internal mgA;
    MockMessageGateway internal mgB;
    address internal alice = makeAddr("alice");
    uint256 internal canton; // the Canton holding at the gateway party, in 10 decimals
    uint256 internal sentCount;
    uint256 internal backSent;
    string internal constant PARTY = "alice::1220aa";

    function setUp() public {
        _deployKyc();
        a = _newSuite(18, "ostia");
        b = _newSuite(18, "remote");
        gw = new Gateway();
        wrapped = gw.register("Wrapped ACME", "ACME");
        g = new IssuerGate(issuer, a.token, address(gw), wrapped);
        r = new RemoteGate(issuer, b.token);
        mgA = new MockMessageGateway();
        mgB = new MockMessageGateway();
        feedA = new BackingFeed(issuer, 18, "ACME backing on Ostia");
        feedB = new BackingFeed(issuer, 18, "ACME backing on the remote chain");
        ReserveCapModule cap = new ReserveCapModule();
        vm.startPrank(issuer);
        ITrexToken(a.token).addAgent(address(g));
        ITrexToken(b.token).addAgent(address(r));
        g.setRoute(1, address(mgA), abi.encodePacked(address(r)), 20, true);
        r.setRoute(1, address(mgB), abi.encodePacked(address(g)), 20, false);
        g.setParty(alice, PARTY, true);
        feedA.addChannel(address(g));
        feedB.addChannel(address(r));
        ITrexCompliance(a.compliance).addModule(address(cap));
        ITrexCompliance(b.compliance).addModule(address(cap));
        ITrexCompliance(a.compliance).callModuleFunction(abi.encodeCall(ReserveCapModule.setFeed, (address(feedA))), address(cap));
        ITrexCompliance(b.compliance).callModuleFunction(abi.encodeCall(ReserveCapModule.setFeed, (address(feedB))), address(cap));
        vm.stopPrank();
        _approve(a, alice);
        _approve(b, alice);
    }

    function _supply(Suite memory s) internal view returns (uint256) {
        return IERC3643Token(s.token).totalSupply();
    }

    // Canton holding = wrapped supply = wrapped in G = Ostia supply + remote supply + what is in flight, all in token units (x 1e8).
    function _checkSupplyRule(uint256 inFlight) internal view {
        assertEq(IERC3643Token(wrapped).balanceOf(address(g)), canton, "wrapped in G is the Canton holding");
        assertEq(_supply(a) + _supply(b) + inFlight, canton * 1e8, "supply on every chain plus in flight is the backing");
        (, int256 ansA,,,) = feedA.latestRoundData();
        (, int256 ansB,,,) = feedB.latestRoundData();
        assertEq(uint256(ansA), canton * 1e8 - _supply(b) - inFlight, "Ostia's feed: the backing less what is out");
        assertEq(uint256(ansB), _supply(b), "the remote feed: what came in less what went back");
    }

    function _deliverOut() internal {
        (,, bytes memory payload) = mgA.sent(sentCount);
        ++sentCount;
        mgB.deliver(address(r), abi.encodePacked(address(g)), payload);
    }

    function _deliverBack() internal {
        (,, bytes memory payload) = mgB.sent(backSent);
        ++backSent;
        mgA.deliver(address(g), abi.encodePacked(address(r)), payload);
    }

    function test_theWholeRoundTripKeepsTheSupplyRule() public {
        string memory label = string.concat("h1:", vm.toLowercase(vm.toString(alice)), ":n1");
        canton = 100e10;
        g.claimIn(PARTY, label, canton);
        _checkSupplyRule(0);

        vm.prank(alice);
        g.sendOut(1, abi.encodePacked(alice), 40e18);
        _checkSupplyRule(40e18);

        _deliverOut();
        _checkSupplyRule(0);
        assertEq(IERC3643Token(b.token).balanceOf(alice), 40e18);

        vm.prank(alice);
        r.sendBack(1, abi.encodePacked(alice), 15e18);
        _checkSupplyRule(15e18);

        _deliverBack();
        _checkSupplyRule(0);
        assertEq(IERC3643Token(a.token).balanceOf(alice), 75e18);
        assertEq(IERC3643Token(b.token).balanceOf(alice), 25e18);

        vm.prank(alice);
        g.redeem(60e18, PARTY);
        canton -= 60e10;
        _checkSupplyRule(0);
        assertEq(IERC3643Token(a.token).balanceOf(alice), 15e18);
    }

    function test_aMessageThatCannotLandWaitsAndTheBackingStaysCounted() public {
        string memory label = string.concat("h1:", vm.toLowercase(vm.toString(alice)), ":n1");
        canton = 10e10;
        g.claimIn(PARTY, label, canton);
        // alice's identity on the remote chain loses its record: the claim there reverts and stays claimable.
        ITrexRegistryDelete(b.registry).deleteIdentity(alice);
        vm.prank(alice);
        g.sendOut(1, abi.encodePacked(alice), 4e18);
        (,, bytes memory payload) = mgA.sent(0);
        vm.expectRevert();
        mgB.deliver(address(r), abi.encodePacked(address(g)), payload);
        _checkSupplyRule(4e18);
        _approve2(alice);
        mgB.deliver(address(r), abi.encodePacked(address(g)), payload);
        _checkSupplyRule(0);
    }

    function _approve2(address wallet) internal {
        // The wallet keeps its identity and claim on the remote chain; the issuer registers it again.
        address id = IFactoryRead(b.idFactory).getIdentity(wallet);
        ITrexRegistryDelete(b.registry).registerIdentity(wallet, id, 276);
    }
}

interface ITrexRegistryDelete {
    function deleteIdentity(address wallet) external;
    function registerIdentity(address wallet, address identity, uint16 country) external;
}

interface IFactoryRead {
    function getIdentity(address wallet) external view returns (address);
}
