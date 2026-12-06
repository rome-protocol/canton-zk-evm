// SPDX-License-Identifier: Apache-2.0
pragma solidity ^0.8.28;

import {PqBase, INexus} from "./PqBase.sol";
import {PqRecoveryExecutor} from "../src/PqRecoveryExecutor.sol";
import {MlDsa65} from "../src/MlDsa65.sol";
import {PackedUserOperation} from "../src/Interfaces.sol";

contract RecoveryTest is PqBase {
    address internal account;
    bytes internal hotKey;
    bytes internal coldKey;
    address internal constant SENTINEL = address(1);

    function _install(string memory label, uint48 delay) internal {
        (account, hotKey) = _onboard(label);
        coldKey = fakeKey(string.concat("cold ", label));
        vm.deal(account, 5 ether);
        _run(account, hotKey, _call(account, 0, abi.encodeCall(INexus.installModule, (MODULE_EXECUTOR, address(executor), abi.encode(coldKey, delay)))), "install executor");
    }

    function _coldSign(address acct, bytes memory newKey, uint256 nonce, string memory label) internal returns (bytes memory sig) {
        sig = fakeSignature(label);
        accept(coldKey, sig, executor.recoveryMessage(acct, keccak256(newKey), nonce));
    }

    function _start(bytes memory newKey, string memory label) internal {
        (, , uint256 nonce) = executor.configOf(account);
        executor.startRecovery(account, newKey, _coldSign(account, newKey, nonce, label));
    }

    function test_installed() public {
        _install("i", 0);
        assertTrue(INexus(account).isModuleInstalled(MODULE_EXECUTOR, address(executor), ""));
        (bytes32 coldHash, uint48 delay, uint256 nonce) = executor.configOf(account);
        assertEq(coldHash, keccak256(coldKey));
        assertEq(delay, 48 hours, "default delay");
        assertEq(nonce, 0);
        assertTrue(executor.isInitialized(account));
        assertTrue(executor.isModuleType(2));
        assertFalse(executor.isModuleType(1));
    }

    function test_theMessageIsSixWords() public {
        _install("m", 0);
        bytes memory m = executor.recoveryMessage(account, keccak256("new"), 7);
        assertEq(m.length, 192);
        assertEq(m, abi.encode(keccak256("Rome PQ recovery v1"), block.chainid, address(executor), account, keccak256("new"), uint256(7)));
        assertEq(executor.RECOVERY_TAG(), keccak256("Rome PQ recovery v1"));
    }

    function test_lostHotKey_startWaitFinish() public {
        _install("h", 0);
        bytes memory newKey = fakeKey("replacement");
        // The user's EOA, any other EOA: anyone starts it.
        vm.prank(makeAddr("anyone"));
        _start(newKey, "start");
        (bytes32 nh, uint48 readyAt) = executor.requestOf(account);
        assertEq(nh, keccak256(newKey));
        assertEq(readyAt, block.timestamp + 48 hours);
        (, , uint256 nonce) = executor.configOf(account);
        assertEq(nonce, 1);
        // Too early.
        vm.warp(readyAt - 1);
        vm.expectRevert(abi.encodeWithSelector(PqRecoveryExecutor.NotReady.selector, readyAt));
        executor.finishRecovery(account);
        // After the delay, anyone finishes.
        vm.warp(readyAt);
        vm.prank(makeAddr("somebody else"));
        executor.finishRecovery(account);
        (, bytes32 h) = validator.keyOf(account);
        assertEq(h, keccak256(newKey));
        (bytes32 nh2, uint48 r2) = executor.requestOf(account);
        assertEq(nh2, bytes32(0));
        assertEq(r2, 0);
        // The old hot key moves nothing now; the new one does.
        PackedUserOperation memory op = _op(account, 0, _call(target, 1 ether, ""));
        _sign(op, hotKey, "old hot");
        vm.expectRevert();
        _send(op);
        _run(account, newKey, _call(target, 1 ether, ""), "new hot");
        assertEq(target.balance, 1 ether);
        // And a second finish has nothing to finish.
        vm.expectRevert(PqRecoveryExecutor.NoRequest.selector);
        executor.finishRecovery(account);
    }

    function test_shortDelay() public {
        _install("s", 60);
        _start(fakeKey("r"), "start");
        (, uint48 readyAt) = executor.requestOf(account);
        assertEq(readyAt, block.timestamp + 60);
        vm.warp(readyAt);
        executor.finishRecovery(account);
    }

    // ---- what the cold key's signature is bound to ----

    function test_aSignatureForAnotherChainExecutorAccountNonceOrKeyIsRefused() public {
        _install("b", 0);
        bytes memory newKey = fakeKey("n");
        (, , uint256 nonce) = executor.configOf(account);

        // another chain
        vm.chainId(1);
        bytes memory sigOtherChain = _coldSign(account, newKey, nonce, "other chain");
        vm.chainId(31337);
        vm.expectRevert(PqRecoveryExecutor.BadSignature.selector);
        executor.startRecovery(account, newKey, sigOtherChain);

        // another executor that uses the same cold key
        PqRecoveryExecutor other = new PqRecoveryExecutor(address(validator));
        bytes memory sigOtherExecutor = fakeSignature("other executor");
        accept(coldKey, sigOtherExecutor, other.recoveryMessage(account, keccak256(newKey), nonce));
        vm.expectRevert(PqRecoveryExecutor.BadSignature.selector);
        executor.startRecovery(account, newKey, sigOtherExecutor);

        // another account that shares the cold key
        bytes memory sigOtherAccount = _coldSign(makeAddr("another account"), newKey, nonce, "other account");
        vm.expectRevert(PqRecoveryExecutor.BadSignature.selector);
        executor.startRecovery(account, newKey, sigOtherAccount);

        // another nonce
        bytes memory sigOtherNonce = _coldSign(account, newKey, nonce + 1, "other nonce");
        vm.expectRevert(PqRecoveryExecutor.BadSignature.selector);
        executor.startRecovery(account, newKey, sigOtherNonce);

        // another new key
        bytes memory sigOtherKey = _coldSign(account, fakeKey("another new key"), nonce, "other key");
        vm.expectRevert(PqRecoveryExecutor.BadSignature.selector);
        executor.startRecovery(account, newKey, sigOtherKey);

        // a signature with the wrong size, or none the precompile accepts
        vm.expectRevert(PqRecoveryExecutor.BadSignature.selector);
        executor.startRecovery(account, newKey, new bytes(3308));
        vm.expectRevert(PqRecoveryExecutor.BadSignature.selector);
        executor.startRecovery(account, newKey, fakeSignature("never accepted"));

        // none of it left a request or used the nonce
        (, uint48 readyAt) = executor.requestOf(account);
        assertEq(readyAt, 0);
        (, , uint256 nonceAfter) = executor.configOf(account);
        assertEq(nonceAfter, nonce);

        // and the right one passes
        _start(newKey, "right");
    }

    function test_withoutThePrecompileNothingStarts() public {
        _install("np", 0);
        bytes memory newKey = fakeKey("n");
        bytes memory sig = _coldSign(account, newKey, 0, "sig");
        noPrecompile();
        vm.expectRevert(PqRecoveryExecutor.BadSignature.selector);
        executor.startRecovery(account, newKey, sig);
    }

    function test_startNeedsAnInstalledExecutorAndNoPendingRequest() public {
        (address plain,) = _onboard("plain");
        vm.expectRevert(PqRecoveryExecutor.NotInstalled.selector);
        executor.startRecovery(plain, fakeKey("n"), fakeSignature("x"));
        _install("pend", 0);
        _start(fakeKey("one"), "one");
        bytes memory k2 = fakeKey("two");
        bytes memory s2 = _coldSign(account, k2, 1, "two");
        vm.expectRevert(PqRecoveryExecutor.RequestPending.selector);
        executor.startRecovery(account, k2, s2);
    }

    function test_newKeyMustHaveTheRightSize() public {
        _install("size", 0);
        bytes memory bad = new bytes(1951);
        bytes memory sig = _coldSign(account, bad, 0, "bad");
        vm.expectRevert(MlDsa65.BadKeyLength.selector);
        executor.startRecovery(account, bad, sig);
    }

    // ---- cancel ----

    function test_cancel_onlyTheAccount_andTheOldSignatureIsDead() public {
        _install("c", 0);
        bytes memory newKey = fakeKey("n");
        bytes memory sig = _coldSign(account, newKey, 0, "start");
        executor.startRecovery(account, newKey, sig);
        // Not the user's EOA, not anyone else: they have no request of their own to cancel.
        vm.prank(user);
        vm.expectRevert(PqRecoveryExecutor.NoRequest.selector);
        executor.cancelRecovery();
        vm.prank(makeAddr("anyone"));
        vm.expectRevert(PqRecoveryExecutor.NoRequest.selector);
        executor.cancelRecovery();
        (, uint48 r) = executor.requestOf(account);
        assertGt(r, 0);
        // The account, in an operation its hot key signed.
        _run(account, hotKey, _call(address(executor), 0, abi.encodeCall(PqRecoveryExecutor.cancelRecovery, ())), "cancel");
        (, uint48 r2) = executor.requestOf(account);
        assertEq(r2, 0);
        (, , uint256 nonce) = executor.configOf(account);
        assertEq(nonce, 2, "start and cancel each used a nonce");
        // The cancelled request never finishes, and its signature never starts another one.
        vm.warp(block.timestamp + 3 days);
        vm.expectRevert(PqRecoveryExecutor.NoRequest.selector);
        executor.finishRecovery(account);
        vm.expectRevert(PqRecoveryExecutor.BadSignature.selector);
        executor.startRecovery(account, newKey, sig);
        // A fresh request works.
        (, , uint256 n2) = executor.configOf(account);
        executor.startRecovery(account, newKey, _coldSign(account, newKey, n2, "again"));
    }

    // ---- what the executor can and cannot do ----

    function test_onlyAnInstalledExecutorCanCallExecuteFromExecutor() public {
        _install("e", 0);
        // The recovery executor of another account installation, or any contract: the account refuses.
        vm.prank(makeAddr("attacker contract"));
        vm.expectRevert();
        INexus(account).executeFromExecutor(MODE_SINGLE, abi.encodePacked(target, uint256(1 ether), ""));
        // Even the executor itself can only do what its code does: nothing moves funds.
        vm.prank(address(executor));
        INexus(account).executeFromExecutor(MODE_SINGLE, abi.encodePacked(target, uint256(0), ""));
        // (The call above shows the account trusts the installed executor; the executor's code never builds any other call than the key replacement.)
        assertEq(target.balance, 0);
    }

    function test_theColdKeyNeverSignsOperationsOrErc1271() public {
        _install("cold", 0);
        vm.deal(account, 5 ether);
        PackedUserOperation memory op = _op(account, 0, _call(target, 1 ether, ""));
        bytes memory sig = fakeSignature("cold signs an op");
        accept(coldKey, sig, abi.encodePacked(ep.getUserOpHash(op)));
        op.signature = sig;
        vm.expectRevert();
        _send(op);
        bytes32 hash = keccak256("h");
        (, bytes32 digest) = validator.erc7739Digest(account, hash, sig);
        accept(coldKey, sig, abi.encodePacked(digest));
        assertEq(INexus(account).isValidSignature(hash, abi.encodePacked(address(0), sig)), bytes4(0xffffffff));
    }

    function test_coldKeyAndDelayChangeOnlyByTheAccount() public {
        _install("set", 0);
        bytes memory cold2 = fakeKey("cold two");
        vm.prank(makeAddr("stranger"));
        vm.expectRevert(PqRecoveryExecutor.NotInstalled.selector);
        executor.setColdKey(cold2, 30);
        // Another account's cold key is not touched by a stranger either (state is the caller's).
        vm.prank(user);
        vm.expectRevert(PqRecoveryExecutor.NotInstalled.selector);
        executor.setColdKey(cold2, 30);
        _run(account, hotKey, _call(address(executor), 0, abi.encodeCall(PqRecoveryExecutor.setColdKey, (cold2, uint48(30)))), "set cold");
        (bytes32 h, uint48 delay,) = executor.configOf(account);
        assertEq(h, keccak256(cold2));
        assertEq(delay, 30);
        // The old cold key's signature no longer starts a recovery.
        bytes memory newKey = fakeKey("n");
        bytes memory oldColdSig = _coldSign(account, newKey, 0, "old cold");
        vm.expectRevert(PqRecoveryExecutor.BadSignature.selector);
        executor.startRecovery(account, newKey, oldColdSig);
        coldKey = cold2;
        _start(newKey, "new cold");
    }

    function test_uninstallClearsTheRequestAndKeepsTheNonce() public {
        _install("u", 0);
        bytes memory newKey = fakeKey("n");
        bytes memory sig = _coldSign(account, newKey, 0, "first");
        executor.startRecovery(account, newKey, sig);
        _run(account, hotKey, _call(account, 0, abi.encodeCall(INexus.uninstallModule, (MODULE_EXECUTOR, address(executor), abi.encode(SENTINEL, bytes("")))))
            , "uninstall");
        assertFalse(executor.isInitialized(account));
        (, uint48 r) = executor.requestOf(account);
        assertEq(r, 0);
        vm.warp(block.timestamp + 3 days);
        vm.expectRevert(PqRecoveryExecutor.NoRequest.selector);
        executor.finishRecovery(account);
        (, , uint256 nonce) = executor.configOf(account);
        assertEq(nonce, 1, "the nonce stays");
        vm.expectRevert(PqRecoveryExecutor.NotInstalled.selector);
        executor.startRecovery(account, newKey, sig);
        // Installed again with the same cold key, the old signature is still dead.
        _run(account, hotKey, _call(account, 0, abi.encodeCall(INexus.installModule, (MODULE_EXECUTOR, address(executor), abi.encode(coldKey, uint48(0))))), "reinstall");
        vm.expectRevert(PqRecoveryExecutor.BadSignature.selector);
        executor.startRecovery(account, newKey, sig);
        _start(newKey, "after reinstall");
    }

    function test_installTwiceAndBadColdKey() public {
        _install("twice", 0);
        vm.prank(account);
        vm.expectRevert(PqRecoveryExecutor.AlreadyInstalled.selector);
        executor.onInstall(abi.encode(fakeKey("x"), uint48(0)));
        vm.prank(makeAddr("fresh account"));
        vm.expectRevert(MlDsa65.BadKeyLength.selector);
        executor.onInstall(abi.encode(new bytes(10), uint48(0)));
        vm.expectRevert(PqRecoveryExecutor.ZeroValidator.selector);
        new PqRecoveryExecutor(address(0));
    }
}
