// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {Test} from "forge-std/Test.sol";
import {IERC7786GatewaySource as OzSource, IERC7786Recipient as OzRecipient} from "oz7786/interfaces/draft-IERC7786.sol";
import {IERC7786GatewaySource, IERC7786Recipient} from "../src/interfaces/IERC7786.sol";

// Our own ERC-7786 declarations are the ones OpenZeppelin 5.7.0 ships, which T-REX 5.0.0 imports.
contract InterfacesTest is Test {
    function test_erc7786IsTheSameAsTheOneT_REX5Imports() public pure {
        assertEq(type(IERC7786GatewaySource).interfaceId, type(OzSource).interfaceId);
        assertEq(type(IERC7786Recipient).interfaceId, type(OzRecipient).interfaceId);
        assertEq(IERC7786Recipient.receiveMessage.selector, OzRecipient.receiveMessage.selector);
        assertEq(IERC7786GatewaySource.sendMessage.selector, OzSource.sendMessage.selector);
    }
}
