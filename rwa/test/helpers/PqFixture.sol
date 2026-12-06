// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {Test} from "forge-std/Test.sol";
import {PqClaimIssuer} from "../../src/PqClaimIssuer.sol";

// The post-quantum claim issuer's tests have no 0x13 on forge. The precompile is a double: vm.mockCall answers only the exact inputs of the precompile
// crate's vector file (guest/mldsa/vectors/mldsa.json) and of the signer tool's file (claims.json), signed by the real signer from fixed public seeds.
// Any other input reaches an address with no code, which is the missing-precompile case.
abstract contract PqFixture is Test {
    address internal constant MLDSA65 = address(0x13);
    uint256 internal constant NOW = 1_900_000_000;
    string internal constant CLAIMS = "../guest/mldsa/vectors/claims.json";
    string internal constant PRECOMPILE_VECTORS = "../guest/mldsa/vectors/mldsa.json";
    // Entries of mldsa.json that the issuer's constructor checks (src/PqKnownAnswer.sol).
    uint256 internal constant KAT_VALID = 25;
    uint256 internal constant KAT_INVALID = 32;

    struct Claim {
        address identity;
        uint256 topic;
        bytes data;
        bytes32 keyId;
        bytes message;
        bytes32 attestationId;
        bytes signature;
    }

    struct Admin {
        uint256 action;
        bytes32 argument;
        bytes32 signer;
        uint256 nonce;
        uint256 deadline;
        bytes newKey;
        bytes message;
        bytes signature;
    }

    PqClaimIssuer internal pq;
    address internal pqDeployer;
    uint256 internal chainId;
    // Public keys by key id: mgmt0, mgmt1, claim0, claim1.
    mapping(bytes32 => bytes) internal keyById;
    bytes32[4] internal keyIds;
    string[4] internal keyNames = ["mgmt0", "mgmt1", "claim0", "claim1"];

    // The files are read where they are used, not kept in storage (the precompile file is over a megabyte).
    function _cj() internal view returns (string memory) {
        return vm.readFile(CLAIMS);
    }

    function _loadVectors() internal {
        string memory claimsJson = _cj();
        chainId = vm.parseJsonUint(claimsJson, ".chainId");
        pqDeployer = vm.parseJsonAddress(claimsJson, ".deployer");
        for (uint256 i; i < 4; ++i) {
            string memory p = string.concat(".keys.", keyNames[i]);
            keyIds[i] = vm.parseJsonBytes32(claimsJson, string.concat(p, ".keyId"));
            keyById[keyIds[i]] = vm.parseJsonBytes(claimsJson, string.concat(p, ".publicKey"));
        }
    }

    function _katInput(uint256 index) internal view returns (bytes memory) {
        return vm.parseBytes(string.concat("0x", vm.parseJsonString(vm.readFile(PRECOMPILE_VECTORS), string.concat(".vectors[", vm.toString(index), "].input"))));
    }

    function _claim(uint256 i) internal view returns (Claim memory c) {
        string memory claimsJson = _cj();
        string memory p = string.concat(".claims[", vm.toString(i), "]");
        c.identity = vm.parseJsonAddress(claimsJson, string.concat(p, ".identity"));
        c.topic = vm.parseJsonUint(claimsJson, string.concat(p, ".topic"));
        c.data = vm.parseJsonBytes(claimsJson, string.concat(p, ".data"));
        c.keyId = vm.parseJsonBytes32(claimsJson, string.concat(p, ".keyId"));
        c.message = vm.parseJsonBytes(claimsJson, string.concat(p, ".message"));
        c.attestationId = vm.parseJsonBytes32(claimsJson, string.concat(p, ".attestationId"));
        c.signature = vm.parseJsonBytes(claimsJson, string.concat(p, ".signature"));
    }

    function _admin(uint256 i) internal view returns (Admin memory a) {
        string memory claimsJson = _cj();
        string memory p = string.concat(".admin[", vm.toString(i), "]");
        a.action = vm.parseJsonUint(claimsJson, string.concat(p, ".action"));
        a.argument = vm.parseJsonBytes32(claimsJson, string.concat(p, ".argument"));
        a.signer = vm.parseJsonBytes32(claimsJson, string.concat(p, ".signer"));
        a.nonce = vm.parseJsonUint(claimsJson, string.concat(p, ".nonce"));
        a.deadline = vm.parseJsonUint(claimsJson, string.concat(p, ".deadline"));
        a.newKey = vm.parseJsonBytes(claimsJson, string.concat(p, ".added"));
        a.message = vm.parseJsonBytes(claimsJson, string.concat(p, ".message"));
        a.signature = vm.parseJsonBytes(claimsJson, string.concat(p, ".signature"));
    }

    function _mock(bytes memory input, bytes memory answer) internal {
        vm.mockCall(MLDSA65, input, answer);
    }

    function _mockWord(bytes memory input, uint256 word) internal {
        vm.mockCall(MLDSA65, input, abi.encode(word));
    }

    // The double for the two known-answer inputs and for every signed vector in claims.json.
    function _mockAllVectors() internal {
        _mockWord(_katInput(KAT_VALID), 1);
        _mockWord(_katInput(KAT_INVALID), 0);
        for (uint256 i; i < 3; ++i) {
            Claim memory c = _claim(i);
            _mockWord(abi.encodePacked(keyById[c.keyId], c.signature, c.message), 1);
        }
        for (uint256 i; i < 10; ++i) {
            Admin memory a = _admin(i);
            _mockWord(abi.encodePacked(keyById[a.signer], a.signature, a.message), 1);
        }
    }

    // The issuer at the address the vectors were signed for: chain id, deployer at nonce 0, keys in the constructor.
    function _deployPq(bytes[] memory managementKeys) internal returns (PqClaimIssuer issuer) {
        vm.chainId(chainId);
        vm.setNonce(pqDeployer, 0);
        vm.prank(pqDeployer);
        issuer = new PqClaimIssuer(managementKeys);
        assertEq(address(issuer), vm.parseJsonAddress(_cj(), ".issuer"), "the vectors were signed for another issuer address");
    }

    function _keys(uint256 a) internal view returns (bytes[] memory k) {
        k = new bytes[](1);
        k[0] = keyById[keyIds[a]];
    }

    function _manage(PqClaimIssuer issuer, Admin memory a) internal {
        issuer.manage(a.action, a.argument, a.signer, a.nonce, a.deadline, a.newKey, a.signature);
    }

    function _attest(PqClaimIssuer issuer, Claim memory c) internal {
        issuer.attest(c.identity, c.topic, c.data, c.keyId, c.signature);
    }

    // ---- Messages built here, independently of the signer tool, for tests that need a claim or an admin action the vector file does not hold ----

    function _claimMessage(address issuer, address identity, uint256 topic, bytes memory data, bytes32 keyId) internal view returns (bytes memory) {
        return abi.encode(keccak256("Rome PQ claim v1"), block.chainid, issuer, identity, topic, keccak256(data), keyId);
    }

    function _adminMessage(address issuer, uint256 action, bytes32 argument, bytes32 signer, uint256 nonce_, uint256 deadline) internal view returns (bytes memory) {
        return abi.encode(keccak256("Rome PQ claim admin v1"), block.chainid, issuer, action, argument, signer, nonce_, deadline);
    }

    // A signature slot of the right size; the double answers 1 for it only with exactly this key and message.
    function _filler() internal pure returns (bytes memory sig) {
        sig = new bytes(3309);
        for (uint256 i; i < sig.length; ++i) sig[i] = 0x77;
    }

    // An admin action signed by a management key from the vector file, which the double accepts only for this exact message.
    function _doManage(PqClaimIssuer issuer, uint256 action, bytes32 argument, bytes memory newKey, bytes32 signer) internal {
        bytes memory sig = _filler();
        _mockWord(abi.encodePacked(keyById[signer], sig, _adminMessage(address(issuer), action, argument, signer, issuer.nonce(), NOW + 1 days)), 1);
        issuer.manage(action, argument, signer, issuer.nonce(), NOW + 1 days, newKey, sig);
    }

    function _doAttest(PqClaimIssuer issuer, address identity, uint256 topic, bytes memory data, bytes32 keyId) internal {
        bytes memory sig = _filler();
        _mockWord(abi.encodePacked(keyById[keyId], sig, _claimMessage(address(issuer), identity, topic, data, keyId)), 1);
        issuer.attest(identity, topic, data, keyId, sig);
    }
}
