// SPDX-License-Identifier: Apache-2.0
pragma solidity ^0.8.28;

import {PqBase, INexus} from "./PqBase.sol";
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
}
