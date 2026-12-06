// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {Script, console} from "forge-std/Script.sol";
import {PqClaimIssuer} from "../src/PqClaimIssuer.sol";

// Deploys the post-quantum claim issuer. PQ_MANAGEMENT_KEYS is a comma-separated list of ML-DSA-65 public keys (1,952 bytes each, 0x-hex), as
// `pq-claim-signer pubkey` prints them. The constructor reverts unless the chain's precompile at 0x13 passes its known-answer check.
// forge script script/DeployPqClaimIssuer.s.sol --rpc-url <url> --broadcast <the usual signer flags>
contract DeployPqClaimIssuer is Script {
    function run() external returns (PqClaimIssuer issuer) {
        bytes[] memory keys = vm.envBytes("PQ_MANAGEMENT_KEYS", ",");
        vm.startBroadcast();
        issuer = new PqClaimIssuer(keys);
        vm.stopBroadcast();
        console.log("PqClaimIssuer", address(issuer));
        console.logBytes32(issuer.pqClaimVersion());
    }
}
