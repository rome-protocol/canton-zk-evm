// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {GateBase} from "./GateBase.sol";
import {IERC7786Recipient} from "./interfaces/IERC7786.sol";

/// @notice The remote gate on another chain: it mints the issuer's token on a message from the issuer gate and burns it to send back.
/// It is the token's minter there, and its net inflow is that chain's backing.
contract RemoteGate is GateBase {
    constructor(address owner_, address token_) GateBase(owner_, token_) {}

    /// @notice Burns the caller's tokens and sends them back over route `routeId` to `recipient`, never more than came in over that route.
    function sendBack(uint256 routeId, bytes calldata recipient, uint256 amount) external {
        _sendOut(routeId, recipient, amount);
    }

    /// @dev Tokens that came another way (a pool) go back that way, so nothing is burnt into a receipt the issuer gate must refuse.
    function _checkSend(uint256 routeId, uint256 amount) internal view override {
        require(routeOut[routeId] + amount <= routeIn[routeId], "above amount received");
    }

    /// @notice ERC-7786 receipt: mints to the wallet in a message from the route's peer.
    function receiveMessage(bytes32, bytes calldata sender, bytes calldata payload) external payable returns (bytes4) {
        _receive(sender, payload, false);
        return IERC7786Recipient.receiveMessage.selector;
    }

    /// @notice What came in, net of what went back; negative when more went back than came in.
    function netInflow() external view returns (int256) {
        return int256(totalIn) - int256(totalOut);
    }
}
