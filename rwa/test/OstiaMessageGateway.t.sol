// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {Vm} from "forge-std/Vm.sol";
import {BridgeFixture} from "./helpers/BridgeFixture.sol";
import {OstiaMessageGateway} from "../src/OstiaMessageGateway.sol";
import {InteropAddress} from "../src/InteropAddress.sol";
import {IERC7786Recipient} from "../src/interfaces/IERC7786.sol";

// A contract on a chain that sends through the gateway.
contract Sender {
    function send(OstiaMessageGateway gw, bytes calldata recipient, bytes calldata payload) external payable returns (bytes32) {
        return gw.sendMessage{value: msg.value}(recipient, payload, new bytes[](0));
    }
}

// A recipient that records what the gateway hands it.
contract Recorder is IERC7786Recipient {
    bytes32 public lastId;
    bytes public lastSender;
    bytes public lastPayload;
    uint256 public calls;
    bool public refuse;
    bytes4 public answer = IERC7786Recipient.receiveMessage.selector;

    function setRefuse(bool value) external {
        refuse = value;
    }

    function setAnswer(bytes4 value) external {
        answer = value;
    }

    function receiveMessage(bytes32 id, bytes calldata sender, bytes calldata payload) external payable returns (bytes4) {
        require(!refuse, "recipient refuses");
        lastId = id;
        lastSender = sender;
        lastPayload = payload;
        ++calls;
        return answer;
    }
}

