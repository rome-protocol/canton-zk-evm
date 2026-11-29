// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {Gateway} from "gateway/Gateway.sol";
import {TrexFixture, ITrexToken, ITrexCompliance} from "./helpers/TrexFixture.sol";
import {BridgeFixture} from "./helpers/BridgeFixture.sol";
import {OstiaMessageGateway} from "../src/OstiaMessageGateway.sol";
import {InteropAddress} from "../src/InteropAddress.sol";
import {IssuerGate} from "../src/IssuerGate.sol";
import {RemoteGate} from "../src/RemoteGate.sol";
import {BackingFeed} from "../src/BackingFeed.sol";
import {ReserveCapModule} from "../src/ReserveCapModule.sol";
import {IERC3643Token} from "../src/interfaces/IERC3643.sol";

// A holder who is not approved on the destination, and a forged sender, as the gates see them through the real gateways and the real v12.2.3 bridges.
contract Forger {
    function send(OstiaMessageGateway gw, bytes calldata recipient, bytes calldata payload) external {
        gw.sendMessage(recipient, payload, new bytes[](0));
    }
}

interface IRegistryAdmin {
    function deleteIdentity(address wallet) external;
    function registerIdentity(address wallet, address identity, uint16 country) external;
}

interface IIdentityFactoryRead {
    function getIdentity(address wallet) external view returns (address);
}

