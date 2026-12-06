// SPDX-License-Identifier: Apache-2.0
pragma solidity ^0.8.27;

// Nexus v1.2.0 and its bootstrap, unmodified, compiled so the tests can deploy them from their artifacts (deployCode).
// They cannot share a compile unit with the EntryPoint (Nexus's NonceLib pins solc 0.8.27, the EntryPoint needs 0.8.28).
import {Nexus} from "nexus/Nexus.sol";
import {NexusBootstrap} from "nexus/utils/NexusBootstrap.sol";
