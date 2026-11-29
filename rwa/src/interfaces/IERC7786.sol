// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

// ERC-7786 (cross-chain messaging gateway), as OpenZeppelin 5.7.0 draft-IERC7786.sol declares it, which T-REX 5.0.0 imports.
// Senders and recipients are opaque bytes here (ERC-7930 interoperable addresses); a test checks that the selectors match the pinned file.

interface IERC7786GatewaySource {
    event MessageSent(bytes32 indexed sendId, bytes sender, bytes recipient, bytes payload, uint256 value, bytes[] attributes);

    function supportsAttribute(bytes4 selector) external view returns (bool);

    function sendMessage(bytes calldata recipient, bytes calldata payload, bytes[] calldata attributes) external payable returns (bytes32 sendId);
}

interface IERC7786Recipient {
    function receiveMessage(bytes32 receiveId, bytes calldata sender, bytes calldata payload) external payable returns (bytes4);
}
