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

// Three chains, each with its own real T-REX suite: Ostia with the issuer gate, Sepolia and X Layer each with a remote gate. A token pool joins Sepolia and X Layer
// (here a burn on one side and a mint on the other, as the pool does). A token that crossed by the pool goes back by the pool, never through the gate it did not come in by.
contract ThreeChainTest is TrexFixture {
    Gateway internal gw;
    address internal wrapped;
    Suite internal ostia;
    Suite internal sepolia;
    Suite internal xlayer;
    IssuerGate internal g;
    RemoteGate internal rSepolia;
    RemoteGate internal rXlayer;
    MockMessageGateway internal mgOstia;
    MockMessageGateway internal mgSepolia;
    MockMessageGateway internal mgXlayer;
    address internal alice = makeAddr("alice");
    address internal bob = makeAddr("bob");
    string internal constant PARTY = "alice::1220aa";

    function setUp() public {
        _deployKyc();
        ostia = _newSuite(18, "ostia");
        sepolia = _newSuite(18, "sepolia");
        xlayer = _newSuite(18, "xlayer");
        gw = new Gateway();
        wrapped = gw.register("Wrapped ACME", "ACME");
        g = new IssuerGate(issuer, ostia.token, address(gw), wrapped);
        rSepolia = new RemoteGate(issuer, sepolia.token);
        rXlayer = new RemoteGate(issuer, xlayer.token);
        mgOstia = new MockMessageGateway();
        mgSepolia = new MockMessageGateway();
        mgXlayer = new MockMessageGateway();
        BackingFeed feed = new BackingFeed(issuer, 18, "ACME backing on Ostia");
        ReserveCapModule cap = new ReserveCapModule();
        vm.startPrank(issuer);
        ITrexToken(ostia.token).addAgent(address(g));
        ITrexToken(sepolia.token).addAgent(address(rSepolia));
        ITrexToken(sepolia.token).addAgent(issuer); // the pool's role on each side
        ITrexToken(xlayer.token).addAgent(address(rXlayer));
        ITrexToken(xlayer.token).addAgent(issuer);
        g.setRoute(1, address(mgOstia), abi.encodePacked(address(rSepolia)), 20, true);
        g.setRoute(2, address(mgOstia), abi.encodePacked(address(rXlayer)), 20, true);
        rSepolia.setRoute(1, address(mgSepolia), abi.encodePacked(address(g)), 20, false);
        rXlayer.setRoute(1, address(mgXlayer), abi.encodePacked(address(g)), 20, false);
        g.setParty(alice, PARTY, true);
        feed.addChannel(address(g));
        ITrexCompliance(ostia.compliance).addModule(address(cap));
        ITrexCompliance(ostia.compliance).callModuleFunction(abi.encodeCall(ReserveCapModule.setFeed, (address(feed))), address(cap));
        vm.stopPrank();
        _approve(ostia, alice);
        _approve(sepolia, alice);
        _approve(xlayer, alice);
        _approve(ostia, bob);
        _approve(sepolia, bob);
        _approve(xlayer, bob);
    }

    function _bal(Suite memory s, address who) internal view returns (uint256) {
        return IERC3643Token(s.token).balanceOf(who);
    }

    function _pool(Suite memory from, Suite memory to, address who, uint256 amount) internal {
        vm.startPrank(issuer);
        ITrexToken(from.token).burn(who, amount);
        ITrexToken(to.token).mint(who, amount);
        vm.stopPrank();
    }

    function test_aTokenThatCrossedByThePoolCannotBeBurntIntoAReceiptTheIssuerGateMustRefuse() public {
        string memory label = string.concat("h1:", vm.toLowercase(vm.toString(alice)), ":n1");
        g.claimIn(PARTY, label, 100e10);
        // 40 go to Sepolia over route 1 and land.
        vm.prank(alice);
        g.sendOut(1, abi.encodePacked(alice), 40e18);
        (,, bytes memory out) = mgOstia.sent(0);
        mgSepolia.deliver(address(rSepolia), abi.encodePacked(address(g)), out);
        assertEq(_bal(sepolia, alice), 40e18);
        // Bob sends 10 to X Layer over route 2 and they land: route 2 has 10 out and 10 in on the other side.
        string memory bobLabel = string.concat("h1:", vm.toLowercase(vm.toString(bob)), ":n1");
        g.claimIn(PARTY, bobLabel, 10e10);
        vm.prank(bob);
        g.sendOut(2, abi.encodePacked(bob), 10e18);
        (,, bytes memory outX) = mgOstia.sent(1);
        mgXlayer.deliver(address(rXlayer), abi.encodePacked(address(g)), outX);

        // Alice crosses to X Layer by the pool and tries to send the 40 back through the X Layer gate.
        _pool(sepolia, xlayer, alice, 40e18);
        assertEq(_bal(xlayer, alice), 40e18);
        vm.prank(alice);
        vm.expectRevert("above amount received");
        rXlayer.sendBack(1, abi.encodePacked(alice), 40e18);
        assertEq(_bal(xlayer, alice), 40e18, "nothing is burnt there");
        assertEq(rXlayer.totalOut(), 0);
        assertEq(mgXlayer.count(), 0, "no receipt is made for the issuer gate to refuse");

        // Bob's own return of the 10 that came in over route 2 is untouched by Alice's attempt.
        vm.prank(bob);
        rXlayer.sendBack(1, abi.encodePacked(bob), 10e18);
        (,, bytes memory back) = mgXlayer.sent(0);
        mgOstia.deliver(address(g), abi.encodePacked(address(rXlayer)), back);
        assertEq(g.routeIn(2), 10e18);
        assertEq(_bal(ostia, bob), 10e18);

        // Alice sends the 40 back by the pool and then by the gate it came in by.
        _pool(xlayer, sepolia, alice, 40e18);
        vm.prank(alice);
        rSepolia.sendBack(1, abi.encodePacked(alice), 40e18);
        (,, bytes memory backS) = mgSepolia.sent(0);
        mgOstia.deliver(address(g), abi.encodePacked(address(rSepolia)), backS);
        assertEq(g.routeIn(1), 40e18);
        assertEq(g.routeIn(1), g.routeOut(1));
        assertEq(g.routeIn(2), g.routeOut(2));
        assertEq(_bal(ostia, alice), 100e18 - 40e18 + 40e18);
    }
}
