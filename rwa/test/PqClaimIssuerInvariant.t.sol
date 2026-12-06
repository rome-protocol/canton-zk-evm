// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {PqFixture} from "./helpers/PqFixture.sol";
import {PqClaimIssuer} from "../src/PqClaimIssuer.sol";

// Calls the issuer with the vector file's admin actions and claims in any order and at any time, and records what must never go back.
contract PqHandler {
    PqClaimIssuer public immutable issuer;
    Vm private constant vm = Vm(address(uint160(uint256(keccak256("hevm cheat code")))));
    PqFixture.Admin[] internal admins;
    PqFixture.Claim[] internal claims;
    uint256 public managed; // successful manage calls
    uint256 public next; // next admin vector in sequence
    bool public violation;
    bytes32[] internal revKeys;
    bytes32[] internal remKeys;
    bytes32[] internal revAtts;
    bytes32[] internal attested;

    constructor(PqClaimIssuer i, PqFixture.Admin[] memory a, PqFixture.Claim[] memory c) {
        issuer = i;
        for (uint256 k; k < a.length; ++k) admins.push(a[k]);
        for (uint256 k; k < c.length; ++k) claims.push(c[k]);
    }

    function applyNext() external {
        _manage(admins[next % admins.length]);
        if (next < admins.length) ++next;
    }

    function manageAny(uint256 i) external {
        _manage(admins[i % admins.length]);
    }

    function attest(uint256 i) external {
        PqFixture.Claim memory c = claims[i % claims.length];
        try issuer.attest(c.identity, c.topic, c.data, c.keyId, c.signature) {
            attested.push(c.attestationId);
        } catch {}
        _check();
    }

    function warp(uint256 t) external {
        vm.warp(1_900_000_000 + (t % 200_000_000));
    }

    function _manage(PqFixture.Admin memory a) private {
        uint256 before = issuer.nonce();
        try issuer.manage(a.action, a.argument, a.signer, a.nonce, a.deadline, a.newKey, a.signature) {
            ++managed;
            if (issuer.nonce() != before + 1) violation = true;
            if (a.action == 2) revKeys.push(a.argument);
            if (a.action == 3) revAtts.push(a.argument);
            if (a.action == 5) remKeys.push(a.argument);
        } catch {
            if (issuer.nonce() != before) violation = true;
        }
        _check();
    }

    function _check() private {
        for (uint256 k; k < revKeys.length; ++k) if (!issuer.revokedKey(revKeys[k])) violation = true;
        for (uint256 k; k < remKeys.length; ++k) if (!issuer.removedManagementKey(remKeys[k])) violation = true;
        for (uint256 k; k < revAtts.length; ++k) if (!issuer.revokedAttestation(revAtts[k])) violation = true;
        for (uint256 k; k < attested.length; ++k) if (!issuer.attested(attested[k])) violation = true;
    }
}

interface Vm {
    function warp(uint256) external;
}

contract PqClaimIssuerInvariantTest is PqFixture {
    PqHandler internal handler;

    function setUp() public {
        _loadVectors();
        vm.warp(NOW);
        _mockAllVectors();
        pq = _deployPq(_keys(0));
        Admin[] memory a = new Admin[](10);
        for (uint256 i; i < 10; ++i) a[i] = _admin(i);
        Claim[] memory c = new Claim[](3);
        for (uint256 i; i < 3; ++i) c[i] = _claim(i);
        handler = new PqHandler(pq, a, c);
        targetContract(address(handler));
    }

    // A revoked or removed key and a revoked attestation are never unset; an attestation is never unset; a failed call leaves the nonce and a good one moves it by one.
    function invariant_tombstones_stay_and_the_nonce_moves_by_one() public view {
        assertFalse(handler.violation());
    }

    function invariant_the_nonce_counts_the_accepted_actions() public view {
        assertEq(pq.nonce(), handler.managed());
    }

    function invariant_at_least_one_management_key_is_left() public view {
        assertGe(pq.managementKeyCount(), 1);
    }
}
