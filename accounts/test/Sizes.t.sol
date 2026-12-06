// SPDX-License-Identifier: Apache-2.0
pragma solidity ^0.8.28;

import {PqBase} from "./PqBase.sol";
import {INexusBootstrap, INexusInit} from "../src/Interfaces.sol";

/// Every contract the deploy places must fit EIP-170 (24,576 bytes of runtime code) and EIP-3860 (49,152 bytes of init code): Ostia runs Osaka, which enforces both.
/// The test EVM here does not enforce them, so this test measures them: the compiled artifacts, and what the setUp and an onboarding actually placed.
contract SizesTest is PqBase {
    uint256 internal constant MAX_RUNTIME = 24_576;
    uint256 internal constant MAX_INIT = 49_152;

    function _fits(string memory name, bytes memory creation, bytes memory args, bytes memory runtime) private view {
        assertLe(runtime.length, MAX_RUNTIME, string.concat(name, " runtime code over 24,576 bytes"));
        assertLe(creation.length + args.length, MAX_INIT, string.concat(name, " init code over 49,152 bytes"));
        assertGt(runtime.length, 0, string.concat(name, " has no code"));
    }

    function test_everyContractTheDeployPlacesFitsTheLimits() public {
        bytes memory dead = fakeBytes("Rome PQ: a key nobody holds", 1952);
        bytes memory key = fakeKey("sizes");
        vm.prank(user);
        address account = factory.createAccount(key);
        bytes memory initCall = abi.encodeCall(
            INexusInit.initializeAccount, (abi.encode(bootstrap, abi.encodeCall(INexusBootstrap.initNexusWithDefaultValidator, (key))))
        );

        _fits("EntryPoint", vm.getCode("out/EntryPoint.sol/EntryPoint.json"), "", address(ep).code);
        _fits("Nexus", vm.getCode("out/Nexus.sol/Nexus.json"), abi.encode(address(ep), address(validator), dead), impl.code);
        _fits("NexusBootstrap", vm.getCode("out/NexusBootstrap.sol/NexusBootstrap.json"), abi.encode(address(validator), dead), bootstrap.code);
        _fits("PqAccountProxy", vm.getCode("out/PqAccountProxy.sol/PqAccountProxy.json"), abi.encode(impl, initCall), account.code);
        _fits("PqValidator", vm.getCode("out/PqValidator.sol/PqValidator.json"), "", address(validator).code);
        _fits("PqRecoveryExecutor", vm.getCode("out/PqRecoveryExecutor.sol/PqRecoveryExecutor.json"), abi.encode(address(validator)), address(executor).code);
        _fits(
            "PqAccountFactory",
            vm.getCode("out/PqAccountFactory.sol/PqAccountFactory.json"),
            abi.encode(impl, bootstrap, address(validator)),
            address(factory).code
        );

        // The artifact's runtime code is the code that was placed (nothing was shortened or padded on the way).
        assertEq(vm.getDeployedCode("out/Nexus.sol/Nexus.json").length, impl.code.length, "Nexus artifact and placed code differ in size");
        assertEq(vm.getDeployedCode("out/EntryPoint.sol/EntryPoint.json").length, address(ep).code.length, "EntryPoint artifact and placed code differ in size");
    }
}
