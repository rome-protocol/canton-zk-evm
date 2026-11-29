// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {IERC7786GatewaySource, IERC7786Recipient} from "../../src/interfaces/IERC7786.sol";
import {IComplianceModule} from "../../src/interfaces/IComplianceModule.sol";
import {IAggregatorV3} from "../../src/interfaces/IAggregatorV3.sol";
import {IBackingChannel} from "../../src/interfaces/IBackingChannel.sol";

// An ERC-7786 gateway that keeps what it is sent and lets a test deliver a message to a recipient.
contract MockMessageGateway is IERC7786GatewaySource {
    struct Sent {
        address from;
        bytes recipient;
        bytes payload;
    }

    Sent[] public sent;
    uint256 public delivered;

    function supportsAttribute(bytes4) external pure returns (bool) {
        return false;
    }

    function sendMessage(bytes calldata recipient, bytes calldata payload, bytes[] calldata) external payable returns (bytes32 sendId) {
        require(msg.value == 0, "value");
        sent.push(Sent(msg.sender, recipient, payload));
        return bytes32(sent.length);
    }

    function count() external view returns (uint256) {
        return sent.length;
    }

    function deliver(address to, bytes memory sender, bytes memory payload) external returns (bytes4) {
        return IERC7786Recipient(to).receiveMessage(bytes32(++delivered), sender, payload);
    }
}

// A compliance module a test switches on and off, to stand for any rule that refuses a move.
contract BlockModule is IComplianceModule {
    bool public blocked;
    mapping(address => bool) public isComplianceBound;

    function setBlocked(bool value) external {
        blocked = value;
    }

    function bindCompliance(address compliance) external {
        isComplianceBound[compliance] = true;
    }

    function unbindCompliance(address compliance) external {
        isComplianceBound[compliance] = false;
    }

    function moduleTransferAction(address, address, uint256) external {}
    function moduleMintAction(address, uint256) external {}
    function moduleBurnAction(address, uint256) external {}

    function moduleCheck(address, address, uint256, address) external view returns (bool) {
        return !blocked;
    }

    function canComplianceBind(address) external pure returns (bool) {
        return true;
    }

    function isPlugAndPlay() external pure returns (bool) {
        return true;
    }

    function name() external pure returns (string memory) {
        return "BlockModule";
    }
}

// A channel with a number a test sets.
contract MockChannel is IBackingChannel {
    uint256 public value;
    bool public broken;

    function set(uint256 v) external {
        value = v;
    }

    function setBroken(bool b) external {
        broken = b;
    }

    function netInflow() external view returns (uint256) {
        require(!broken, "broken");
        return value;
    }
}

// A feed with an answer a test sets, or one that reverts.
contract MockFeed is IAggregatorV3 {
    int256 public answer;
    bool public broken;

    function set(int256 a) external {
        answer = a;
    }

    function setBroken(bool b) external {
        broken = b;
    }

    function decimals() external pure returns (uint8) {
        return 18;
    }

    function description() external pure returns (string memory) {
        return "mock";
    }

    function version() external pure returns (uint256) {
        return 1;
    }

    function getRoundData(uint80) external view returns (uint80, int256, uint256, uint256, uint80) {
        return latestRoundData();
    }

    function latestRoundData() public view returns (uint80, int256, uint256, uint256, uint80) {
        require(!broken, "broken");
        return (1, answer, block.timestamp, block.timestamp, 1);
    }
}
