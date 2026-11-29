// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {Test} from "forge-std/Test.sol";
import {MockChannel} from "./helpers/Mocks.sol";
import {BackingFeed} from "../src/BackingFeed.sol";
import {IAggregatorV3} from "../src/interfaces/IAggregatorV3.sol";

contract BackingFeedTest is Test {
    BackingFeed internal feed;
    MockChannel internal a;
    MockChannel internal b;
    address internal owner = makeAddr("owner");

    function setUp() public {
        feed = new BackingFeed(owner, 18, "ACME backing");
        a = new MockChannel();
        b = new MockChannel();
    }

    function _answer() internal view returns (uint256) {
        (, int256 answer,,,) = feed.latestRoundData();
        return uint256(answer);
    }

    function test_aggregatorV3Shape() public {
        assertEq(feed.decimals(), 18);
        assertEq(feed.description(), "ACME backing");
        assertEq(feed.version(), 1);
        vm.warp(1000);
        vm.roll(50);
        (uint80 round, int256 answer, uint256 startedAt, uint256 updatedAt, uint80 answeredIn) = feed.latestRoundData();
        assertEq(round, 50);
        assertEq(answer, 0);
        assertEq(startedAt, 1000);
        assertEq(updatedAt, 1000);
        assertEq(answeredIn, 50);
        (uint80 r2, int256 a2,,,) = feed.getRoundData(50);
        assertEq(r2, 50);
        assertEq(a2, 0);
        vm.expectRevert("no data present");
        feed.getRoundData(49);
    }

    function test_theAnswerIsTheSumOfTheChannelsTheIssuerListed() public {
        vm.startPrank(owner);
        feed.addChannel(address(a));
        feed.addChannel(address(b));
        vm.stopPrank();
        a.set(7);
        b.set(5);
        assertEq(_answer(), 12);
        (, int256 answer,,,) = feed.latestRoundData();
        assertEq(answer, 12);
        a.set(1);
        assertEq(_answer(), 6, "it follows the channels at once");
    }

    function test_channelsCanBeListedAndRemoved() public {
        vm.startPrank(owner);
        feed.addChannel(address(a));
        vm.expectRevert("channel listed");
        feed.addChannel(address(a));
        feed.addChannel(address(b));
        feed.removeChannel(address(a));
        vm.expectRevert("no channel");
        feed.removeChannel(address(a));
        vm.stopPrank();
        a.set(100);
        b.set(3);
        assertEq(_answer(), 3);
        address[] memory list = feed.channels();
        assertEq(list.length, 1);
        assertEq(list[0], address(b));
    }

    function test_aChannelThatCannotSayRevertsTheFeed() public {
        vm.prank(owner);
        feed.addChannel(address(a));
        a.setBroken(true);
        vm.expectRevert("broken");
        feed.latestRoundData();
    }

    function test_onlyTheOwnerChangesTheChannels() public {
        vm.expectRevert("only owner");
        feed.addChannel(address(a));
        vm.expectRevert("only owner");
        feed.removeChannel(address(a));
        vm.expectRevert("only owner");
        feed.transferOwnership(address(1));
        vm.prank(owner);
        vm.expectRevert("zero address");
        feed.transferOwnership(address(0));
        vm.prank(owner);
        feed.transferOwnership(address(1));
        assertEq(feed.owner(), address(1));
    }

    function test_anAnswerAboveTheSignedRangeReverts() public {
        vm.prank(owner);
        feed.addChannel(address(a));
        a.set(uint256(type(int256).max) + 1);
        vm.expectRevert("answer too large");
        feed.latestRoundData();
    }

    function testFuzz_answerIsTheSum(uint128 x, uint128 y) public {
        vm.startPrank(owner);
        feed.addChannel(address(a));
        feed.addChannel(address(b));
        vm.stopPrank();
        a.set(x);
        b.set(y);
        assertEq(uint256(_answer()), uint256(x) + uint256(y));
    }
}