// The gateway between two real v12.2.3 bridges: Ostia (a gas-token network, chain 770101, network 75) and a second chain (chain 11155111, network 11).
contract OstiaMessageGatewayTest is BridgeFixture {
    uint256 internal constant OSTIA = 770101;
    uint256 internal constant SEPOLIA = 11155111;
    uint32 internal constant OSTIA_NET = 75;
    uint32 internal constant SEPOLIA_NET = 11;

    Net internal a; // Ostia
    Net internal b; // the second chain
    OstiaMessageGateway internal gwA;
    OstiaMessageGateway internal gwB;
    Sender internal sender;
    Recorder internal recorder;
    address internal timelock = makeAddr("timelock");
    address internal stranger = makeAddr("stranger");

    event MessageSent(bytes32 indexed sendId, bytes sender, bytes recipient, bytes payload, uint256 value, bytes[] attributes);
    event ChainAdded(uint256 indexed chainId, uint32 network, address peer, bool forceUpdate);
    event MessageReceived(bytes32 indexed receiveId, uint256 indexed chainId, address sender, address recipient);

    // The bridge's answer when the receiver reverts, and when the leaf was claimed already.
    error MessageFailed();
    error AlreadyClaimed();

    function setUp() public {
        a = _newNet(OSTIA_NET, makeAddr("gas token"));
        b = _newNet(SEPOLIA_NET, address(0));
        gwA = new OstiaMessageGateway(timelock, address(a.bridge));
        gwB = new OstiaMessageGateway(timelock, address(b.bridge));
        vm.startPrank(timelock);
        gwA.addChain(SEPOLIA, SEPOLIA_NET, address(gwB), true);
        gwB.addChain(OSTIA, OSTIA_NET, address(gwA), true);
        vm.stopPrank();
        sender = new Sender();
        recorder = new Recorder();
        vm.chainId(OSTIA);
    }

    function _to(address who) internal pure returns (bytes memory) {
        return InteropAddress.formatEvm(SEPOLIA, who);
    }

    function _send(bytes memory payload) internal returns (Sent memory e) {
        vm.recordLogs();
        sender.send(gwA, _to(address(recorder)), payload);
        e = _collect(a);
    }

    // ----- sending -----

    function test_send_putsTheMessageOnTheBridge() public {
        bytes memory payload = hex"c0ffee";
        vm.expectEmit(address(gwA));
        emit MessageSent(keccak256(abi.encode(OSTIA, uint256(1))), InteropAddress.formatEvm(OSTIA, address(sender)), _to(address(recorder)), payload, 0, new bytes[](0));
        Sent memory e = _send(payload);
        assertEq(e.originNetwork, OSTIA_NET);
        assertEq(e.originAddress, address(gwA), "the bridge's origin is the gateway");
        assertEq(e.destinationNetwork, SEPOLIA_NET);
        assertEq(e.destinationAddress, address(gwB), "it goes to the peer gateway, not the recipient");
        assertEq(e.amount, 0);
        assertEq(e.metadata, abi.encode(uint256(1), address(sender), address(recorder), payload));
        assertEq(gwA.nonce(), 1);
    }

    function test_send_returnsTheIdTheDestinationWillUse() public {
        vm.recordLogs();
        bytes32 id = sender.send(gwA, _to(address(recorder)), "x");
        _deliver(a, b, _collect(a));
        vm.chainId(SEPOLIA);
        assertEq(id, recorder.lastId());
        assertTrue(id != bytes32(0));
    }

    function test_send_refusesValue() public {
        vm.deal(address(this), 1 ether);
        vm.expectRevert("no value");
        sender.send{value: 1}(gwA, _to(address(recorder)), "x");
    }

    function test_send_refusesAnAttribute() public {
        bytes[] memory attributes = new bytes[](1);
        attributes[0] = hex"11223344aa";
        vm.expectRevert(abi.encodeWithSelector(OstiaMessageGateway.UnsupportedAttribute.selector, bytes4(0x11223344)));
        gwA.sendMessage(_to(address(recorder)), "x", attributes);
        assertFalse(gwA.supportsAttribute(0x11223344));
    }

    function test_send_refusesAChainThatIsNotInTheTable() public {
        vm.expectRevert("unknown chain");
        gwA.sendMessage(InteropAddress.formatEvm(1, address(recorder)), "x", new bytes[](0));
    }

    function test_send_refusesABadOrZeroRecipient() public {
        vm.expectRevert("bad address");
        gwA.sendMessage(hex"0001", "x", new bytes[](0));
        vm.expectRevert("zero recipient");
        gwA.sendMessage(_to(address(0)), "x", new bytes[](0));
    }

    function test_send_eachMessageHasItsOwnNonce() public {
        Sent memory e1 = _send("one");
        Sent memory e2 = _send("two");
        assertEq(e1.metadata, abi.encode(uint256(1), address(sender), address(recorder), bytes("one")));
        assertEq(e2.metadata, abi.encode(uint256(2), address(sender), address(recorder), bytes("two")));
    }

    // ----- receiving, through the real bridge -----

    function test_claim_handsTheRecipientTheSenderAndThePayload() public {
        Sent memory e = _send(hex"c0ffee");
        vm.chainId(SEPOLIA);
        bytes32 id = keccak256(abi.encode(OSTIA, uint256(1)));
        vm.recordLogs();
        _deliver(a, b, e);
        Vm.Log[] memory logs = vm.getRecordedLogs();
        uint256 seen;
        for (uint256 i = 0; i < logs.length; i++) {
            if (logs[i].emitter != address(gwB)) continue;
            ++seen;
            assertEq(logs[i].topics[0], MessageReceived.selector);
            assertEq(logs[i].topics[1], id);
            assertEq(uint256(logs[i].topics[2]), OSTIA);
            assertEq(logs[i].data, abi.encode(address(sender), address(recorder)));
        }
        assertEq(seen, 1);
        assertEq(recorder.calls(), 1);
        assertEq(recorder.lastId(), id);
        assertEq(recorder.lastSender(), InteropAddress.formatEvm(OSTIA, address(sender)), "the sender as an ERC-7930 address of the origin chain");
        assertEq(recorder.lastPayload(), hex"c0ffee");
    }

    function test_claim_inAnyOrder() public {
        Sent memory e1 = _send("one");
        Sent memory e2 = _send("two");
        vm.chainId(SEPOLIA);
        _deliver(a, b, e2);
        assertEq(recorder.lastPayload(), "two");
        _deliver(a, b, e1);
        assertEq(recorder.lastPayload(), "one");
        assertEq(recorder.calls(), 2);
    }

    function test_claim_theSameMessageNeverRunsTwice() public {
        Sent memory e = _send("x");
        vm.chainId(SEPOLIA);
        Claim memory c = _claimOf(a, b, e);
        _submit(b, c);
        assertEq(recorder.calls(), 1);
        // the bridge's own nullifier
        vm.expectRevert(AlreadyClaimed.selector);
        _submit(b, c);
        // the chain's global exit root remover unsets the claim, and the leaf can be claimed again: the gateway's own record stops it
        uint256[] memory unset = new uint256[](1);
        unset[0] = c.globalIndex;
        b.bridge.unsetMultipleClaims(unset);
        vm.expectRevert(MessageFailed.selector);
        _submit(b, c);
        assertEq(recorder.calls(), 1);
        // and the gateway's own reason, read directly
        vm.prank(address(b.bridge));
        vm.expectRevert("already received");
        gwB.onMessageReceived(address(gwA), OSTIA_NET, e.metadata);
    }

    function test_claim_aRevertingRecipientLeavesTheMessageClaimable() public {
        Sent memory e = _send("x");
        vm.chainId(SEPOLIA);
        recorder.setRefuse(true);
        Claim memory c = _claimOf(a, b, e);
        vm.expectRevert(MessageFailed.selector);
        _submit(b, c);
        recorder.setRefuse(false);
        _submit(b, c);
        assertEq(recorder.calls(), 1);
    }

    function test_claim_aRecipientThatAnswersWrongIsRefused() public {
        Sent memory e = _send("x");
        vm.chainId(SEPOLIA);
        recorder.setAnswer(0xdeadbeef);
        Claim memory c = _claimOf(a, b, e);
        vm.expectRevert(MessageFailed.selector);
        _submit(b, c);
        vm.prank(address(b.bridge));
        vm.expectRevert("bad recipient");
        gwB.onMessageReceived(address(gwA), OSTIA_NET, e.metadata);
        // the refused message was not recorded as received
        assertFalse(gwB.received(keccak256(abi.encode(OSTIA, uint256(1)))));
        recorder.setAnswer(IERC7786Recipient.receiveMessage.selector);
        _submit(b, c);
        assertEq(recorder.calls(), 1);
    }

    function test_claim_aRecipientWithNoCodeIsRefused() public {
        vm.recordLogs();
        sender.send(gwA, _to(makeAddr("a wallet")), "x");
        Sent memory e = _collect(a);
        vm.chainId(SEPOLIA);
        Claim memory c = _claimOf(a, b, e);
        vm.expectRevert(MessageFailed.selector);
        _submit(b, c);
    }

    function test_claim_aMessageThatDidNotComeFromThePeerGatewayIsRefused() public {
        // anyone can send a message to the gateway through the bridge, naming it as the destination; its origin is that sender, not the peer
        address attacker = makeAddr("attacker");
        vm.recordLogs();
        vm.prank(attacker);
        a.bridge.bridgeMessage(SEPOLIA_NET, address(gwB), false, abi.encode(uint256(1), attacker, address(recorder), bytes("forged")));
        Sent memory e = _collect(a);
        vm.chainId(SEPOLIA);
        Claim memory c = _claimOf(a, b, e);
        vm.expectRevert(MessageFailed.selector);
        _submit(b, c);
        assertEq(recorder.calls(), 0);
        vm.prank(address(b.bridge));
        vm.expectRevert("unknown origin");
        gwB.onMessageReceived(attacker, OSTIA_NET, e.metadata);
    }

    function test_claim_aMessageFromANetworkNotInTheTableIsRefused() public {
        vm.chainId(SEPOLIA);
        vm.prank(address(b.bridge));
        vm.expectRevert("unknown origin");
        gwB.onMessageReceived(address(gwA), 99, abi.encode(uint256(1), address(sender), address(recorder), bytes("x")));
    }

    function test_receive_onlyTheBridgeCalls() public {
        bytes memory data = abi.encode(uint256(1), address(sender), address(recorder), bytes("x"));
        vm.expectRevert("not the bridge");
        gwB.onMessageReceived(address(gwA), OSTIA_NET, data);
        vm.prank(address(a.bridge));
        vm.expectRevert("not the bridge");
        gwB.onMessageReceived(address(gwA), OSTIA_NET, data);
    }

    function test_receive_takesNoValue() public {
        vm.deal(address(b.bridge), 1);
        vm.prank(address(b.bridge));
        vm.expectRevert("no value");
        gwB.onMessageReceived{value: 1}(address(gwA), OSTIA_NET, abi.encode(uint256(1), address(sender), address(recorder), bytes("x")));
    }

    // ----- the chain table -----

    function test_table_rowsAreAddOnly() public {
        vm.startPrank(timelock);
        vm.expectRevert("bad chain");
        gwA.addChain(SEPOLIA, 12, makeAddr("another peer"), true); // the chain is already a row
        vm.expectRevert("bad chain");
        gwA.addChain(5, SEPOLIA_NET, makeAddr("another peer"), true); // the network is already a row
        vm.stopPrank();
        (uint32 network, address peer, bool force) = gwA.chains(SEPOLIA);
        assertEq(network, SEPOLIA_NET);
        assertEq(peer, address(gwB));
        assertTrue(force);
        assertEq(gwA.chainOf(SEPOLIA_NET), SEPOLIA);
    }

    function test_table_aNewRowCannotSpeakForAnExistingRoute() public {
        address peer = makeAddr("a new chain's gateway");
        vm.expectEmit(address(gwA));
        emit ChainAdded(1952, 3, peer, false);
        vm.prank(timelock);
        gwA.addChain(1952, 3, peer, false);
        // a message from network 3 is taken as chain 1952 only, never as Sepolia
        vm.chainId(OSTIA);
        vm.prank(address(a.bridge));
        vm.expectRevert("unknown origin");
        gwA.onMessageReceived(address(gwB), 3, abi.encode(uint256(1), address(sender), address(recorder), bytes("x")));
    }

    function test_table_refusesBadRows() public {
        vm.startPrank(timelock);
        vm.expectRevert("bad chain");
        gwA.addChain(0, 3, makeAddr("p"), true);
        vm.expectRevert("bad chain");
        gwA.addChain(OSTIA, 3, makeAddr("p"), true); // its own chain
        vm.expectRevert("bad chain");
        gwA.addChain(5, 3, address(0), true);
        vm.stopPrank();
    }

    function test_table_networkZeroIsARow() public {
        // Ethereum's own bridge is network 0
        vm.prank(timelock);
        gwA.addChain(1, 0, makeAddr("mainnet gateway"), true);
        assertEq(gwA.chainOf(0), 1);
    }

    function test_table_onlyTheOwnerAdds() public {
        vm.prank(stranger);
        vm.expectRevert("only owner");
        gwA.addChain(5, 3, makeAddr("p"), true);
    }

    function test_theGatewayHasNoOtherSetting() public view {
        assertEq(gwA.owner(), timelock);
        assertEq(gwA.bridge(), address(a.bridge));
        assertEq(address(gwA).codehash, address(gwB).codehash, "the same runtime code on every chain");
    }
}
