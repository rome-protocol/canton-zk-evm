// SPDX-License-Identifier: Apache-2.0
pragma solidity ^0.8.28;

import {Vm} from "forge-std/Vm.sol";
import {PqBase, INexus, IEntryPoint} from "./PqBase.sol";
import {PqRecoveryExecutor} from "../src/PqRecoveryExecutor.sol";
import {PqAccountFactory} from "../src/PqAccountFactory.sol";
import {PackedUserOperation} from "../src/Interfaces.sol";

/// An ERC-7579 validator that an ECDSA key controls: what a Rome key, the factory or the deployer would try to put in front of an account.
contract EcdsaValidator {
    address public immutable OWNER;

    constructor(address owner) {
        OWNER = owner;
    }

    function isModuleType(uint256 t) external pure returns (bool) {
        return t == 1;
    }

    function onInstall(bytes calldata) external {}
    function onUninstall(bytes calldata) external {}

    function isInitialized(address) external pure returns (bool) {
        return true;
    }

    function _check(bytes32 h, bytes memory sig) internal view returns (bool) {
        if (sig.length != 65) return false;
        bytes32 r;
        bytes32 s;
        uint8 v;
        assembly {
            r := mload(add(sig, 32))
            s := mload(add(sig, 64))
            v := byte(0, mload(add(sig, 96)))
        }
        return ecrecover(h, v, r, s) == OWNER;
    }

    function validateUserOp(PackedUserOperation calldata op, bytes32 h) external view returns (uint256) {
        return _check(h, op.signature) ? 0 : 1;
    }

    function isValidSignatureWithSender(address, bytes32 h, bytes calldata sig) external view returns (bytes4) {
        return _check(h, sig) ? bytes4(0x1626ba7e) : bytes4(0xffffffff);
    }
}

struct EmergencyUninstall {
    address hook;
    uint256 hookType;
    bytes deInitData;
    uint256 nonce;
}

/// Deploys an account in one transaction and calls it again in that transaction (the one case where Nexus's init flag is still set).
contract SameTransaction {
    function run(PqAccountFactory f, bytes calldata key, bytes calldata initData) external returns (address account) {
        account = f.createAccount(key);
        INexus(account).initializeAccount(initData);
    }
}