// The issuer gate on Ostia and the remote gate on a second chain, each with its own real T-REX suite, joined by the message gateway over two real bridges:
// a deposit, a send out, a claim on the other chain, a send back and a redemption, with the supply rule checked after every step.
contract OstiaMessageGatewayWiredTest is TrexFixture, BridgeFixture {
    uint256 internal constant OSTIA = 770101;
    uint256 internal constant SEPOLIA = 11155111;

    Net internal netA;
    Net internal netB;
    OstiaMessageGateway internal gwA;
    OstiaMessageGateway internal gwB;
    Gateway internal gw;
    address internal wrapped;
    Suite internal a;
    Suite internal b;
    IssuerGate internal g;
    RemoteGate internal r;
    BackingFeed internal feedA;
    BackingFeed internal feedB;
    address internal alice = makeAddr("alice");
    address internal timelock = makeAddr("timelock");
    uint256 internal canton;
    string internal constant PARTY = "alice::1220aa";

    function setUp() public {
        _deployKyc();
        a = _newSuite(18, "ostia");
        b = _newSuite(18, "sepolia");
        netA = _newNet(75, makeAddr("gas token"));
        netB = _newNet(11, address(0));
        gwA = new OstiaMessageGateway(timelock, address(netA.bridge));
        gwB = new OstiaMessageGateway(timelock, address(netB.bridge));
        vm.chainId(OSTIA);
        vm.prank(timelock);
        gwA.addChain(SEPOLIA, 11, address(gwB), true);
        vm.chainId(SEPOLIA);
        vm.prank(timelock);
        gwB.addChain(OSTIA, 75, address(gwA), true);

        gw = new Gateway();
        wrapped = gw.register("Wrapped ACME", "ACME");
        g = new IssuerGate(issuer, a.token, address(gw), wrapped);
        r = new RemoteGate(issuer, b.token);
        feedA = new BackingFeed(issuer, 18, "ACME backing on Ostia");
        feedB = new BackingFeed(issuer, 18, "ACME backing on the second chain");
        ReserveCapModule cap = new ReserveCapModule();
        vm.startPrank(issuer);
        ITrexToken(a.token).addAgent(address(g));
        ITrexToken(b.token).addAgent(address(r));
        g.setRoute(1, address(gwA), InteropAddress.formatEvm(SEPOLIA, address(r)), 20, true);
        r.setRoute(1, address(gwB), InteropAddress.formatEvm(OSTIA, address(g)), 20, false);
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
        vm.chainId(OSTIA);
    }

    function _supply(Suite memory s) internal view returns (uint256) {
        return IERC3643Token(s.token).totalSupply();
    }

    function _bal(Suite memory s, address w) internal view returns (uint256) {
        return IERC3643Token(s.token).balanceOf(w);
    }

    // Canton holding = wrapped supply = wrapped in G = the token on Ostia + on the second chain + what is in flight (token units are 1e8 times the 10-decimal wrapped units).
    function _checkSupplyRule(uint256 inFlight) internal view {
        assertEq(IERC3643Token(wrapped).balanceOf(address(g)), canton, "wrapped in G is the Canton holding");
        assertEq(_supply(a) + _supply(b) + inFlight, canton * 1e8, "supply on every chain plus in flight is the backing");
    }

    function _label() internal view returns (string memory) {
        return string.concat("h1:", vm.toLowercase(vm.toString(alice)), ":n1");
    }

    function test_theWholeRoundTripOverTheRealBridgesKeepsTheSupplyRule() public {
        canton = 100e10;
        g.claimIn(PARTY, _label(), canton);
        _checkSupplyRule(0);

        vm.recordLogs();
        vm.prank(alice);
        g.sendOut(1, abi.encodePacked(alice), 40e18);
        Sent memory out = _collect(netA);
        _checkSupplyRule(40e18);

        vm.chainId(SEPOLIA);
        _deliver(netA, netB, out);
        _checkSupplyRule(0);
        assertEq(_bal(b, alice), 40e18);

        vm.recordLogs();
        vm.prank(alice);
        r.sendBack(1, abi.encodePacked(alice), 15e18);
        Sent memory back = _collect(netB);
        _checkSupplyRule(15e18);

        vm.chainId(OSTIA);
        _deliver(netB, netA, back);
        _checkSupplyRule(0);
        assertEq(_bal(a, alice), 75e18);
        assertEq(_bal(b, alice), 25e18);

        vm.prank(alice);
        g.redeem(60e18, PARTY);
        canton -= 60e10;
        _checkSupplyRule(0);
        assertEq(_bal(a, alice), 15e18);
    }

    function test_aMessageToAWalletNotApprovedThereWaitsForTheSameProof() public {
        canton = 10e10;
        g.claimIn(PARTY, _label(), canton);
        IRegistryAdmin(b.registry).deleteIdentity(alice);
        vm.recordLogs();
        vm.prank(alice);
        g.sendOut(1, abi.encodePacked(alice), 4e18);
        Sent memory out = _collect(netA);

        vm.chainId(SEPOLIA);
        Claim memory c = _claimOf(netA, netB, out);
        vm.expectRevert(MessageFailed.selector);
        _submit(netB, c);
        _checkSupplyRule(4e18);
        assertFalse(gwB.received(keccak256(abi.encode(OSTIA, uint256(1)))), "nothing was recorded");

        IRegistryAdmin(b.registry).registerIdentity(alice, IIdentityFactoryRead(b.idFactory).getIdentity(alice), 276);
        _submit(netB, c);
        _checkSupplyRule(0);
        assertEq(_bal(b, alice), 4e18);
    }

    function test_aMessageFromAnyoneButGIsNotTakenAsG() public {
        canton = 10e10;
        g.claimIn(PARTY, _label(), canton);
        // another contract on Ostia sends through the same gateway to R, with a payload that looks like G's
        Forger forger = new Forger();
        vm.recordLogs();
        forger.send(gwA, InteropAddress.formatEvm(SEPOLIA, address(r)), abi.encode(uint8(1), abi.encodePacked(alice), uint256(1e18), uint256(1)));
        Sent memory forged = _collect(netA);
        vm.chainId(SEPOLIA);
        Claim memory c = _claimOf(netA, netB, forged);
        vm.expectRevert(MessageFailed.selector);
        _submit(netB, c);
        assertEq(_supply(b), 0);
        assertEq(r.totalIn(), 0);
    }

    // The bridge's answer when the receiver reverts.
    error MessageFailed();
}
