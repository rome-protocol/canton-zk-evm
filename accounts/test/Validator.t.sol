// SPDX-License-Identifier: Apache-2.0
pragma solidity ^0.8.28;

import {PqBase, INexus} from "./PqBase.sol";
import {PqValidator} from "../src/PqValidator.sol";
import {PqRecoveryExecutor} from "../src/PqRecoveryExecutor.sol";
import {PqAccountFactory} from "../src/PqAccountFactory.sol";
import {MlDsa65} from "../src/MlDsa65.sol";
import {MlDsaKat} from "../src/MlDsaKat.sol";
import {PackedUserOperation} from "../src/Interfaces.sol";

/// Answers every call with 32 bytes of `word` (or `size` bytes of it, or a revert).
contract FixedAnswer {
    uint256 public word;
    uint256 public size;
    bool public reverts;

    function set(uint256 w, uint256 s, bool r) external {
        word = w;
        size = s;
        reverts = r;
    }

    fallback() external {
        if (reverts) revert("no");
        uint256 w = word;
        uint256 n = size;
        assembly {
            mstore(0, w)
            return(0, n)
        }
    }
}

contract ValidatorTest is PqBase {
    // ---- the deploy-time known-answer check, on every contract that calls 0x13 ----

    function _expectNoDeploy() internal {
        vm.expectRevert(MlDsa65.KnownAnswerFailed.selector);
    }

    function test_deploysWithAnswersOfTheVectorFile() public {
        new PqValidator();
        new PqRecoveryExecutor(address(validator));
        new PqAccountFactory(impl, bootstrap, address(validator));
    }

    function test_noDeployWhere13HasNoCode() public {
        noPrecompile();
        _expectNoDeploy();
        new PqValidator();
        _expectNoDeploy();
        new PqRecoveryExecutor(address(validator));
        _expectNoDeploy();
        new PqAccountFactory(impl, bootstrap, address(validator));
    }

    function _weird(uint256 word, uint256 size, bool reverts) internal {
        vm.etch(ML_DSA_65, type(FixedAnswer).runtimeCode);
        FixedAnswer(ML_DSA_65).set(word, size, reverts);
    }

    function test_noDeployWhere13AnswersWrong() public {
        _weird(1, 32, false); // accepts everything: the invalid vector answers 1
        _expectNoDeploy();
        new PqValidator();
        _expectNoDeploy();
        new PqRecoveryExecutor(address(validator));
        _expectNoDeploy();
        new PqAccountFactory(impl, bootstrap, address(validator));

        _weird(0, 32, false); // refuses everything: the valid vector answers 0
        _expectNoDeploy();
        new PqValidator();
        _expectNoDeploy();
        new PqRecoveryExecutor(address(validator));
        _expectNoDeploy();
        new PqAccountFactory(impl, bootstrap, address(validator));

        _weird(1, 31, false); // not 32 bytes
        _expectNoDeploy();
        new PqValidator();
        _weird(1, 33, false);
        _expectNoDeploy();
        new PqValidator();
        _weird(1, 0, false); // no data, as an address with no code gives
        _expectNoDeploy();
        new PqValidator();
        _weird(1, 32, true); // reverts
        _expectNoDeploy();
        new PqValidator();
        _weird(2, 32, false); // a word that is neither 0 nor 1
        _expectNoDeploy();
        new PqValidator();
    }

    function test_theKatVectorsAreFromTheFile() public {
        // installFileVectors() answers only what the file lists: the two built-in vectors are in it, so a deploy works, and nothing else is answered.
        noPrecompile();
        installFileVectors();
        new PqValidator();
        // And a valid-looking vector the file does not list is not answered: the valid KAT with a longer message.
        (bool ok, bytes memory ret) = ML_DSA_65.staticcall(bytes.concat(MlDsaKat.VALID, hex"00"));
        assertTrue(ok);
        assertEq(ret.length, 0);
    }

    // ---- install ----

    function test_install_oneKeyPerAccountAndNoUninstall() public {
        bytes memory key = fakeKey("a");
        address acc = makeAddr("some account");
        vm.prank(acc);
        validator.onInstall(key);
        assertTrue(validator.isInitialized(acc));
        (address pointer, bytes32 h) = validator.keyOf(acc);
        assertEq(h, keccak256(key));
        assertEq(pointer.code.length, 1953);
        assertEq(pointer.code[0], bytes1(0x00)); // the STOP byte: the key cannot run
        vm.prank(acc);
        vm.expectRevert(PqValidator.AlreadyInstalled.selector);
        validator.onInstall(fakeKey("b"));
        vm.prank(acc);
        vm.expectRevert(PqValidator.CannotUninstall.selector);
        validator.onUninstall("");
        assertTrue(validator.isModuleType(1));
        assertFalse(validator.isModuleType(2));
        assertFalse(validator.isInitialized(makeAddr("another")));
    }

    function test_install_keyLength() public {
        vm.expectRevert(MlDsa65.BadKeyLength.selector);
        validator.onInstall(new bytes(1951));
        vm.expectRevert(MlDsa65.BadKeyLength.selector);
        validator.onInstall(new bytes(1953));
        vm.expectRevert(MlDsa65.BadKeyLength.selector);
        validator.onInstall("");
    }

    // ---- user operations ----

    function test_validateUserOp_validWrongAndMalformedSignatures() public {
        (address account, bytes memory key) = _onboard("v");
        PackedUserOperation memory op = _op(account, 0, _call(target, 0, ""));
        bytes32 h = ep.getUserOpHash(op);
        bytes memory sig = fakeSignature("ok");
        accept(key, sig, abi.encodePacked(h));
        op.signature = sig;
        vm.prank(account);
        assertEq(validator.validateUserOp(op, h), 0);
        // A signature the precompile does not accept.
        op.signature = fakeSignature("other");
        vm.prank(account);
        assertEq(validator.validateUserOp(op, h), 1);
        // The right signature for another operation hash.
        op.signature = sig;
        vm.prank(account);
        assertEq(validator.validateUserOp(op, bytes32(uint256(h) ^ 1)), 1);
        // The right bytes, one too short and one too long: refused before 0x13 is asked.
        op.signature = abi.encodePacked(sig, hex"00");
        vm.prank(account);
        assertEq(validator.validateUserOp(op, h), 1);
        op.signature = new bytes(0);
        vm.prank(account);
        assertEq(validator.validateUserOp(op, h), 1);
        bytes memory shortSig = new bytes(3308);
        for (uint256 i; i < 3308; ++i) {
            shortSig[i] = sig[i];
        }
        op.signature = shortSig;
        vm.prank(account);
        assertEq(validator.validateUserOp(op, h), 1);
        // A caller with no key.
        op.signature = sig;
        vm.prank(makeAddr("no key"));
        assertEq(validator.validateUserOp(op, h), 1);
    }

    function test_operationWithoutThePrecompileIsRefused() public {
        (address account, bytes memory key) = _onboard("p");
        vm.deal(account, 5 ether);
        PackedUserOperation memory op = _op(account, 0, _call(target, 1 ether, ""));
        _sign(op, key, "s");
        noPrecompile(); // 0x13 has no code: the call succeeds with no data, and that must not count as a valid answer
        vm.expectRevert();
        _send(op);
        assertEq(target.balance, 0);
    }

    function test_theOperationOfAnotherAccountWithTheSameKeyIsRefused() public {
        // Two accounts of one key: the hash of an operation binds its sender, so one account's accepted signature is not the other's.
        bytes memory key = fakeKey("shared");
        vm.prank(user);
        address a = factory.createAccount(key);
        address user2 = makeAddr("user2");
        vm.prank(user2);
        address b = factory.createAccount(key);
        assertTrue(a != b);
        vm.deal(a, 3 ether);
        vm.deal(b, 3 ether);
        ep.depositTo{value: 1 ether}(a);
        ep.depositTo{value: 1 ether}(b);
        PackedUserOperation memory opA = _op(a, 0, _call(target, 1 ether, ""));
        _sign(opA, key, "for a");
        PackedUserOperation memory opB = _op(b, 0, _call(target, 1 ether, ""));
        opB.signature = opA.signature; // A's signature on B's operation
        vm.expectRevert();
        _send(opB);
        _send(opA);
        assertEq(target.balance, 1 ether);
    }

    function test_aBigSignatureReachesTheValidatorUnchanged() public {
        // The double answers 1 only for the exact key, signature and hash: so an operation that goes through carried its 3,309 bytes unchanged.
        (address account, bytes memory key) = _onboard("size");
        vm.deal(account, 2 ether);
        PackedUserOperation memory op = _op(account, 0, _call(target, 1 ether, ""));
        assertEq(_sign(op, key, "size").length, 3309);
        _send(op);
        assertEq(target.balance, 1 ether);
    }

    // ---- key replacement ----

    function test_replaceKey_onlyTheAccountItself_throughItsKey() public {
        (address account, bytes memory key) = _onboard("old");
        vm.deal(account, 2 ether);
        bytes memory newKey = fakeKey("new");
        // Nobody else: a caller with no key.
        vm.prank(makeAddr("stranger"));
        vm.expectRevert(PqValidator.NotInstalled.selector);
        validator.replaceKey(newKey);
        // The EOA that onboarded the account, as any other caller, replaces nothing of the account's.
        vm.prank(user);
        vm.expectRevert(PqValidator.NotInstalled.selector);
        validator.replaceKey(newKey);
        (, bytes32 before_) = validator.keyOf(account);
        assertEq(before_, keccak256(key));
        // An operation its key signed calls the validator from the account.
        _run(account, key, _call(address(validator), 0, abi.encodeCall(PqValidator.replaceKey, (newKey))), "replace");
        (address pointer, bytes32 h) = validator.keyOf(account);
        assertEq(h, keccak256(newKey));
        assertEq(pointer.code.length, 1953);
        // The old key is dead, the new one works.
        PackedUserOperation memory op = _op(account, 0, _call(target, 1 ether, ""));
        _sign(op, key, "old after");
        vm.expectRevert();
        _send(op);
        _run(account, newKey, _call(target, 1 ether, ""), "new key");
        assertEq(target.balance, 1 ether);
    }

    function test_replaceKey_badLength() public {
        (address account,) = _onboard("len");
        vm.prank(account);
        vm.expectRevert(MlDsa65.BadKeyLength.selector);
        validator.replaceKey(new bytes(1951));
    }

    function test_replaceKeyFromPointer_checksWhatThePointerHolds() public {
        (address account,) = _onboard("ptr");
        bytes memory k = fakeKey("pointed");
        address good = address(new Pointer(bytes.concat(hex"00", k)));
        vm.prank(account);
        vm.expectRevert(PqValidator.BadPointer.selector);
        validator.replaceKeyFromPointer(good, keccak256("another hash"));
        address noStop = address(new Pointer(bytes.concat(hex"01", k)));
        vm.prank(account);
        vm.expectRevert(PqValidator.BadPointer.selector);
        validator.replaceKeyFromPointer(noStop, keccak256(k));
        address shortCode = address(new Pointer(bytes.concat(hex"00", fakeBytes("short", 1951))));
        vm.prank(account);
        vm.expectRevert(PqValidator.BadPointer.selector);
        validator.replaceKeyFromPointer(shortCode, keccak256(fakeBytes("short", 1951)));
        vm.prank(account);
        vm.expectRevert(PqValidator.BadPointer.selector);
        validator.replaceKeyFromPointer(makeAddr("no code"), keccak256(k));
        // The right pointer, only for an account that has a key.
        vm.prank(makeAddr("no key"));
        vm.expectRevert(PqValidator.NotInstalled.selector);
        validator.replaceKeyFromPointer(good, keccak256(k));
        vm.prank(account);
        validator.replaceKeyFromPointer(good, keccak256(k));
        (address p, bytes32 h) = validator.keyOf(account);
        assertEq(p, good);
        assertEq(h, keccak256(k));
    }

    // ---- ERC-1271 through the account ----

    function _isValid(address account, bytes32 hash, bytes memory sig) internal view returns (bytes4) {
        // Nexus takes the validator's address off the front of the signature; address(0) is the default validator, ours.
        return INexus(account).isValidSignature(hash, abi.encodePacked(address(0), sig));
    }

    function test_erc1271_personalSign_neverTheBareHash() public {
        (address account, bytes memory key) = _onboard("1271");
        bytes32 hash = keccak256("an application hash");
        bytes memory sig = fakeSignature("1271");
        // The validator derives the digest from ERC-7739; a signature the double accepts for it passes.
        (, bytes32 digest) = validator.erc7739Digest(account, hash, sig);
        accept(key, sig, abi.encodePacked(digest));
        assertEq(_isValid(account, hash, sig), bytes4(0x1626ba7e));
        // A signature over the bare hash (what a replay from another account with the same key would carry) does not pass.
        bytes memory sig2 = fakeSignature("bare");
        accept(key, sig2, abi.encodePacked(hash));
        assertEq(_isValid(account, hash, sig2), bytes4(0xffffffff));
    }

    function test_erc1271_aSignatureOfOneAccountIsNotValidOnAnotherOfTheSameKey() public {
        bytes memory key = fakeKey("same key");
        vm.prank(user);
        address a = factory.createAccount(key);
        vm.prank(makeAddr("user2"));
        address b = factory.createAccount(key);
        bytes32 hash = keccak256("permit");
        bytes memory sig = fakeSignature("replay");
        (, bytes32 digestA) = validator.erc7739Digest(a, hash, sig);
        accept(key, sig, abi.encodePacked(digestA));
        assertEq(_isValid(a, hash, sig), bytes4(0x1626ba7e));
        assertEq(_isValid(b, hash, sig), bytes4(0xffffffff));
    }

    function test_erc1271_onAnotherChainTheSignatureIsNotValid() public {
        (address account, bytes memory key) = _onboard("chain");
        bytes32 hash = keccak256("permit");
        bytes memory sig = fakeSignature("chain sig");
        (, bytes32 digest) = validator.erc7739Digest(account, hash, sig);
        accept(key, sig, abi.encodePacked(digest));
        assertEq(_isValid(account, hash, sig), bytes4(0x1626ba7e));
        vm.chainId(1);
        assertEq(_isValid(account, hash, sig), bytes4(0xffffffff));
    }

    function test_erc1271_typedDataSign() public {
        (address account, bytes memory key) = _onboard("typed");
        bytes32 app = keccak256("app");
        bytes32 contents = keccak256("contents");
        bytes32 hash = keccak256(abi.encodePacked(hex"1901", app, contents));
        string memory t = "Order(address maker,uint256 amount)";
        bytes memory sig = fakeSignature("typed");
        bytes memory data = abi.encodePacked(sig, app, contents, bytes(t), uint16(bytes(t).length));
        (bool ok, bytes32 digest) = validator.erc7739Digest(account, hash, data);
        assertTrue(ok);
        accept(key, sig, abi.encodePacked(digest));
        assertEq(_isValid(account, hash, data), bytes4(0x1626ba7e));
        // The same signature with another contents type is another digest.
        string memory t2 = "Order(address maker,uint256 amount,uint256 nonce)";
        assertEq(_isValid(account, hash, abi.encodePacked(sig, app, contents, bytes(t2), uint16(bytes(t2).length))), bytes4(0xffffffff));
        // A lowercase name is refused whatever the signature.
        string memory t3 = "order(address maker,uint256 amount)";
        accept(key, sig, abi.encodePacked(digest));
        assertEq(_isValid(account, hash, abi.encodePacked(sig, app, contents, bytes(t3), uint16(bytes(t3).length))), bytes4(0xffffffff));
    }

    function test_erc1271_detection_throughNexus() public {
        (address account,) = _onboard("det");
        bytes32 detect = 0x7739773977397739773977397739773977397739773977397739773977397739;
        assertEq(INexus(account).isValidSignature(detect, ""), bytes4(0x77390001));
    }

    function test_erc1271_aWrongLengthOrAnEcdsaSizedSignatureIsInvalid() public {
        (address account,) = _onboard("ecdsa");
        bytes32 hash = keccak256("hash");
        assertEq(_isValid(account, hash, new bytes(65)), bytes4(0xffffffff));
        assertEq(_isValid(account, hash, new bytes(0)), bytes4(0xffffffff));
        assertEq(_isValid(account, hash, new bytes(3309)), bytes4(0xffffffff));
    }

    function test_theProxyIsOurValidatorsOnlyDefault() public {
        (address account,) = _onboard("cfg");
        (address[] memory vs,) = INexus(account).getValidatorsPaginated(address(1), 10);
        assertEq(vs.length, 0, "no validator beside the default one");
        assertFalse(INexus(account).isModuleInstalled(MODULE_VALIDATOR, address(validator), ""));
    }
}

/// A contract whose code is exactly `code`.
contract Pointer {
    constructor(bytes memory code) {
        assembly {
            return(add(code, 32), mload(code))
        }
    }
}
