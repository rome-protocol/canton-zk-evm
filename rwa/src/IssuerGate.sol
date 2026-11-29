// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {GateBase} from "./GateBase.sol";
import {IERC3643Token, IERC3643Compliance} from "./interfaces/IERC3643.sol";
import {IERC7786Recipient} from "./interfaces/IERC7786.sol";
import {IOstiaGateway, IWrappedToken} from "./interfaces/IOstiaGateway.sol";

/// @notice The issuer gate on Ostia: it holds the Canton deposit's wrapped token as backing and never lets it out, mints the issuer's ERC-3643 token to a
/// holder for a claimed deposit, burns it on a redemption, and sends it to and receives it from other chains.
contract IssuerGate is GateBase {
    address public gateway;
    address public wrappedToken;
    uint8 public tokenDecimals;
    uint8 public wrappedDecimals;
    /// @notice Canton parties a wallet may redeem to; wallet address(0) stands for every wallet.
    mapping(address => mapping(bytes32 => bool)) public allowedParty;

    event ClaimedIn(bytes32 indexed id, string party, address indexed holder, uint256 amount);
    event Redeemed(address indexed holder, uint256 amount, string party);
    event ForceRedeemed(address indexed holder, uint256 amount, string party);
    event PartyAllowed(address indexed wallet, string party, bool allowed);

    constructor(address owner_, address token_, address gateway_, address wrapped_) GateBase(owner_, token_) {
        require(IOstiaGateway(gateway_).wrapped(wrapped_), "not a gateway wrapper");
        gateway = gateway_;
        wrappedToken = wrapped_;
        tokenDecimals = IERC3643Token(token_).decimals();
        wrappedDecimals = IWrappedToken(wrapped_).decimals();
    }

    /// @notice Claims the Canton deposit (party, label) at the gateway, which mints the backing to this gate, then mints the token to the holder the label names.
    /// The label is `h1:0x<holder, 40 lowercase hex>:<nonce>`. The token refuses an unverified holder, which reverts the claim.
    function claimIn(string calldata party, string calldata label, uint256 wrappedAmount) external {
        require(!paused, "paused");
        address holder = _holder(label);
        uint256 amount = _scale(wrappedAmount, wrappedDecimals, tokenDecimals);
        bytes32 id = sha256(abi.encodePacked("deposit,", party, ",", label));
        IOstiaGateway(gateway).claim(id, wrappedToken, wrappedAmount);
        IERC3643Token(issuerToken).mint(holder, amount);
        emit ClaimedIn(id, party, holder, amount);
    }

    /// @notice Burns the caller's tokens and releases the backing to a Canton party the issuer allowed for this wallet.
    function redeem(uint256 amount, string calldata party) external {
        require(!paused, "paused");
        bytes32 partyHash = keccak256(bytes(party));
        require(allowedParty[msg.sender][partyHash] || allowedParty[address(0)][partyHash], "party not allowed");
        _checkHolder(msg.sender, amount);
        require(IERC3643Compliance(IERC3643Token(issuerToken).compliance()).canTransfer(msg.sender, address(this), amount), "compliance refuses");
        _burnAndWithdraw(msg.sender, amount, party);
        emit Redeemed(msg.sender, amount, party);
    }

    /// @notice The issuer's redemption of a holder's tokens to any Canton party, with no holder signature, for a legal order or at maturity.
    /// It does not stop for a frozen holder or a pause, so a wind-down can pause everything first.
    function forceRedeem(address holder, uint256 amount, string calldata party) external onlyOwner {
        _burnAndWithdraw(holder, amount, party);
        emit ForceRedeemed(holder, amount, party);
    }

    /// @notice Burns the caller's tokens and sends them over route `routeId` to `recipient`; the backing stays here.
    function sendOut(uint256 routeId, bytes calldata recipient, uint256 amount) external {
        _sendOut(routeId, recipient, amount);
    }

    /// @notice ERC-7786 receipt: mints to the wallet in a message from the route's peer, never more than was sent out on that route.
    function receiveMessage(bytes32, bytes calldata sender, bytes calldata payload) external payable returns (bytes4) {
        _receive(sender, payload, true);
        return IERC7786Recipient.receiveMessage.selector;
    }

    /// @notice Allows (or stops allowing) a wallet to redeem to a Canton party; wallet address(0) is every wallet.
    function setParty(address wallet, string calldata party, bool allowed) external onlyOwner {
        allowedParty[wallet][keccak256(bytes(party))] = allowed;
        emit PartyAllowed(wallet, party, allowed);
    }

    /// @notice The backing on this chain: the wrapped token held here, in the token's units, less what is out on other chains; negative when more is out than is backed.
    function netInflow() external view returns (int256) {
        return int256(_scale(IWrappedToken(wrappedToken).balanceOf(address(this)), wrappedDecimals, tokenDecimals) + totalIn) - int256(totalOut);
    }

    function _burnAndWithdraw(address holder, uint256 amount, string calldata party) private {
        uint256 wrappedAmount = _scale(amount, tokenDecimals, wrappedDecimals);
        IERC3643Token(issuerToken).burn(holder, amount);
        IOstiaGateway(gateway).withdraw(wrappedToken, wrappedAmount, party);
    }

    /// @dev The holder of a label `h1:0x<40 lowercase hex>:<nonce>`.
    function _holder(string calldata label) private pure returns (address) {
        bytes calldata b = bytes(label);
        require(b.length >= 47 && b[0] == "h" && b[1] == "1" && b[2] == ":" && b[3] == "0" && b[4] == "x" && b[45] == ":", "bad label");
        uint160 holder;
        for (uint256 i = 5; i < 45; ++i) {
            uint8 c = uint8(b[i]);
            require((c >= 0x30 && c <= 0x39) || (c >= 0x61 && c <= 0x66), "bad label");
            holder = holder * 16 + (c <= 0x39 ? c - 0x30 : c - 0x57);
        }
        return address(holder);
    }

    /// @dev Moves an amount between decimals; refuses one that does not convert exactly.
    function _scale(uint256 amount, uint8 from, uint8 to) private pure returns (uint256) {
        if (to >= from) return amount * 10 ** (to - from);
        uint256 factor = 10 ** (from - to);
        require(amount % factor == 0, "inexact amount");
        return amount / factor;
    }
}
