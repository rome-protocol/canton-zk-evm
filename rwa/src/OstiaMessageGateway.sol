// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {Owned} from "./Owned.sol";
import {InteropAddress} from "./InteropAddress.sol";
import {IERC7786GatewaySource, IERC7786Recipient} from "./interfaces/IERC7786.sol";
import {IBridge, IBridgeMessageReceiver} from "./interfaces/IBridge.sol";

/// @notice An ERC-7786 gateway over the chain's bridge messages; it moves no tokens, takes no value, and its only setting is the add-only chain table.
contract OstiaMessageGateway is Owned, IERC7786GatewaySource, IBridgeMessageReceiver {
    struct Chain {
        uint32 network;
        address peer;
        bool forceUpdate;
    }

    address public bridge;
    uint256 public nonce;
    /// @notice The table by chain id: the chain's network id on the bridge, its gateway, and whether a send asks the bridge to update the global exit root.
    mapping(uint256 => Chain) public chains;
    mapping(uint32 => uint256) public chainOf;
    mapping(bytes32 => bool) public received;

    error UnsupportedAttribute(bytes4 selector);

    event ChainAdded(uint256 indexed chainId, uint32 network, address peer, bool forceUpdate);
    event MessageReceived(bytes32 indexed receiveId, uint256 indexed chainId, address sender, address recipient);

    constructor(address owner_, address bridge_) Owned(owner_) {
        require(bridge_ != address(0), "zero address");
        bridge = bridge_;
    }

    /// @notice Adds a chain to the table; a row, once added, is never changed or removed.
    function addChain(uint256 chainId, uint32 network, address peer, bool forceUpdate) external onlyOwner {
        require(chainId != 0 && chainId != block.chainid && peer != address(0) && chains[chainId].peer == address(0) && chainOf[network] == 0, "bad chain");
        chains[chainId] = Chain(network, peer, forceUpdate);
        chainOf[network] = chainId;
        emit ChainAdded(chainId, network, peer, forceUpdate);
    }

    /// @notice No attribute is supported.
    function supportsAttribute(bytes4) external pure returns (bool) {
        return false;
    }

    /// @notice Sends `payload` to an ERC-7930 recipient on a chain of the table as a bridge message to the peer gateway; the claim there hands the recipient the same id.
    function sendMessage(bytes calldata recipient, bytes calldata payload, bytes[] calldata attributes) external payable returns (bytes32 sendId) {
        require(msg.value == 0, "no value");
        if (attributes.length != 0) revert UnsupportedAttribute(bytes4(attributes[0]));
        (uint256 chainId, address to) = InteropAddress.parseEvm(recipient);
        require(to != address(0), "zero recipient");
        Chain memory chain = chains[chainId];
        require(chain.peer != address(0), "unknown chain");
        sendId = keccak256(abi.encode(block.chainid, _bridge(chain, to, payload)));
        emit MessageSent(sendId, InteropAddress.formatEvm(block.chainid, msg.sender), recipient, payload, 0, attributes);
    }

    /// @dev The bridge message to the peer gateway, with this gateway's next nonce; returns the nonce.
    function _bridge(Chain memory chain, address to, bytes calldata payload) internal returns (uint256 n) {
        n = ++nonce;
        IBridge(bridge).bridgeMessage(chain.network, chain.peer, chain.forceUpdate, abi.encode(n, msg.sender, to, payload));
    }

    /// @notice The bridge's call on a claimed message from the peer gateway of a table chain; it runs once, and a recipient that reverts leaves the claim open.
    function onMessageReceived(address originAddress, uint32 originNetwork, bytes calldata data) external payable {
        require(msg.sender == bridge, "not the bridge");
        require(msg.value == 0, "no value");
        uint256 chainId = chainOf[originNetwork];
        require(chainId != 0 && originAddress == chains[chainId].peer, "unknown origin");
        (uint256 n, address sender, address recipient, bytes memory payload) = abi.decode(data, (uint256, address, address, bytes));
        bytes32 id = keccak256(abi.encode(chainId, n));
        require(!received[id], "already received");
        received[id] = true;
        require(IERC7786Recipient(recipient).receiveMessage(id, InteropAddress.formatEvm(chainId, sender), payload) == IERC7786Recipient.receiveMessage.selector, "bad recipient");
        emit MessageReceived(id, chainId, sender, recipient);
    }
}
