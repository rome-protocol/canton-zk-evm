// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

// The identity-registry call the country rule makes, as declared here.

interface IERC3643CountryRegistry {
    function investorCountry(address wallet) external view returns (uint16);
}
