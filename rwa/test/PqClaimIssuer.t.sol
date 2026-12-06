// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {PqFixture} from "./helpers/PqFixture.sol";
import {PqClaimIssuer} from "../src/PqClaimIssuer.sol";
import {PqKnownAnswer} from "../src/PqKnownAnswer.sol";

contract PqClaimIssuerTest is PqFixture {
    bytes32 internal constant CLAIM_TAG = 0xe8378b74c0c612637685d70c40b98004038823e377f8d477d68781d191c6a588;
    bytes32 internal constant ADMIN_TAG = 0x94785a0e64b470055fe22a8d20f822ee2a57ee4a5421f815223dcafdaaae4b15;

    function setUp() public {
        _loadVectors();
        vm.warp(NOW);
        _mockAllVectors();
        pq = _deployPq(_keys(0));
    }

    function _applyAdmin(uint256 count) internal {
        for (uint256 i; i < count; ++i) _manage(pq, _admin(i));
    }

    // ---- The double, and the constants ----

    // On forge 1.5.1 vm.mockCall answers a low-level STATICCALL to 0x13, where there is no precompile
    // (it leaves one inert byte of code there), and an input without a mock gets success and no data back, as from an address with no code.
    function test_mockCall_answers_a_staticcall_to_the_missing_precompile() public view {
        (bool ok, bytes memory out) = MLDSA65.staticcall(_katInput(KAT_VALID));
        assertTrue(ok);
        assertEq(out, abi.encode(uint256(1)));
        (ok, out) = MLDSA65.staticcall(_katInput(KAT_INVALID));
        assertEq(out, abi.encode(uint256(0)));
        // Any other input: success and no data, the missing-precompile case.
        (ok, out) = MLDSA65.staticcall(hex"00");
        assertTrue(ok);
        assertEq(out.length, 0);
    }

    function test_tags_selector_and_marker() public view {
        assertEq(keccak256("Rome PQ claim v1"), CLAIM_TAG);
        assertEq(keccak256("Rome PQ claim admin v1"), ADMIN_TAG);
        assertEq(pq.pqClaimVersion(), CLAIM_TAG);
        assertEq(PqClaimIssuer.isClaimValid.selector, bytes4(0xc0969a6e));
        assertEq(vm.parseJsonBytes32(_cj(), ".claimTag"), CLAIM_TAG);
        assertEq(vm.parseJsonBytes32(_cj(), ".adminTag"), ADMIN_TAG);
    }

    function test_known_answer_constants_are_the_vector_file_entries() public view {
        assertEq(PqKnownAnswer.VALID, _katInput(KAT_VALID));
        assertEq(PqKnownAnswer.INVALID, _katInput(KAT_INVALID));
        assertEq(vm.parseJsonString(vm.readFile(PRECOMPILE_VECTORS), ".vectors[25].addr"), "0x13");
        assertEq(vm.parseJsonString(vm.readFile(PRECOMPILE_VECTORS), ".vectors[32].addr"), "0x13");
        assertEq(vm.parseJsonString(vm.readFile(PRECOMPILE_VECTORS), ".vectors[25].output"), "0000000000000000000000000000000000000000000000000000000000000001");
        assertEq(vm.parseJsonString(vm.readFile(PRECOMPILE_VECTORS), ".vectors[32].output"), "0000000000000000000000000000000000000000000000000000000000000000");
        // About 10.6 KB of vectors, well under the 49,152-byte initcode limit.
        uint256 size = type(PqClaimIssuer).creationCode.length;
        assertLt(size, 49152);
        assertGt(size, 10_586);
    }

    function test_signed_vectors_have_the_designed_layout() public view {
        for (uint256 i; i < 3; ++i) {
            Claim memory c = _claim(i);
            assertEq(c.message.length, 224);
            assertEq(c.signature.length, 3309);
            assertEq(c.message, _claimMessage(address(pq), c.identity, c.topic, c.data, c.keyId));
            assertEq(c.attestationId, keccak256(c.message));
            assertEq(keccak256(keyById[c.keyId]), c.keyId);
        }
        for (uint256 i; i < 10; ++i) {
            Admin memory a = _admin(i);
            assertEq(a.message.length, 256);
            assertEq(a.signature.length, 3309);
            assertEq(a.message, _adminMessage(address(pq), a.action, a.argument, a.signer, a.nonce, a.deadline));
            if (a.newKey.length != 0) assertEq(keccak256(a.newKey), a.argument);
        }
    }

    // The signer tool's own call inputs (its `attestCalldata` and `manageCalldata`) are accepted as they are.
    function test_the_signer_tools_call_inputs_are_accepted() public {
        (bool ok,) = address(pq).call(vm.parseJsonBytes(_cj(), ".admin[0].manageCalldata"));
        assertTrue(ok);
        assertEq(pq.nonce(), 1);
        (ok,) = address(pq).call(vm.parseJsonBytes(_cj(), ".claims[0].attestCalldata"));
        assertTrue(ok);
        assertTrue(pq.attested(_claim(0).attestationId));
        assertEq(bytes4(vm.parseJsonBytes(_cj(), ".claims[0].attestCalldata")), PqClaimIssuer.attest.selector);
        assertEq(bytes4(vm.parseJsonBytes(_cj(), ".admin[0].manageCalldata")), PqClaimIssuer.manage.selector);
    }

    // ---- The constructor and its known-answer check ----

    function test_constructor_stores_the_management_keys_as_code() public view {
        bytes32 id = keyIds[0];
        address ptr = pq.managementKey(id);
        assertEq(ptr.code.length, 1953);
        assertEq(ptr.code[0], 0x00);
        assertEq(keccak256(abi.encodePacked(_slice(ptr.code, 1))), id);
        assertEq(pq.managementKeyCount(), 1);
        assertEq(pq.nonce(), 0);
    }

    function _slice(bytes memory b, uint256 from) private pure returns (bytes memory out) {
        out = new bytes(b.length - from);
        for (uint256 i; i < out.length; ++i) out[i] = b[from + i];
    }

    function test_constructor_refuses_where_the_precompile_is_missing() public {
        vm.clearMockedCalls();
        vm.expectRevert(PqClaimIssuer.KnownAnswerFailed.selector);
        new PqClaimIssuer(_keys(0));
    }

    function test_constructor_refuses_a_wrong_answer_to_either_vector() public {
        _mockWord(_katInput(KAT_VALID), 0);
        vm.expectRevert(PqClaimIssuer.KnownAnswerFailed.selector);
        new PqClaimIssuer(_keys(0));
        _mockWord(_katInput(KAT_VALID), 1);
        _mockWord(_katInput(KAT_INVALID), 1);
        vm.expectRevert(PqClaimIssuer.KnownAnswerFailed.selector);
        new PqClaimIssuer(_keys(0));
    }

    function test_constructor_refuses_an_answer_of_the_wrong_size() public {
        bytes memory one = abi.encode(uint256(1));
        bytes memory zero = abi.encode(uint256(0));
        bytes[4] memory bad = [_cut(one, 31), bytes.concat(one, hex"00"), bytes.concat(one, one), bytes("")];
        for (uint256 i; i < bad.length; ++i) {
            _mock(_katInput(KAT_VALID), bad[i]);
            vm.expectRevert(PqClaimIssuer.KnownAnswerFailed.selector);
            new PqClaimIssuer(_keys(0));
        }
        _mock(_katInput(KAT_VALID), one);
        // The invalid vector's answer, 0, must also be a whole word.
        bytes[3] memory badZero = [_cut(zero, 31), bytes.concat(zero, hex"00"), bytes("")];
        for (uint256 i; i < badZero.length; ++i) {
            _mock(_katInput(KAT_INVALID), badZero[i]);
            vm.expectRevert(PqClaimIssuer.KnownAnswerFailed.selector);
            new PqClaimIssuer(_keys(0));
        }
    }

    function _cut(bytes memory b, uint256 n) private pure returns (bytes memory out) {
        out = new bytes(n);
        for (uint256 i; i < n; ++i) out[i] = b[i];
    }

    function test_constructor_refuses_bad_management_keys() public {
        bytes[] memory none = new bytes[](0);
        vm.expectRevert(PqClaimIssuer.BadKey.selector);
        new PqClaimIssuer(none);
        bytes[] memory short = new bytes[](1);
        short[0] = new bytes(1951);
        vm.expectRevert(PqClaimIssuer.BadKey.selector);
        new PqClaimIssuer(short);
        bytes[] memory twice = new bytes[](2);
        twice[0] = keyById[keyIds[0]];
        twice[1] = keyById[keyIds[0]];
        vm.expectRevert(PqClaimIssuer.KeyExists.selector);
        new PqClaimIssuer(twice);
    }

    // ---- Claims ----

    function test_attest_builds_the_exact_message_and_the_claim_then_reads_valid() public {
        _applyAdmin(1);
        Claim memory c = _claim(0);
        vm.expectCall(MLDSA65, abi.encodePacked(keyById[c.keyId], c.signature, c.message));
        _attest(pq, c);
        assertTrue(pq.attested(c.attestationId));
        assertTrue(pq.isClaimValid(c.identity, c.topic, abi.encode(c.keyId), c.data));
    }

    function test_isClaimValid_is_false_for_anything_else() public {
        _applyAdmin(1);
        Claim memory c = _claim(0);
        _attest(pq, c);
        bytes memory sig = abi.encode(c.keyId);
        assertFalse(pq.isClaimValid(address(0xdead), c.topic, sig, c.data));
        assertFalse(pq.isClaimValid(c.identity, c.topic + 1, sig, c.data));
        assertFalse(pq.isClaimValid(c.identity, c.topic, sig, bytes.concat(c.data, hex"00")));
        assertFalse(pq.isClaimValid(c.identity, c.topic, abi.encode(keyIds[3]), c.data));
        assertFalse(pq.isClaimValid(c.identity, c.topic, abi.encodePacked(c.keyId, hex"00"), c.data));
        assertFalse(pq.isClaimValid(c.identity, c.topic, _cut(sig, 31), c.data));
        assertFalse(pq.isClaimValid(c.identity, c.topic, "", c.data));
        // The second vector was never attested.
        Claim memory d = _claim(1);
        assertFalse(pq.isClaimValid(d.identity, d.topic, abi.encode(d.keyId), d.data));
    }

    function test_attest_refuses_a_key_that_is_not_live() public {
        Claim memory c = _claim(0);
        vm.expectRevert(PqClaimIssuer.KeyNotLive.selector); // claim0 not added yet
        _attest(pq, c);
        _applyAdmin(1);
        vm.expectRevert(PqClaimIssuer.KeyNotLive.selector); // an id that names no key
        pq.attest(c.identity, c.topic, c.data, bytes32(uint256(1)), c.signature);
    }

    function test_attest_refuses_a_signature_that_is_not_3309_bytes() public {
        _applyAdmin(1);
        Claim memory c = _claim(0);
        vm.expectRevert(PqClaimIssuer.BadSignatureLength.selector);
        pq.attest(c.identity, c.topic, c.data, c.keyId, _cut(c.signature, 3308));
        vm.expectRevert(PqClaimIssuer.BadSignatureLength.selector);
        pq.attest(c.identity, c.topic, c.data, c.keyId, bytes.concat(c.signature, hex"00"));
        vm.expectRevert(PqClaimIssuer.BadSignatureLength.selector);
        pq.attest(c.identity, c.topic, c.data, c.keyId, "");
    }

    function test_attest_refuses_a_changed_binding() public {
        _applyAdmin(1);
        Claim memory c = _claim(0);
        // Each change makes another message, which the double does not know: the check answers nothing and the claim is refused.
        vm.expectRevert(PqClaimIssuer.BadSignature.selector);
        pq.attest(address(0xdead), c.topic, c.data, c.keyId, c.signature);
        vm.expectRevert(PqClaimIssuer.BadSignature.selector);
        pq.attest(c.identity, c.topic + 1, c.data, c.keyId, c.signature);
        vm.expectRevert(PqClaimIssuer.BadSignature.selector);
        pq.attest(c.identity, c.topic, bytes.concat(c.data, hex"00"), c.keyId, c.signature);
        bytes memory flipped = c.signature;
        flipped[0] ^= 0x01;
        vm.expectRevert(PqClaimIssuer.BadSignature.selector);
        pq.attest(c.identity, c.topic, c.data, c.keyId, flipped);
    }

    function test_attest_refuses_a_replay_on_another_chain() public {
        _applyAdmin(1);
        vm.chainId(chainId + 1);
        vm.expectRevert(PqClaimIssuer.BadSignature.selector);
        _attest(pq, _claim(0));
    }

    function test_attest_refuses_a_replay_to_another_issuer_with_the_same_key() public {
        // The same management key and claim key at a second issuer, whose address differs: the message differs.
        vm.setNonce(address(0xBEEF), 0);
        vm.prank(address(0xBEEF));
        PqClaimIssuer other = new PqClaimIssuer(_keys(0));
        assertTrue(address(other) != address(pq));
        _doManage(other, 1, keyIds[2], keyById[keyIds[2]], keyIds[0]);
        Claim memory c = _claim(0);
        vm.expectRevert(PqClaimIssuer.BadSignature.selector);
        _attest(other, c);
        // The vector's own admin signature does not work there either.
        Admin memory a = _admin(0);
        vm.expectRevert(PqClaimIssuer.BadSignature.selector);
        _manage(other, _adminOf(a, 1));
    }

    // The first vector's action with the nonce of the other issuer (which is 1 after its own claim key was added).
    function _adminOf(Admin memory a, uint256 n) private pure returns (Admin memory b) {
        b = a;
        b.nonce = n;
    }

    function test_attest_refuses_an_answer_that_is_not_one_word_equal_to_1() public {
        _applyAdmin(1);
        Claim memory c = _claim(0);
        bytes memory input = abi.encodePacked(keyById[c.keyId], c.signature, c.message);
        bytes memory one = abi.encode(uint256(1));
        bytes[7] memory answers = [abi.encode(uint256(0)), abi.encode(uint256(2)), _cut(one, 31), bytes.concat(one, hex"00"), bytes.concat(one, one), bytes(""), abi.encode(true, uint256(1))];
        for (uint256 i; i < answers.length; ++i) {
            _mock(input, answers[i]);
            vm.expectRevert(PqClaimIssuer.BadSignature.selector);
            _attest(pq, c);
        }
        vm.mockCallRevert(MLDSA65, input, "boom");
        vm.expectRevert(PqClaimIssuer.BadSignature.selector);
        _attest(pq, c);
        // And with the precompile missing altogether (the empty-address case).
        vm.clearMockedCalls();
        vm.expectRevert(PqClaimIssuer.BadSignature.selector);
        _attest(pq, c);
    }

    function test_attest_is_open_to_anyone_and_can_repeat() public {
        _applyAdmin(1);
        Claim memory c = _claim(0);
        vm.prank(address(0xCAFE));
        _attest(pq, c);
        _attest(pq, c);
        assertTrue(pq.attested(c.attestationId));
    }

    // ---- Key management ----

    function test_each_action_works_in_sequence_and_the_nonce_moves_by_one() public {
        for (uint256 i; i < 6; ++i) {
            assertEq(pq.nonce(), i);
            _manage(pq, _admin(i));
            assertEq(pq.nonce(), i + 1);
        }
        assertTrue(pq.claimKey(keyIds[2]) != address(0)); // 0: add claim key
        assertTrue(pq.managementKey(keyIds[1]) != address(0)); // 1: add management key
        assertTrue(pq.claimKey(keyIds[3]) != address(0)); // 2: add claim key
        assertTrue(pq.revokedKey(keyIds[3])); // 3: revoke claim key
        assertTrue(pq.revokedAttestation(_claim(1).attestationId)); // 4: revoke attestation
        assertTrue(pq.removedManagementKey(keyIds[0])); // 5: remove management key
        assertEq(pq.managementKeyCount(), 1);
    }

    function test_manage_refuses_a_nonce_out_of_order_and_a_replay() public {
        Admin memory second = _admin(1);
        vm.expectRevert(PqClaimIssuer.BadNonce.selector);
        _manage(pq, second);
        _applyAdmin(1);
        vm.expectRevert(PqClaimIssuer.BadNonce.selector); // the first again
        _manage(pq, _admin(0));
        // A signed nonce that differs from the one in the call: the message differs.
        Admin memory a = _admin(1);
        vm.expectRevert(PqClaimIssuer.BadNonce.selector);
        pq.manage(a.action, a.argument, a.signer, 5, a.deadline, a.newKey, a.signature);
    }

    function test_manage_refuses_after_the_deadline_and_allows_at_it() public {
        Admin memory a = _admin(0);
        vm.warp(a.deadline + 1);
        vm.expectRevert(PqClaimIssuer.Expired.selector);
        _manage(pq, a);
        vm.warp(a.deadline);
        _manage(pq, a);
        assertEq(pq.nonce(), 1);
        // A changed deadline is another message.
        Admin memory b = _admin(1);
        vm.expectRevert(PqClaimIssuer.BadSignature.selector);
        pq.manage(b.action, b.argument, b.signer, b.nonce, b.deadline + 1, b.newKey, b.signature);
    }

    function test_the_last_management_key_cannot_be_removed() public {
        _applyAdmin(6);
        assertEq(pq.managementKeyCount(), 1);
        vm.expectRevert(PqClaimIssuer.LastManagementKey.selector);
        _manage(pq, _admin(6));
        assertEq(pq.nonce(), 6);
    }

    function test_a_removed_management_key_signs_nothing_and_cannot_return() public {
        _applyAdmin(6);
        vm.expectRevert(PqClaimIssuer.NotManagementKey.selector);
        _manage(pq, _admin(7));
        vm.expectRevert(PqClaimIssuer.KeyRevoked.selector);
        _manage(pq, _admin(8));
        assertTrue(pq.removedManagementKey(keyIds[0]));
    }

    function test_a_revoked_claim_key_cannot_return_and_attests_nothing_more() public {
        _applyAdmin(4);
        vm.expectRevert(PqClaimIssuer.KeyNotLive.selector);
        _attest(pq, _claim(2));
        // The remaining steps first, then the re-add vector, which signs at nonce 6.
        _manage(pq, _admin(4));
        _manage(pq, _admin(5));
        vm.expectRevert(PqClaimIssuer.KeyRevoked.selector);
        _manage(pq, _admin(9));
    }

    function test_a_claim_key_revoked_keeps_its_old_attestations_invalid() public {
        _applyAdmin(3);
        Claim memory c = _claim(2); // identity 1 by claim1
        _attest(pq, c);
        assertTrue(pq.isClaimValid(c.identity, c.topic, abi.encode(c.keyId), c.data));
        _manage(pq, _admin(3)); // revoke claim1
        assertFalse(pq.isClaimValid(c.identity, c.topic, abi.encode(c.keyId), c.data));
        assertTrue(pq.attested(c.attestationId)); // never unset
    }

    function test_a_revoked_attestation_stays_revoked_and_cannot_be_attested_again() public {
        _applyAdmin(1);
        Claim memory c = _claim(1);
        _attest(pq, c);
        assertTrue(pq.isClaimValid(c.identity, c.topic, abi.encode(c.keyId), c.data));
        _applyAdminFrom(1, 5);
        assertFalse(pq.isClaimValid(c.identity, c.topic, abi.encode(c.keyId), c.data));
        // The signature is public; submitting it again does not undo the revocation.
        vm.expectRevert(PqClaimIssuer.RevokedAttestation.selector);
        _attest(pq, c);
        assertTrue(pq.revokedAttestation(c.attestationId));
    }

    function _applyAdminFrom(uint256 from, uint256 to) internal {
        for (uint256 i = from; i < to; ++i) _manage(pq, _admin(i));
    }

    function test_manage_refuses_what_is_not_signed_by_a_live_management_key_or_is_malformed() public {
        // A claim key is not a management key.
        _applyAdmin(1);
        Admin memory a = _admin(1);
        vm.expectRevert(PqClaimIssuer.NotManagementKey.selector);
        pq.manage(a.action, a.argument, keyIds[2], a.nonce, a.deadline, a.newKey, a.signature);
        // A changed argument is another message.
        vm.expectRevert(PqClaimIssuer.BadSignature.selector);
        pq.manage(a.action, bytes32(uint256(a.argument) ^ 1), a.signer, a.nonce, a.deadline, a.newKey, a.signature);
        // Another action.
        vm.expectRevert(PqClaimIssuer.BadSignature.selector);
        pq.manage(1, a.argument, a.signer, a.nonce, a.deadline, a.newKey, a.signature);
        vm.expectRevert(PqClaimIssuer.BadAction.selector);
        pq.manage(0, a.argument, a.signer, a.nonce, a.deadline, a.newKey, a.signature);
        vm.expectRevert(PqClaimIssuer.BadAction.selector);
        pq.manage(6, a.argument, a.signer, a.nonce, a.deadline, a.newKey, a.signature);
        // Signature size.
        vm.expectRevert(PqClaimIssuer.BadSignatureLength.selector);
        pq.manage(a.action, a.argument, a.signer, a.nonce, a.deadline, a.newKey, _cut(a.signature, 3308));
        // The raw key must hash to the argument and be 1,952 bytes.
        vm.expectRevert(PqClaimIssuer.BadKey.selector);
        pq.manage(a.action, a.argument, a.signer, a.nonce, a.deadline, keyById[keyIds[3]], a.signature);
        vm.expectRevert(PqClaimIssuer.BadKey.selector);
        pq.manage(a.action, a.argument, a.signer, a.nonce, a.deadline, _cut(a.newKey, 1951), a.signature);
    }

    function test_manage_refuses_a_key_for_an_action_that_takes_none_and_a_key_added_twice() public {
        _applyAdmin(1);
        // Action 2 with a key attached.
        _doManageExpectRevert(2, keyIds[3], keyById[keyIds[3]], keyIds[0], PqClaimIssuer.BadKey.selector);
        // The claim key already there.
        _doManageExpectRevert(1, keyIds[2], keyById[keyIds[2]], keyIds[0], PqClaimIssuer.KeyExists.selector);
        // A management key already there.
        _doManageExpectRevert(4, keyIds[0], keyById[keyIds[0]], keyIds[0], PqClaimIssuer.KeyExists.selector);
        // Removing a key that is not a management key; revoking a revoked key or attestation twice.
        _doManageExpectRevert(5, keyIds[2], "", keyIds[0], PqClaimIssuer.NotManagementKey.selector);
        _doManage(pq, 2, keyIds[2], "", keyIds[0]);
        _doManageExpectRevert(2, keyIds[2], "", keyIds[0], PqClaimIssuer.KeyRevoked.selector);
        _doManage(pq, 3, bytes32(uint256(7)), "", keyIds[0]);
        _doManageExpectRevert(3, bytes32(uint256(7)), "", keyIds[0], PqClaimIssuer.RevokedAttestation.selector);
    }

    function _doManageExpectRevert(uint256 action, bytes32 argument, bytes memory newKey, bytes32 signer, bytes4 err) internal {
        bytes memory sig = _filler();
        uint256 n = pq.nonce();
        _mockWord(abi.encodePacked(keyById[signer], sig, _adminMessage(address(pq), action, argument, signer, n, NOW + 1 days)), 1);
        vm.expectRevert(err);
        pq.manage(action, argument, signer, n, NOW + 1 days, newKey, sig);
    }

    function test_manage_refuses_where_the_precompile_gives_no_valid_answer() public {
        Admin memory a = _admin(0);
        bytes memory input = abi.encodePacked(keyById[a.signer], a.signature, a.message);
        _mock(input, "");
        vm.expectRevert(PqClaimIssuer.BadSignature.selector);
        _manage(pq, a);
        _mockWord(input, 0);
        vm.expectRevert(PqClaimIssuer.BadSignature.selector);
        _manage(pq, a);
        assertEq(pq.nonce(), 0);
    }

    function test_manage_signed_for_another_chain_is_refused() public {
        vm.chainId(chainId + 1);
        vm.expectRevert(PqClaimIssuer.BadSignature.selector);
        _manage(pq, _admin(0));
    }
}
