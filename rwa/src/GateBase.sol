// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {Owned} from "./Owned.sol";
import {IERC3643Token, IERC3643IdentityRegistry} from "./interfaces/IERC3643.sol";
import {IERC7786GatewaySource, IERC7786Recipient} from "./interfaces/IERC7786.sol";
import {IBackingChannel} from "./interfaces/IBackingChannel.sol";

/// @notice What the issuer's gates share: the owner's settings, the pause, the routes to other chains and the messages over them.
/// A message is (version, recipient, amount, nonce) with the recipient as bytes and the amount in the token's units.
abstract contract GateBase is Owned, IERC7786Recipient, IBackingChannel {
    struct Route {
        address gateway;
        bytes peer;
        uint8 recipientLength;
        bool preCheck;
    }

    uint8 internal constant VERSION = 1;

    address public issuerToken;
    bool public paused;
    uint256 public nonce;
    uint256 public totalOut;
    uint256 public totalIn;
    mapping(uint256 => Route) public routes;
    mapping(bytes32 => uint256) public routeOf;
    mapping(uint256 => uint256) public routeOut;
    mapping(uint256 => uint256) public routeIn;
    mapping(bytes32 => bool) internal _seen;

    event Paused();
    event Unpaused();
    event RouteSet(uint256 indexed id, address gateway, bytes peer, uint8 recipientLength, bool preCheck);
    event RouteClosed(uint256 indexed id);
    event SentOut(uint256 indexed routeId, address indexed holder, bytes recipient, uint256 amount, uint256 nonce);
    event Received(uint256 indexed routeId, address indexed wallet, uint256 amount, uint256 nonce);

    constructor(address owner_, address token_) Owned(owner_) {
        require(token_ != address(0), "zero address");
        issuerToken = token_;
    }

    /// @notice Stops claims, sends and receipts of messages; a message that finds the gate paused waits and can be claimed again.
    function pause() external onlyOwner {
        paused = true;
        emit Paused();
    }

    function unpause() external onlyOwner {
        paused = false;
        emit Unpaused();
    }

    /// @notice Opens or changes route `id`: the gateway that carries its messages, the peer on the other side (an opaque address), the length of a recipient
    /// on that chain, and whether a recipient must be verified for the token here (only for a 20-byte wallet that has the same address on both chains).
    /// The check is a proxy: it reads only this chain's identity registry, the destination chain's registry decides, and a message to a wallet not approved there waits until that wallet is approved.
    function setRoute(uint256 id, address gateway, bytes calldata peer, uint8 recipientLength, bool preCheck) external onlyOwner {
        require(id != 0 && gateway != address(0) && peer.length != 0 && recipientLength != 0 && (!preCheck || recipientLength == 20), "bad route");
        bytes32 peerHash = keccak256(peer);
        uint256 holder = routeOf[peerHash];
        require(holder == 0 || holder == id, "route peer in use");
        Route storage old = routes[id];
        if (old.gateway != address(0)) delete routeOf[keccak256(old.peer)];
        routes[id] = Route(gateway, peer, recipientLength, preCheck);
        routeOf[peerHash] = id;
        emit RouteSet(id, gateway, peer, recipientLength, preCheck);
    }

    /// @notice Closes a route: nothing is sent or received over it; its counters stay.
    function closeRoute(uint256 id) external onlyOwner {
        Route storage route = routes[id];
        require(route.gateway != address(0), "no route");
        delete routeOf[keccak256(route.peer)];
        delete routes[id];
        emit RouteClosed(id);
    }

    /// @dev The holder's burn and the message: refused when the gate or the token is paused, the holder is frozen or the amount is above the free balance.
    function _sendOut(uint256 routeId, bytes calldata recipient, uint256 amount) internal {
        require(!paused, "paused");
        Route storage route = routes[routeId];
        require(route.gateway != address(0), "no route");
        require(recipient.length == route.recipientLength, "bad recipient");
        _checkHolder(msg.sender, amount);
        if (route.preCheck) {
            require(IERC3643IdentityRegistry(IERC3643Token(issuerToken).identityRegistry()).isVerified(address(bytes20(recipient))), "not verified");
        }
        IERC3643Token(issuerToken).burn(msg.sender, amount);
        routeOut[routeId] += amount;
        totalOut += amount;
        uint256 n = ++nonce;
        IERC7786GatewaySource(route.gateway).sendMessage(route.peer, abi.encode(VERSION, recipient, amount, n), new bytes[](0));
        emit SentOut(routeId, msg.sender, recipient, amount, n);
    }

    /// @dev A message in: from the route's gateway and peer only, once per nonce, counted in before the mint. `bounded` refuses more than was sent out on the route.
    function _receive(bytes calldata sender, bytes calldata payload, bool bounded) internal {
        require(!paused, "paused");
        require(msg.value == 0, "no value");
        uint256 id = routeOf[keccak256(sender)];
        require(id != 0 && msg.sender == routes[id].gateway, "unknown sender");
        (uint8 version, bytes memory recipient, uint256 amount, uint256 n) = abi.decode(payload, (uint8, bytes, uint256, uint256));
        require(version == VERSION && recipient.length == 20 && amount != 0, "bad message");
        bytes32 key = keccak256(abi.encode(id, n));
        require(!_seen[key], "nonce used");
        _seen[key] = true;
        routeIn[id] += amount;
        totalIn += amount;
        require(!bounded || routeIn[id] <= routeOut[id], "above amount sent");
        address wallet = address(bytes20(recipient));
        IERC3643Token(issuerToken).mint(wallet, amount);
        emit Received(id, wallet, amount, n);
    }

    /// @dev A holder may leave only with free tokens: an agent burn would unfreeze frozen ones.
    function _checkHolder(address holder, uint256 amount) internal view {
        require(amount != 0, "zero amount");
        require(!IERC3643Token(issuerToken).paused(), "token paused");
        require(!IERC3643Token(issuerToken).isFrozen(holder), "frozen");
        uint256 balance = IERC3643Token(issuerToken).balanceOf(holder);
        uint256 frozen = IERC3643Token(issuerToken).getFrozenTokens(holder);
        require(balance >= frozen && amount <= balance - frozen, "amount above free balance");
    }
}
