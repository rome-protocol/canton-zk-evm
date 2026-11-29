// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

/// @notice One owner, the issuer's wallet: it holds every setting of the contract.
abstract contract Owned {
    address public owner;

    event OwnershipTransferred(address indexed previousOwner, address indexed newOwner);

    modifier onlyOwner() {
        require(msg.sender == owner, "only owner");
        _;
    }

    constructor(address owner_) {
        require(owner_ != address(0), "zero address");
        owner = owner_;
        emit OwnershipTransferred(address(0), owner_);
    }

    /// @notice Hands every setting to another wallet.
    function transferOwnership(address newOwner) external onlyOwner {
        require(newOwner != address(0), "zero address");
        emit OwnershipTransferred(owner, newOwner);
        owner = newOwner;
    }
}