/// The invariant of design 4.2: no path moves the account's funds or changes it with an ECDSA signature. Only its own ML-DSA key can,
/// the hot key for everything and the cold key only to replace the hot key after the delay.
contract InvariantTest is PqBase {
    Vm.Wallet internal formerKey; // the user's own ECDSA key: its EOA is `user`
    address internal rome = makeAddr("a Rome key");
    address internal account;
    bytes internal hotKey;
    EcdsaValidator internal ecdsaValidator;
    address internal impl2;

    bytes32 internal constant ERC1967_IMPLEMENTATION = 0x360894a13ba1a3210667c828492db98dca3e2076cc3735a920a3ca505d382bbc;
    bytes32 internal constant ERC1967_ADMIN = 0xb53127684a568b3173ae13b9f8a6016e243e63b6e8ee1178d6a717850b5d6103;
    bytes32 internal constant ERC1967_BEACON = 0xa3f0ad74e5423aebfd80d3ef4346578335a9a72aeaee59ff6cb3582b35133d50;

    function setUp() public override {
        super.setUp();
        formerKey = vm.createWallet("the user's former ECDSA key");
        user = formerKey.addr;
        ecdsaValidator = new EcdsaValidator(formerKey.addr);
        (account, hotKey) = _onboard("hot");
        vm.deal(account, 10 ether);
        bytes memory dead = fakeBytes("Rome PQ: a key nobody holds", 1952);
        impl2 = deployCode("out/Nexus.sol/Nexus.json", abi.encode(address(ep), address(validator), dead));
    }

    function _attackers() internal view returns (address[4] memory a) {
        a = [user, address(factory), address(this), rome];
    }

    // ---- the authority set ----

    struct Authority {
        address implementation;
        address admin;
        address beacon;
        address hook;
        uint256 validators;
        uint256 executors;
        address keyPointer;
        bytes32 keyHash;
        uint256 balance;
    }

    function _authority(address acc) internal view returns (Authority memory a) {
        a.implementation = address(uint160(uint256(vm.load(acc, ERC1967_IMPLEMENTATION))));
        a.admin = address(uint160(uint256(vm.load(acc, ERC1967_ADMIN))));
        a.beacon = address(uint160(uint256(vm.load(acc, ERC1967_BEACON))));
        a.hook = INexus(acc).getActiveHook();
        (address[] memory vs,) = INexus(acc).getValidatorsPaginated(address(1), 100);
        (address[] memory es,) = INexus(acc).getExecutorsPaginated(address(1), 100);
        a.validators = vs.length;
        a.executors = es.length;
        (a.keyPointer, a.keyHash) = validator.keyOf(acc);
        a.balance = acc.balance;
    }

    function _same(Authority memory x, Authority memory y) internal pure returns (bool) {
        return keccak256(abi.encode(x)) == keccak256(abi.encode(y));
    }

    function test_theAuthoritySetAfterOnboardingIsTheExpectedOne() public view {
        Authority memory a = _authority(account);
        assertEq(a.implementation, impl);
        assertEq(a.admin, address(0), "no admin, no ProxyAdmin");
        assertEq(a.beacon, address(0), "no beacon");
        assertEq(a.hook, address(0));
        assertEq(a.validators, 0, "our validator is the default one and the only one");
        assertEq(a.executors, 0);
        assertEq(a.keyHash, keccak256(hotKey));
        assertEq(vm.load(account, bytes32(uint256(uint160(account)))), bytes32(0), "the older implementation slot (the account's own address) is empty");
        // No fallback handler for the selectors of the token callbacks and the default selector.
        bytes4[4] memory sels = [bytes4(0x150b7a02), bytes4(0xf23a6e61), bytes4(0xbc197c81), bytes4(0)];
        for (uint256 i; i < sels.length; ++i) {
            (, address h) = INexus(account).getFallbackHandlerBySelector(sels[i]);
            assertEq(h, address(0));
        }
        assertFalse(INexus(account).isModuleInstalled(MODULE_VALIDATOR, address(ecdsaValidator), ""));
        assertEq(account.code.length > 0, true);
    }

    function test_onboardingWritesOnlyTheImplementationSlotToTheAccountAndTheKeyToTheValidator() public {
        bytes memory key = fakeKey("another");
        vm.prank(user);
        vm.startStateDiffRecording();
        address acc = factory.createAccount(key);
        Vm.AccountAccess[] memory accesses = vm.stopAndReturnStateDiff();
        uint256 writes;
        for (uint256 i; i < accesses.length; ++i) {
            for (uint256 j; j < accesses[i].storageAccesses.length; ++j) {
                Vm.StorageAccess memory s = accesses[i].storageAccesses[j];
                if (!s.isWrite || s.reverted) continue;
                if (s.account == acc) {
                    ++writes;
                    assertEq(s.slot, ERC1967_IMPLEMENTATION, "the account's only storage write is the implementation slot");
                    assertEq(address(uint160(uint256(s.newValue))), impl);
                }
            }
        }
        assertEq(writes, 1);
    }

    function test_onboardingEmitsOnlyTheExpectedEvents() public {
        bytes memory key = fakeKey("events");
        vm.recordLogs();
        vm.prank(user);
        address acc = factory.createAccount(key);
        Vm.Log[] memory logs = vm.getRecordedLogs();
        // Upgraded (the proxy), KeyInstalled (the validator), AccountCreated (the factory): no ModuleInstalled, no ownership event.
        bool upgraded;
        bool keyInstalled;
        bool created;
        for (uint256 i; i < logs.length; ++i) {
            bytes32 t = logs[i].topics[0];
            if (logs[i].emitter == acc && t == keccak256("Upgraded(address)")) upgraded = true;
            else if (logs[i].emitter == address(validator) && t == keccak256("KeyInstalled(address,bytes32)")) keyInstalled = true;
            else if (logs[i].emitter == address(factory) && t == keccak256("AccountCreated(address,address,bytes32)")) created = true;
            else revert("an event nobody expected");
        }
        assertTrue(upgraded && keyInstalled && created);
    }

    // ---- every path, as the former ECDSA key, the factory, the deployer and a Rome key ----

    /// The call fails, and fails for the reason that closes the path (the error given), not for a wrong encoding.
    function _mustFail(address attacker, address to, bytes memory data, bytes4 reason) internal {
        vm.prank(attacker);
        (bool ok, bytes memory ret) = to.call(data);
        assertFalse(ok, "a path that should be closed answered");
        assertEq(bytes4(ret), reason, "it failed, but not for the closing reason");
    }

    bytes4 internal constant UNAUTHORIZED = bytes4(keccak256("AccountAccessUnauthorized()"));
    bytes4 internal constant NOT_INITIALIZABLE = bytes4(keccak256("NotInitializable()"));
    bytes4 internal constant INVALID_MODULE = bytes4(keccak256("InvalidModule(address)"));
    bytes4 internal constant MISSING_FALLBACK = bytes4(keccak256("MissingFallbackHandler(bytes4)"));
    bytes4 internal constant EMERGENCY_SIG = bytes4(keccak256("EmergencyUninstallSigError()"));
    bytes4 internal constant EXECUTE_COMPOSABLE = 0xea5a6d91;

    function test_directCallsToTheAccountFail_forEveryAttacker() public {
        Authority memory before_ = _authority(account);
        PackedUserOperation memory op = _op(account, 0, "");
        address[4] memory attackers = _attackers();
        for (uint256 i; i < attackers.length; ++i) {
            address a = attackers[i];
            _mustFail(a, account, _call(a, 5 ether, ""), UNAUTHORIZED);
            _mustFail(a, account, abi.encodeCall(INexus.executeFromExecutor, (MODE_SINGLE, abi.encodePacked(a, uint256(5 ether), ""))), INVALID_MODULE);
            uint256[7] memory types = [uint256(0), 1, 2, 3, 4, 8, 9];
            for (uint256 t; t < types.length; ++t) {
                _mustFail(a, account, abi.encodeCall(INexus.installModule, (types[t], address(ecdsaValidator), "")), UNAUTHORIZED);
                _mustFail(a, account, abi.encodeCall(INexus.uninstallModule, (types[t], address(ecdsaValidator), "")), UNAUTHORIZED);
            }
            _mustFail(a, account, abi.encodeCall(INexus.uninstallModule, (MODULE_VALIDATOR, address(validator), "")), UNAUTHORIZED);
            _mustFail(a, account, abi.encodeCall(INexus.upgradeToAndCall, (impl2, "")), UNAUTHORIZED);
            _mustFail(a, account, abi.encodeCall(INexus.initializeAccount, (abi.encode(address(ecdsaValidator), bytes("")))), NOT_INITIALIZABLE);
            _mustFail(a, account, abi.encodeCall(INexus.setRegistry, (a, new address[](0), 0)), UNAUTHORIZED);
            _mustFail(a, account, abi.encodeWithSignature("executeUserOp((address,uint256,bytes,bytes,bytes32,uint256,bytes32,bytes,bytes),bytes32)", op, bytes32(0)), UNAUTHORIZED);
            _mustFail(a, account, abi.encodeWithSignature("validateUserOp((address,uint256,bytes,bytes,bytes32,uint256,bytes32,bytes,bytes),bytes32,uint256)", op, bytes32(0), uint256(0)), UNAUTHORIZED);
            _mustFail(a, account, abi.encodePacked(EXECUTE_COMPOSABLE, uint256(0x20), uint256(0)), UNAUTHORIZED);
            // The emergency hook uninstall takes a signature of one of the validators: an ECDSA one is refused by ours.
            _mustFail(
                a,
                account,
                abi.encodeWithSelector(bytes4(0x5bfeadbb), EmergencyUninstall(a, 4, "", 1), abi.encodePacked(address(0), _ecdsa(keccak256("hook")))),
                EMERGENCY_SIG
            );
            // Nexus has no owner, admin or upgrade entry other than the ones above: these selectors reach the fallback, where no handler is installed.
            _mustFail(a, account, abi.encodeWithSignature("transferOwnership(address)", a), MISSING_FALLBACK);
            _mustFail(a, account, abi.encodeWithSignature("upgradeTo(address)", impl2), MISSING_FALLBACK);
            _mustFail(a, account, abi.encodeWithSignature("changeAdmin(address)", a), MISSING_FALLBACK);
            _mustFail(a, account, abi.encodeWithSelector(bytes4(0x12345678), a), MISSING_FALLBACK);
        }
        // Their calls to our validator and executor change nothing of the account's: state there is the caller's.
        bytes4 notInstalledValidator = bytes4(keccak256("NotInstalled()"));
        for (uint256 i; i < attackers.length; ++i) {
            _mustFail(attackers[i], address(validator), abi.encodeCall(validator.replaceKey, (fakeKey("evil"))), notInstalledValidator);
            _mustFail(attackers[i], address(executor), abi.encodeCall(executor.cancelRecovery, ()), bytes4(keccak256("NoRequest()")));
            _mustFail(attackers[i], address(executor), abi.encodeCall(executor.finishRecovery, (account)), bytes4(keccak256("NoRequest()")));
            _mustFail(attackers[i], address(executor), abi.encodeCall(executor.startRecovery, (account, fakeKey("evil"), fakeSignature("evil"))), notInstalledValidator);
            _mustFail(attackers[i], address(executor), abi.encodeCall(executor.setColdKey, (fakeKey("evil"), 1)), notInstalledValidator);
        }
        assertTrue(_same(before_, _authority(account)), "the authority set did not change");
        assertEq(account.balance, 10 ether);
    }

    /// The selectors above are the right ones: the same calls from the callers that are allowed go through (or fail only for their own content).
    function test_controls_theClosedPathsAreOpenToTheEntryPointAndTheAccountItself() public {
        // onlyEntryPoint
        vm.prank(address(ep));
        INexus(account).execute(MODE_SINGLE, abi.encodePacked(target, uint256(1 ether), ""));
        assertEq(target.balance, 1 ether);
        // onlyEntryPointOrSelf: installModule from the account itself
        vm.prank(account);
        INexus(account).installModule(MODULE_EXECUTOR, address(executor), abi.encode(fakeKey("cold"), uint48(0)));
        assertEq(_authority(account).executors, 1);
        vm.prank(account);
        INexus(account).uninstallModule(MODULE_EXECUTOR, address(executor), abi.encode(address(1), bytes("")));
        vm.prank(account);
        INexus(account).upgradeToAndCall(impl2, "");
        assertEq(_authority(account).implementation, impl2);
        // onlyExecutorModule: an installed executor
        vm.prank(address(ep));
        INexus(account).execute(MODE_SINGLE, abi.encodePacked(account, uint256(0), abi.encodeCall(INexus.installModule, (MODULE_EXECUTOR, address(executor), abi.encode(fakeKey("cold"), uint48(0))))));
        vm.prank(address(executor));
        INexus(account).executeFromExecutor(MODE_SINGLE, abi.encodePacked(target, uint256(0), ""));
        // the fallback selectors reach the fallback
        (bool ok, bytes memory ret) = account.call(abi.encodeWithSignature("transferOwnership(address)", rome));
        assertFalse(ok);
        assertEq(bytes4(ret), MISSING_FALLBACK);
    }

    function _ecdsa(bytes32 h) internal view returns (bytes memory) {
        (uint8 v, bytes32 r, bytes32 s) = vm.sign(formerKey.privateKey, h);
        return abi.encodePacked(r, s, v);
    }

    function _nonceFor(uint8 mode, address v) internal view returns (uint256) {
        return ep.getNonce(account, (uint192(mode) << 160) | uint192(uint160(v)));
    }

    /// An operation the former ECDSA key signs (and, alternatively, one with a 3,309-byte signature that 0x13 does not accept), under a nonce that selects `mode` and `v`.
    function _tryOperation(address attacker, uint256 nonce, bytes memory callData, bool ecdsaSigned) internal {
        PackedUserOperation memory op = _op(account, 0, callData);
        op.nonce = nonce;
        op.signature = ecdsaSigned ? _ecdsa(ep.getUserOpHash(op)) : fakeSignature("never accepted");
        PackedUserOperation[] memory ops = new PackedUserOperation[](1);
        ops[0] = op;
        vm.prank(attacker, attacker);
        try ep.handleOps(ops, payable(attacker)) {
            revert("an operation that should be refused went through");
        } catch {}
    }

    function test_operationsSignedWithECDSAFailUnderEveryValidationModeAndNonceKey() public {
        Authority memory before_ = _authority(account);
        bytes memory steal = _call(rome, 5 ether, "");
        address[6] memory validators = [address(0), address(validator), address(ecdsaValidator), formerKey.addr, address(factory), rome];
        address[4] memory attackers = _attackers();
        for (uint8 mode; mode < 4; ++mode) {
            // 0x00 validate, 0x01 module enable, 0x02 PREP, and 0x03 which Nexus does not define
            for (uint256 i; i < validators.length; ++i) {
                uint256 nonce = _nonceFor(mode, validators[i]);
                _tryOperation(attackers[i % attackers.length], nonce, steal, true);
                _tryOperation(attackers[i % attackers.length], nonce, steal, false);
            }
        }
        // An operation to make the account install the ECDSA validator, to put an executor in front, or to upgrade: refused all the same.
        bytes[3] memory changes = [
            _call(account, 0, abi.encodeCall(INexus.installModule, (MODULE_VALIDATOR, address(ecdsaValidator), ""))),
            _call(account, 0, abi.encodeCall(INexus.installModule, (MODULE_EXECUTOR, rome, ""))),
            _call(account, 0, abi.encodeCall(INexus.upgradeToAndCall, (impl2, "")))
        ];
        for (uint256 i; i < changes.length; ++i) {
            _tryOperation(user, _nonceFor(0, address(0)), changes[i], true);
        }
        assertTrue(_same(before_, _authority(account)));
        assertEq(rome.balance, 0);
    }

    function test_anECDSASignedOperationFailsAtTheSignatureCheck() public {
        PackedUserOperation memory op = _op(account, 0, _call(rome, 5 ether, ""));
        op.signature = _ecdsa(ep.getUserOpHash(op));
        PackedUserOperation[] memory ops = new PackedUserOperation[](1);
        ops[0] = op;
        vm.expectRevert(abi.encodeWithSignature("FailedOp(uint256,string)", 0, "AA24 signature error"));
        vm.prank(user, user);
        ep.handleOps(ops, payable(user));
    }

    function test_erc1271WithAnECDSASignatureIsInvalidForEveryValidatorSelection() public view {
        bytes32 hash = keccak256("a permit");
        // Our validator by default (address 0): an ECDSA-sized signature is no ML-DSA signature.
        assertEq(INexus(account).isValidSignature(hash, abi.encodePacked(address(0), _ecdsa(hash))), bytes4(0xffffffff));
        // The ECDSA signature over what ERC-7739 would sign, as well.
        (, bytes32 digest) = validator.erc7739Digest(account, hash, new bytes(3309));
        assertEq(INexus(account).isValidSignature(hash, abi.encodePacked(address(0), _ecdsa(digest))), bytes4(0xffffffff));
        // A validator that is not installed: Nexus refuses the selection.
        address[3] memory others = [address(ecdsaValidator), address(validator), formerKey.addr];
        for (uint256 i; i < others.length; ++i) {
            (bool ok, bytes memory ret) = account.staticcall(abi.encodeCall(INexus.isValidSignature, (hash, abi.encodePacked(others[i], _ecdsa(hash)))));
            assertTrue(!ok || bytes4(ret) != bytes4(0x1626ba7e));
        }
        // The former key's signature in the ERC-7739 typed forms, too.
        bytes32 app = keccak256("app");
        bytes32 contents = keccak256("contents");
        bytes32 h2 = keccak256(abi.encodePacked(hex"1901", app, contents));
        bytes memory desc = bytes("Order(address maker,uint256 amount)");
        bytes memory data = abi.encodePacked(_ecdsa(h2), new bytes(3309 - 65), app, contents, desc, uint16(desc.length));
        assertEq(INexus(account).isValidSignature(h2, abi.encodePacked(address(0), data)), bytes4(0xffffffff));
    }

    function test_initializeAccountIsClosedAfterTheDeployingTransaction() public {
        address[4] memory attackers = _attackers();
        for (uint256 i; i < attackers.length; ++i) {
            vm.prank(attackers[i]);
            vm.expectRevert();
            INexus(account).initializeAccount(abi.encode(address(ecdsaValidator), bytes("")));
        }
    }

    function test_theDeployingEOAIsPartOfTheAddress() public {
        // Nexus's init flag stays set for the rest of the deploying transaction, so only the EOA that onboards may be able to deploy its address:
        // nobody else gets that address, with this key or another.
        bytes memory key = fakeKey("bound");
        address mine = factory.computeAddress(user, key);
        assertTrue(factory.computeAddress(rome, key) != mine);
        assertTrue(factory.computeAddress(address(this), key) != mine);
        assertTrue(factory.computeAddress(user, fakeKey("another key")) != mine);
        vm.prank(user);
        assertEq(factory.createAccount(key), mine);
        vm.prank(rome);
        address romes = factory.createAccount(key);
        assertTrue(romes != mine);
        // A contract that onboards can re-initialise ITS OWN account in the same transaction (Nexus's flag): it gets nothing of anyone else's.
        SameTransaction st = new SameTransaction();
        address viaContract = factory.computeAddress(address(st), key);
        assertTrue(viaContract != mine && viaContract != romes);
        bytes memory initData = abi.encode(address(ecdsaValidator), bytes(""));
        vm.expectRevert(); // the bootstrap is not a bootstrap: the call fails, and the whole transaction with it
        st.run(factory, key, initData);
    }

    // ---- the same paths with a valid ML-DSA signature pass where they should ----

    function test_withTheHotKeyTheAccountMovesFundsAndChangesItself() public {
        // funds
        _run(account, hotKey, _call(target, 1 ether, ""), "pay");
        assertEq(target.balance, 1 ether);
        // modules: an executor (installed), then removed
        _run(account, hotKey, _call(account, 0, abi.encodeCall(INexus.installModule, (MODULE_EXECUTOR, address(executor), abi.encode(fakeKey("cold"), uint48(0))))), "install");
        assertEq(_authority(account).executors, 1);
        _run(account, hotKey, _call(account, 0, abi.encodeCall(INexus.uninstallModule, (MODULE_EXECUTOR, address(executor), abi.encode(address(1), bytes(""))))), "uninstall");
        assertEq(_authority(account).executors, 0);
        // upgrade: only through the account itself
        _run(account, hotKey, _call(account, 0, abi.encodeCall(INexus.upgradeToAndCall, (impl2, ""))), "upgrade");
        assertEq(_authority(account).implementation, impl2);
        // key replacement
        bytes memory k2 = fakeKey("k2");
        _run(account, hotKey, _call(address(validator), 0, abi.encodeCall(validator.replaceKey, (k2))), "replace");
        assertEq(_authority(account).keyHash, keccak256(k2));
        _run(account, k2, _call(target, 1 ether, ""), "pay with k2");
        assertEq(target.balance, 2 ether);
    }

    function test_afterAnUpgradeToAnotherImplementationOnlyTheAccountCanUpgradeAgain() public {
        _run(account, hotKey, _call(account, 0, abi.encodeCall(INexus.upgradeToAndCall, (impl2, ""))), "upgrade");
        address[4] memory attackers = _attackers();
        for (uint256 i; i < attackers.length; ++i) {
            _mustFail(attackers[i], account, abi.encodeCall(INexus.upgradeToAndCall, (impl, "")), UNAUTHORIZED);
        }
    }
}
