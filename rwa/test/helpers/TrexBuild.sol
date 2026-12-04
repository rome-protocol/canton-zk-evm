// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.17;

// Compiles the T-REX 4.1.3 and ONCHAINID 2.2.1 contracts the tests deploy by name (deployCode). Nothing here is used by a source under src/.
import "trex/token/Token.sol";
import "trex/registry/implementation/ClaimTopicsRegistry.sol";
import "trex/registry/implementation/IdentityRegistry.sol";
import "trex/registry/implementation/IdentityRegistryStorage.sol";
import "trex/registry/implementation/TrustedIssuersRegistry.sol";
import "trex/compliance/modular/ModularCompliance.sol";
import "trex/factory/TREXFactory.sol";
import "trex/proxy/authority/TREXImplementationAuthority.sol";
import "@onchain-id/solidity/contracts/Identity.sol";
import "@onchain-id/solidity/contracts/ClaimIssuer.sol";
import "@onchain-id/solidity/contracts/factory/IdFactory.sol";
import "@onchain-id/solidity/contracts/proxy/ImplementationAuthority.sol";
