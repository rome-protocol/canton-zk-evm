// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

// The calls T-REX, ONCHAINID's addClaim and the issuer console make on a claim issuer (isClaimValid has ONCHAINID's selector, 0xc0969a6e),
// plus the post-quantum claim issuer's own calls.
interface IPqClaimIssuer {
    event Attested(bytes32 indexed attestationId, address indexed identity, uint256 topic, bytes32 keyId);
    event Managed(uint256 indexed action, bytes32 argument, bytes32 signer, uint256 nonce);

    function isClaimValid(address identity, uint256 topic, bytes calldata sig, bytes calldata data) external view returns (bool);
    function attest(address identity, uint256 topic, bytes calldata data, bytes32 keyId, bytes calldata signature) external;
    function manage(uint256 action, bytes32 argument, bytes32 signer, uint256 nonce, uint256 deadline, bytes calldata newKey, bytes calldata signature) external;
    function pqClaimVersion() external pure returns (bytes32);

    function attested(bytes32 attestationId) external view returns (bool);
    function revokedAttestation(bytes32 attestationId) external view returns (bool);
    function claimKey(bytes32 keyId) external view returns (address);
    function revokedKey(bytes32 keyId) external view returns (bool);
    function managementKey(bytes32 keyId) external view returns (address);
    function removedManagementKey(bytes32 keyId) external view returns (bool);
    function managementKeyCount() external view returns (uint256);
    function nonce() external view returns (uint256);
}
