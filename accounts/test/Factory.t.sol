// SPDX-License-Identifier: Apache-2.0
pragma solidity ^0.8.28;

import {Vm} from "forge-std/Vm.sol";
import {PqBase, INexus} from "./PqBase.sol";
import {NexusProxy} from "nexus/utils/NexusProxy.sol";
import {PackedUserOperation, IKeyHolder, INexusInit} from "../src/Interfaces.sol";
import {PqAccountFactory} from "../src/PqAccountFactory.sol";
import {PqValidator} from "../src/PqValidator.sol";

contract FactoryTest is PqBase {
    function test_createAccount_addressBoundToTheEOAAndTheKey() public {
        bytes memory key = fakeKey("f");
        address predicted = factory.computeAddress(user, key);
        assertEq(predicted.code.length, 0);
        vm.recordLogs();
        vm.prank(user);
        address account = factory.createAccount(key);
        assertEq(account, predicted);
        assertGt(account.code.length, 0);
        assertTrue(INexus(account).isInitialized());
        assertEq(INexus(account).getImplementation(), impl);
        assertTrue(validator.isInitialized(account));
        (, bytes32 h) = validator.keyOf(account);
        assertEq(h, keccak256(key));
        // The account is a NexusProxy over the one implementation, and the factory keeps nothing of it.
        assertEq(address(factory).balance, 0);
    }

    function test_createTwiceIsRefused() public {
        bytes memory key = fakeKey("twice");
        vm.prank(user);
        address account = factory.createAccount(key);
        vm.prank(user);
        vm.expectRevert(abi.encodeWithSelector(PqAccountFactory.AlreadyDeployed.selector, account));
        factory.createAccount(key);
    }

    function test_theAddressDependsOnTheCallerAndTheKey() public {
        bytes memory key = fakeKey("k1");
        address a = factory.computeAddress(user, key);
        assertTrue(a != factory.computeAddress(makeAddr("other"), key));
        assertTrue(a != factory.computeAddress(user, fakeKey("k2")));
        assertEq(a, factory.computeAddress(user, key), "stable");
    }

    function test_aBadKeyDeploysNothing() public {
        address predicted = factory.computeAddress(user, new bytes(1951));
        vm.prank(user);
        vm.expectRevert();
        factory.createAccount(new bytes(1951));
        assertEq(predicted.code.length, 0);
        vm.prank(user);
        vm.expectRevert();
        factory.createAccount("");
    }

    function test_wiring_theImplementationAndTheBootstrapMustHaveBeenBuiltWithOurValidator() public {
        PqValidator other = new PqValidator();
        // An implementation built with another validator: ours has no key for it.
        bytes memory dead = fakeBytes("Rome PQ: a key nobody holds", 1952);
        address foreign = deployCode("out/Nexus.sol/Nexus.json", abi.encode(address(ep), address(other), dead));
        vm.expectRevert(PqAccountFactory.WrongWiring.selector);
        new PqAccountFactory(foreign, bootstrap, address(validator));
        address foreignBootstrap = deployCode("out/NexusBootstrap.sol/NexusBootstrap.json", abi.encode(address(other), dead));
        vm.expectRevert(PqAccountFactory.WrongWiring.selector);
        new PqAccountFactory(impl, foreignBootstrap, address(validator));
        vm.expectRevert(PqAccountFactory.WrongWiring.selector);
        new PqAccountFactory(makeAddr("no code"), bootstrap, address(validator));
        vm.expectRevert(PqAccountFactory.WrongWiring.selector);
        new PqAccountFactory(impl, makeAddr("no code"), address(validator));
        new PqAccountFactory(impl, bootstrap, address(validator));
    }

    function test_nexusImplementationIsNotAUsableAccount() public {
        // Nexus blocks its own implementation: it holds a key nobody has, so nobody's signature can move anything it holds.
        assertTrue(validator.isInitialized(impl));
        assertTrue(validator.isInitialized(bootstrap));
        vm.expectRevert();
        INexus(impl).initializeAccount(abi.encode(bootstrap, bytes("")));
    }

    function test_gasOfOnboardingAndOfAnOperation() public {
        bytes memory key = fakeKey("gas");
        vm.prank(user);
        uint256 g0 = gasleft();
        address account = factory.createAccount(key);
        uint256 onboarding = g0 - gasleft();
        vm.deal(address(this), 10 ether);
        ep.depositTo{value: 1 ether}(account);
        vm.deal(account, 1 ether);
        // One operation: a transfer, with the double standing in for 0x13 (its 65,762 gas for a 32-byte message are not in the number).
        bytes memory callData = _call(target, 1 wei, "");
        (address a2, bytes memory k2) = _onboard("gas2");
        vm.deal(a2, 1 ether);
        _run(a2, k2, callData, "op gas");
        uint256 op = lastHandleOpsGas;
        emit log_named_uint("createAccount gas (the key is written as code, about 400k of it)", onboarding);
        emit log_named_uint("one operation through the EntryPoint, with the double at 0x13 (its own few thousand gas in, the 65,762 of the real check not)", op);
        assertLt(onboarding, 1_000_000);
        assertLt(op, 400_000);
    }

    // ---- the account is created and initialised in one call; nobody can initialise it again in the same transaction or bundle ----

    function _initCode(bytes memory key) internal view returns (bytes memory) {
        return abi.encodePacked(address(factory), abi.encodeCall(PqAccountFactory.createAccount, (key)));
    }

    /// In the init-code flow the factory's caller is the EntryPoint's sender creator.
    function _initCodeAddress(bytes memory key) internal view returns (address) {
        return factory.computeAddress(ep.senderCreator(), key);
    }

    function _initCodeOp(bytes memory key, bytes memory callData, string memory label) internal returns (PackedUserOperation memory op, address account) {
        account = _initCodeAddress(key);
        op = _op(account, 0, callData);
        op.initCode = _initCode(key);
        _sign(op, key, label);
    }

    function _attackerOp(address victim, address evilBootstrap) internal returns (PackedUserOperation memory op) {
        (address mine, bytes memory myKey) = _onboard("attacker");
        bytes memory evilCall = abi.encodeCall(EvilBootstrap.takeOver, (address(validator), fakeKey("attacker's key")));
        bytes memory reinit = abi.encodeCall(INexusInit.initializeAccount, (abi.encode(evilBootstrap, evilCall)));
        op = _op(mine, 0, _call(victim, 0, reinit));
        _sign(op, myKey, "attacker op");
    }

    function test_control_aNexusProxyLeavesTheFlagSetForTheRestOfTheTransaction() public {
        // The attack is real against Nexus's own proxy: created by a third party, the account is taken over by a later call in the same transaction.
        bytes memory key = fakeKey("control");
        EvilBootstrap evil = new EvilBootstrap();
        bytes memory initCall = abi.encodeCall(
            INexusInit.initializeAccount, (abi.encode(bootstrap, abi.encodeCall(INexusBootstrapLike.initNexusWithDefaultValidator, (key))))
        );
        address account = address(new NexusProxy(impl, initCall));
        INexus(account).initializeAccount(abi.encode(address(evil), abi.encodeCall(EvilBootstrap.takeOver, (address(validator), fakeKey("attacker's key")))));
        (, bytes32 h) = validator.keyOf(account);
        assertEq(h, keccak256(fakeKey("attacker's key")), "the control account was taken over");
    }

    function test_initCodeFlow_aSecondOperationInTheBundleCannotInitialiseTheNewAccount() public {
        bytes memory key = fakeKey("victim");
        EvilBootstrap evil = new EvilBootstrap();
        (PackedUserOperation memory victimOp, address victim) = _initCodeOp(key, _call(target, 1 wei, ""), "victim op");
        vm.deal(address(this), 100 ether);
        ep.depositTo{value: 1 ether}(victim);
        vm.deal(victim, 1 ether);
        PackedUserOperation memory attack = _attackerOp(victim, address(evil));

        PackedUserOperation[] memory ops = new PackedUserOperation[](2);
        ops[0] = victimOp;
        ops[1] = attack;
        vm.recordLogs();
        vm.prank(bundler, bundler);
        ep.handleOps(ops, beneficiary);

        // The account was created by op 0 and is the victim's: the attacker's call reverted (UserOperationRevertReason of op 1) and the key is the victim's.
        assertGt(victim.code.length, 0);
        (, bytes32 h) = validator.keyOf(victim);
        assertEq(h, keccak256(key), "the key is still the victim's");
        assertEq(target.balance, 1 wei, "the victim's own operation ran");
        assertTrue(_sawRevertReason(attack.sender), "the attacker's operation reverted");
    }

    function _sawRevertReason(address sender) internal returns (bool) {
        Vm.Log[] memory logs = vm.getRecordedLogs();
        bytes32 topic = keccak256("UserOperationRevertReason(bytes32,address,uint256,bytes)");
        for (uint256 i; i < logs.length; i++) {
            if (logs[i].topics[0] == topic && address(uint160(uint256(logs[i].topics[2]))) == sender) return true;
        }
        return false;
    }

    function test_initCodeFlow_theNormalOperationWorks() public {
        bytes memory key = fakeKey("normal init code");
        (PackedUserOperation memory op, address account) = _initCodeOp(key, _call(target, 7 wei, ""), "init op");
        vm.deal(address(this), 100 ether);
        ep.depositTo{value: 1 ether}(account);
        vm.deal(account, 1 ether);
        _send(op);
        assertEq(target.balance, 7 wei);
        assertTrue(INexus(account).isInitialized());
        (, bytes32 h) = validator.keyOf(account);
        assertEq(h, keccak256(key));
        // A second operation of the same account, now without init code, runs as any other.
        _run(account, key, _call(target, 1 wei, ""), "second op");
        assertEq(target.balance, 8 wei);
    }

    function test_nobodyCanInitialiseAnAccountAfterItsCreation() public {
        bytes memory key = fakeKey("after");
        vm.prank(user);
        address account = factory.createAccount(key);
        EvilBootstrap evil = new EvilBootstrap();
        bytes memory reinit = abi.encode(address(evil), abi.encodeCall(EvilBootstrap.takeOver, (address(validator), fakeKey("attacker's key"))));
        // Not in the creating transaction (the flag is cleared), and not in another one.
        vm.expectRevert();
        INexus(account).initializeAccount(reinit);
        vm.prank(user);
        vm.expectRevert();
        INexus(account).initializeAccount(reinit);
        (, bytes32 h) = validator.keyOf(account);
        assertEq(h, keccak256(key));
    }

    function test_plainOnboardingInTheSameTransactionAsALaterCallIsSafe() public {
        // An EOA's onboarding followed, in the same transaction, by a third party's call (a batching contract): the flag is not left set.
        bytes memory key = fakeKey("same tx");
        vm.prank(user);
        address account = factory.createAccount(key);
        EvilBootstrap evil = new EvilBootstrap();
        vm.prank(address(evil));
        vm.expectRevert();
        INexus(account).initializeAccount(abi.encode(address(evil), abi.encodeCall(EvilBootstrap.takeOver, (address(validator), fakeKey("attacker's key")))));
    }
}

interface INexusBootstrapLike {
    function initNexusWithDefaultValidator(bytes calldata data) external payable;
}

/// What an attacker's bootstrap does when Nexus delegatecalls it: it runs as the account and replaces the key.
contract EvilBootstrap {
    function takeOver(address validatorAddress, bytes calldata newKey) external {
        IKeyHolder(validatorAddress).replaceKey(newKey);
    }
}
