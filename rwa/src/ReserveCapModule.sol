// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {IComplianceModule} from "./interfaces/IComplianceModule.sol";
import {IERC3643Token, IERC3643Compliance} from "./interfaces/IERC3643.sol";
import {IAggregatorV3} from "./interfaces/IAggregatorV3.sol";

/// @notice A compliance module that refuses any mint of the token above the backing feed of the compliance it is bound to.
contract ReserveCapModule is IComplianceModule {
    mapping(address => bool) public isComplianceBound;
    mapping(address => address) public feeds;

    event FeedSet(address indexed compliance, address indexed feed);

    modifier onlyComplianceCall() {
        require(isComplianceBound[msg.sender], "only bound compliance can call");
        _;
    }

    /// @notice A compliance binds itself; the module serves many, each with its own feed.
    function bindCompliance(address compliance) external {
        require(compliance != address(0), "invalid argument - zero address");
        require(!isComplianceBound[compliance], "compliance already bound");
        require(msg.sender == compliance, "only compliance contract can call");
        isComplianceBound[compliance] = true;
        emit ComplianceBound(compliance);
    }

    /// @notice A compliance unbinds itself and its feed is forgotten.
    function unbindCompliance(address compliance) external onlyComplianceCall {
        require(msg.sender == compliance, "only compliance contract can call");
        isComplianceBound[compliance] = false;
        delete feeds[compliance];
        emit ComplianceUnbound(compliance);
    }

    /// @notice Sets the feed for the calling compliance; the issuer reaches it through the compliance's callModuleFunction.
    function setFeed(address feed) external onlyComplianceCall {
        feeds[msg.sender] = feed;
        emit FeedSet(msg.sender, feed);
    }

    function moduleTransferAction(address, address, uint256) external onlyComplianceCall {}

    function moduleMintAction(address, uint256) external onlyComplianceCall {}

    function moduleBurnAction(address, uint256) external onlyComplianceCall {}

    /// @notice A mint passes only while supply plus the amount is within the feed; no feed, a feed that cannot answer or a negative answer refuse it.
    function moduleCheck(address from, address, uint256 value, address compliance) external view returns (bool) {
        if (from != address(0)) return true;
        address feed = feeds[compliance];
        if (feed == address(0)) return false;
        uint256 supply = IERC3643Token(IERC3643Compliance(compliance).getTokenBound()).totalSupply();
        try IAggregatorV3(feed).latestRoundData() returns (uint80, int256 answer, uint256, uint256, uint80) {
            return answer >= 0 && supply + value <= uint256(answer);
        } catch {
            return false;
        }
    }

    function canComplianceBind(address) external pure returns (bool) {
        return true;
    }

    function isPlugAndPlay() external pure returns (bool) {
        return true;
    }

    function name() external pure returns (string memory) {
        return "ReserveCapModule";
    }
}
