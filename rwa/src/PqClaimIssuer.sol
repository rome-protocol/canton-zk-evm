// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {IPqClaimIssuer} from "./interfaces/IPqClaimIssuer.sol";
import {PqKnownAnswer} from "./PqKnownAnswer.sol";

/// A claim issuer for ERC-3643 tokens whose KYC provider signs with ML-DSA-65. A claim is checked once, at `attest`, through the precompile at 0x13;
/// a transfer afterwards only reads storage. The issuer has no owner: its keys are managed by ML-DSA-signed `manage` calls.
contract PqClaimIssuer is IPqClaimIssuer {
    address internal constant MLDSA65 = address(0x13);
    uint256 internal constant KEY_LEN = 1952;
    uint256 internal constant SIG_LEN = 3309;
    bytes32 internal constant CLAIM_TAG = keccak256("Rome PQ claim v1");
    bytes32 internal constant ADMIN_TAG = keccak256("Rome PQ claim admin v1");

    mapping(bytes32 => bool) public attested;
    mapping(bytes32 => bool) public revokedAttestation;
    /// Where a key's 1,952 bytes are stored as code (after one STOP byte). Never unset; a revoked key stays here and in `revokedKey`.
    mapping(bytes32 => address) public claimKey;
    mapping(bytes32 => bool) public revokedKey;
    mapping(bytes32 => address) public managementKey;
    mapping(bytes32 => bool) public removedManagementKey;
    uint256 public managementKeyCount;
    uint256 public nonce;

    error BadKey();
    error BadSignatureLength();
    error BadSignature();
    error BadAction();
    error BadNonce();
    error Expired();
    error KeyNotLive();
    error NotManagementKey();
    error RevokedAttestation();
    error KeyExists();
    error KeyRevoked();
    error LastManagementKey();
    error KnownAnswerFailed();
    error StoreFailed();

    /// Reverts unless 0x13 answers a known valid input with the word 1 and a known invalid one with the word 0, 32 bytes each.
    constructor(bytes[] memory managementKeys) {
        (bool ok, uint256 word) = _call(PqKnownAnswer.VALID);
        if (!ok || word != 1) revert KnownAnswerFailed();
        (ok, word) = _call(PqKnownAnswer.INVALID);
        if (!ok || word != 0) revert KnownAnswerFailed();
        if (managementKeys.length == 0) revert BadKey();
        for (uint256 i; i < managementKeys.length; ++i) {
            if (managementKeys[i].length != KEY_LEN) revert BadKey();
            bytes32 id = keccak256(managementKeys[i]);
            if (managementKey[id] != address(0)) revert KeyExists();
            managementKey[id] = _store(managementKeys[i]);
        }
        managementKeyCount = managementKeys.length;
    }

    function pqClaimVersion() external pure returns (bytes32) {
        return CLAIM_TAG;
    }

    function attest(address identity, uint256 topic, bytes calldata data, bytes32 keyId, bytes calldata signature) external {
        address keyPtr = claimKey[keyId];
        if (keyPtr == address(0) || revokedKey[keyId]) revert KeyNotLive();
        if (signature.length != SIG_LEN) revert BadSignatureLength();
        bytes memory message = _claimMessage(identity, topic, data, keyId);
        bytes32 id = keccak256(message);
        if (revokedAttestation[id]) revert RevokedAttestation();
        if (!_verify(keyPtr, message, signature)) revert BadSignature();
        attested[id] = true;
        emit Attested(id, identity, topic, keyId);
    }

    function isClaimValid(address identity, uint256 topic, bytes calldata sig, bytes calldata data) external view returns (bool) {
        if (sig.length != 32) return false;
        bytes32 keyId = bytes32(sig);
        if (revokedKey[keyId]) return false;
        bytes32 id = keccak256(_claimMessage(identity, topic, data, keyId));
        return attested[id] && !revokedAttestation[id];
    }

    /// action 1 add a claim key, 2 revoke a claim key, 3 revoke an attestation, 4 add a management key, 5 remove a management key.
    function manage(uint256 action, bytes32 argument, bytes32 signer, uint256 nonce_, uint256 deadline, bytes calldata newKey, bytes calldata signature) external {
        if (block.timestamp > deadline) revert Expired();
        if (nonce_ != nonce) revert BadNonce();
        if (action < 1 || action > 5) revert BadAction();
        address signerPtr = managementKey[signer];
        if (signerPtr == address(0) || removedManagementKey[signer]) revert NotManagementKey();
        if (signature.length != SIG_LEN) revert BadSignatureLength();
        bytes memory message = abi.encode(ADMIN_TAG, block.chainid, address(this), action, argument, signer, nonce_, deadline);
        if (!_verify(signerPtr, message, signature)) revert BadSignature();
        nonce = nonce_ + 1;

        if (action == 1 || action == 4) {
            if (newKey.length != KEY_LEN || keccak256(newKey) != argument) revert BadKey();
            if (action == 1) {
                if (revokedKey[argument]) revert KeyRevoked();
                if (claimKey[argument] != address(0)) revert KeyExists();
                claimKey[argument] = _store(newKey);
            } else {
                if (removedManagementKey[argument]) revert KeyRevoked();
                if (managementKey[argument] != address(0)) revert KeyExists();
                managementKey[argument] = _store(newKey);
                ++managementKeyCount;
            }
        } else {
            if (newKey.length != 0) revert BadKey();
            if (action == 2) {
                if (revokedKey[argument]) revert KeyRevoked();
                revokedKey[argument] = true;
            } else if (action == 3) {
                if (revokedAttestation[argument]) revert RevokedAttestation();
                revokedAttestation[argument] = true;
            } else {
                if (managementKey[argument] == address(0) || removedManagementKey[argument]) revert NotManagementKey();
                if (managementKeyCount == 1) revert LastManagementKey();
                removedManagementKey[argument] = true;
                --managementKeyCount;
            }
        }
        emit Managed(action, argument, signer, nonce_);
    }

    /// The claim message, 224 bytes: tag, chain id, this issuer, identity, topic, hash of the data, key id.
    function _claimMessage(address identity, uint256 topic, bytes calldata data, bytes32 keyId) private view returns (bytes memory) {
        return abi.encode(CLAIM_TAG, block.chainid, address(this), identity, topic, keccak256(data), keyId);
    }

    /// STATICCALL to 0x13. ok is true only if the call succeeded and returned exactly 32 bytes; word is the first of them.
    function _call(bytes memory input) private view returns (bool ok, uint256 word) {
        assembly {
            mstore(0, 0)
            let success := staticcall(gas(), 0x13, add(input, 32), mload(input), 0, 32)
            ok := and(success, eq(returndatasize(), 32))
            word := mload(0)
        }
    }

    /// Input of 0x13: key, signature, message. Passes only on a 32-byte answer equal to 1.
    function _verify(address keyPtr, bytes memory message, bytes calldata signature) private view returns (bool) {
        bytes memory input = new bytes(KEY_LEN + SIG_LEN + message.length);
        assembly {
            let p := add(input, 32)
            extcodecopy(keyPtr, p, 1, 1952)
            calldatacopy(add(p, 1952), signature.offset, 3309)
            mcopy(add(p, 5261), add(message, 32), mload(message))
        }
        (bool ok, uint256 word) = _call(input);
        return ok && word == 1;
    }

    /// Writes a key once as the code of a new contract (a STOP byte, then the key); a check reads it with one EXTCODECOPY.
    function _store(bytes memory key) private returns (address ptr) {
        bytes memory code = abi.encodePacked(hex"63", uint32(key.length + 1), hex"80600e6000396000f3", hex"00", key);
        assembly {
            ptr := create(0, add(code, 32), mload(code))
        }
        if (ptr == address(0)) revert StoreFailed();
    }
}
