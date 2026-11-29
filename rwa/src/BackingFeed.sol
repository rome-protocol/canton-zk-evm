// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {Owned} from "./Owned.sol";
import {IAggregatorV3} from "./interfaces/IAggregatorV3.sol";
import {IBackingChannel} from "./interfaces/IBackingChannel.sol";

/// @notice The backing of the issuer's token on one chain: the sum of the net inflow of the channels the issuer lists, as an AggregatorV3 feed.
contract BackingFeed is Owned, IAggregatorV3 {
    uint8 public override decimals;
    string public override description;
    uint256 public constant override version = 1;
    mapping(address => bool) public isChannel;
    address[] private _channels;

    event ChannelAdded(address indexed channel);
    event ChannelRemoved(address indexed channel);

    constructor(address owner_, uint8 decimals_, string memory description_) Owned(owner_) {
        decimals = decimals_;
        description = description_;
    }

    /// @notice Lists a channel whose net inflow counts as backing.
    function addChannel(address channel) external onlyOwner {
        require(!isChannel[channel], "channel listed");
        isChannel[channel] = true;
        _channels.push(channel);
        emit ChannelAdded(channel);
    }

    /// @notice Stops counting a channel.
    function removeChannel(address channel) external onlyOwner {
        require(isChannel[channel], "no channel");
        isChannel[channel] = false;
        uint256 last = _channels.length - 1;
        for (uint256 i = 0; i <= last; ++i) {
            if (_channels[i] == channel) {
                _channels[i] = _channels[last];
                break;
            }
        }
        _channels.pop();
        emit ChannelRemoved(channel);
    }

    /// @notice The channels counted now.
    function channels() external view returns (address[] memory) {
        return _channels;
    }

    /// @notice The backing now, read live from the channels; a channel that cannot say reverts the read.
    function latestRoundData() public view returns (uint80, int256, uint256, uint256, uint80) {
        uint256 sum;
        for (uint256 i; i < _channels.length; ++i) {
            sum += IBackingChannel(_channels[i]).netInflow();
        }
        require(sum <= uint256(type(int256).max), "answer too large");
        return (uint80(block.number), int256(sum), block.timestamp, block.timestamp, uint80(block.number));
    }

    /// @notice Only the current round exists.
    function getRoundData(uint80 roundId) external view returns (uint80, int256, uint256, uint256, uint80) {
        require(roundId == uint80(block.number), "no data present");
        return latestRoundData();
    }
}
