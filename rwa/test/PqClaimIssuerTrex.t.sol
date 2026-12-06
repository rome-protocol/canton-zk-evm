// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {TrexFixture, ITrexToken, IIdentity, IIdFactory, ITrexRegistry} from "./helpers/TrexFixture.sol";
import {PqFixture} from "./helpers/PqFixture.sol";
import {PqClaimIssuer} from "../src/PqClaimIssuer.sol";

interface IRegistryRead {
    function isVerified(address wallet) external view returns (bool);
    function issuersRegistry() external view returns (address);
}

interface ITrustedIssuers {
    function addTrustedIssuer(address issuer, uint256[] calldata topics) external;
    function removeTrustedIssuer(address issuer) external;
}

// A real T-REX 4.1.3 suite on ONCHAINID 2.2.1 with the ECDSA stand-in and the post-quantum issuer side by side. ONCHAINID's addClaim and T-REX's identity registry
// call the issuer's isClaimValid unmodified. The ML-DSA check is the double of PqFixture (a claim here is for an identity made at run time, so its message is built
// by the test and answered by the double for exactly that input; the message layout itself is pinned to the signer tool's vectors in PqClaimIssuer.t.sol).
contract PqClaimIssuerTrexTest is TrexFixture, PqFixture {
    Suite internal s;
    bytes32 internal claimKeyId;

    function setUp() public {
        _loadVectors();
        vm.warp(NOW);
        _mockAllVectors();
        _deployKyc(); // the ECDSA stand-in, trusted from the start
        s = _newSuite(18, "pq");
        pq = _deployPq(_keys(0));
        _manage(pq, _admin(0)); // claim0 added, signed by mgmt0 (vector)
        claimKeyId = keyIds[2];
        uint256[] memory topics = new uint256[](1);
        topics[0] = KYC_TOPIC;
        ITrustedIssuers tir = ITrustedIssuers(IRegistryRead(s.registry).issuersRegistry());
        vm.prank(issuer);
        tir.addTrustedIssuer(address(pq), topics);
    }

    // A holder with a post-quantum claim: attested, added to the identity (ONCHAINID's addClaim asks the issuer), registered.
    function _approvePq(address wallet) internal returns (address id, bytes memory data) {
        id = IIdFactory(s.idFactory).createIdentity(wallet, vm.toString(wallet));
        data = abi.encode(uint256(1), uint256(1_700_000_000), bytes("kyc"));
        _doAttest(pq, id, KYC_TOPIC, data, claimKeyId);
        vm.prank(wallet);
        IIdentity(id).addClaim(KYC_TOPIC, 3, address(pq), abi.encode(claimKeyId), data, "");
        ITrexRegistry(s.registry).registerIdentity(wallet, id, 276);
    }

    function test_a_holder_with_only_a_post_quantum_claim_is_verified_and_can_trade() public {
        address a = makeAddr("pqA");
        address b = makeAddr("pqB");
        _approvePq(a);
        _approvePq(b);
        assertTrue(IRegistryRead(s.registry).isVerified(a));
        ITrexToken(s.token).mint(a, 100);
        vm.prank(a);
        assertTrue(ITrexToken(s.token).transfer(b, 40));
    }

    function test_addClaim_refuses_a_claim_the_issuer_has_not_attested() public {
        address w = makeAddr("pqC");
        address id = IIdFactory(s.idFactory).createIdentity(w, vm.toString(w));
        vm.prank(w);
        vm.expectRevert("invalid claim");
        IIdentity(id).addClaim(KYC_TOPIC, 3, address(pq), abi.encode(claimKeyId), "kyc", "");
    }

    function test_after_the_ecdsa_stand_in_is_removed_an_ecdsa_only_holder_is_unverified() public {
        address pqHolder = makeAddr("pqD");
        address ecdsaHolder = makeAddr("ecdsaE");
        _approvePq(pqHolder);
        _approve(s, ecdsaHolder); // the ECDSA stand-in's claim, scheme 1
        assertTrue(IRegistryRead(s.registry).isVerified(ecdsaHolder));
        assertTrue(IRegistryRead(s.registry).isVerified(pqHolder));

        ITrustedIssuers tir = ITrustedIssuers(IRegistryRead(s.registry).issuersRegistry());
        vm.prank(issuer);
        tir.removeTrustedIssuer(kyc);

        assertFalse(IRegistryRead(s.registry).isVerified(ecdsaHolder));
        assertTrue(IRegistryRead(s.registry).isVerified(pqHolder));
        ITrexToken(s.token).mint(pqHolder, 10);
        vm.prank(pqHolder);
        vm.expectRevert();
        ITrexToken(s.token).transfer(ecdsaHolder, 1);
    }

    function test_one_revocation_makes_a_second_identity_unverified() public {
        address a = makeAddr("pqF");
        address b = makeAddr("pqG");
        (address idA, bytes memory dataA) = _approvePq(a);
        _approvePq(b);
        // Revoke A's attestation (signed by mgmt0; the double accepts exactly this message).
        bytes32 attestationId = keccak256(_claimMessage(address(pq), idA, KYC_TOPIC, dataA, claimKeyId));
        _doManage(pq, 3, attestationId, "", keyIds[0]);
        assertFalse(IRegistryRead(s.registry).isVerified(a));
        assertTrue(IRegistryRead(s.registry).isVerified(b));
    }

    function test_revoking_the_claim_key_unverifies_every_holder_it_attested() public {
        address a = makeAddr("pqH");
        _approvePq(a);
        _doManage(pq, 2, claimKeyId, "", keyIds[0]);
        assertFalse(IRegistryRead(s.registry).isVerified(a));
    }
}
