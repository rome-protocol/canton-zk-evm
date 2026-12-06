// SPDX-License-Identifier: Apache-2.0
pragma solidity ^0.8.28;

import {MldsaDouble} from "./MldsaDouble.sol";
import {PqValidator} from "../src/PqValidator.sol";
import {PqRecoveryExecutor} from "../src/PqRecoveryExecutor.sol";
import {PqAccountFactory} from "../src/PqAccountFactory.sol";
import {PackedUserOperation} from "../src/Interfaces.sol";

/// The EntryPoint's calls the tests use (EntryPoint v0.9.0).
interface IEntryPoint {
    function handleOps(PackedUserOperation[] calldata ops, address payable beneficiary) external;
    function getUserOpHash(PackedUserOperation calldata userOp) external view returns (bytes32);
    function getNonce(address sender, uint192 key) external view returns (uint256);
    function depositTo(address account) external payable;
    function balanceOf(address account) external view returns (uint256);
    function senderCreator() external view returns (address);
}

/// The calls of Nexus v1.2.0 the tests use.
interface INexus {
    function execute(bytes32 mode, bytes calldata executionCalldata) external payable;
    function executeFromExecutor(bytes32 mode, bytes calldata executionCalldata) external payable returns (bytes[] memory);
    function installModule(uint256 moduleTypeId, address module, bytes calldata initData) external payable;
    function uninstallModule(uint256 moduleTypeId, address module, bytes calldata deInitData) external payable;
    function isValidSignature(bytes32 hash, bytes calldata signature) external view returns (bytes4);
    function initializeAccount(bytes calldata initData) external payable;
    function upgradeToAndCall(address newImplementation, bytes calldata data) external payable;
    function isModuleInstalled(uint256 moduleTypeId, address module, bytes calldata additionalContext) external view returns (bool);
    function getImplementation() external view returns (address);
    function getActiveHook() external view returns (address);
    function getValidatorsPaginated(address cursor, uint256 size) external view returns (address[] memory, address);
    function getExecutorsPaginated(address cursor, uint256 size) external view returns (address[] memory, address);
    function getFallbackHandlerBySelector(bytes4 selector) external view returns (bytes1, address);
    function isInitialized() external view returns (bool);
    function setRegistry(address registry, address[] calldata attesters, uint8 threshold) external payable;
    function eip712Domain()
        external
        view
        returns (bytes1 fields, string memory name, string memory version, uint256 chainId, address verifyingContract, bytes32 salt, uint256[] memory extensions);
}

/// The whole stack on one chain: EntryPoint v0.9.0, Nexus v1.2.0 (implementation and bootstrap) with our validator as default validator, the factory and the
/// recovery executor, and the ML-DSA double at 0x13.
abstract contract PqBase is MldsaDouble {
    IEntryPoint internal ep;
    PqValidator internal validator;
    PqRecoveryExecutor internal executor;
    PqAccountFactory internal factory;
    address internal impl;
    address internal bootstrap;

    address internal user = makeAddr("user (the EOA that onboards)");
    address internal bundler = makeAddr("bundler");
    address payable internal beneficiary = payable(makeAddr("beneficiary"));
    address internal target = makeAddr("a recipient");

    bytes32 internal constant MODE_SINGLE = bytes32(0);
    uint256 internal constant MODULE_VALIDATOR = 1;
    uint256 internal constant MODULE_EXECUTOR = 2;

    function setUp() public virtual {
        installFileVectors();
        ep = IEntryPoint(deployCode("out/EntryPoint.sol/EntryPoint.json"));
        validator = new PqValidator();
        // The implementation and the bootstrap each install a key nobody holds in the validator when they are deployed (Nexus blocks its own implementation that way).
        bytes memory dead = fakeBytes("Rome PQ: a key nobody holds", 1952);
        impl = deployCode("out/Nexus.sol/Nexus.json", abi.encode(address(ep), address(validator), dead));
        bootstrap = deployCode("out/NexusBootstrap.sol/NexusBootstrap.json", abi.encode(address(validator), dead));
        factory = new PqAccountFactory(impl, bootstrap, address(validator));
        executor = new PqRecoveryExecutor(address(validator));
    }

    // ---- accounts and operations ----

    function _onboard(string memory label) internal returns (address account, bytes memory key) {
        key = fakeKey(label);
        vm.prank(user);
        account = factory.createAccount(key);
        vm.deal(address(this), 100 ether);
        ep.depositTo{value: 1 ether}(account);
    }

    function _op(address account, uint256 nonceKey, bytes memory callData) internal view returns (PackedUserOperation memory op) {
        op.sender = account;
        op.nonce = ep.getNonce(account, uint192(nonceKey));
        op.callData = callData;
        op.accountGasLimits = bytes32(abi.encodePacked(uint128(2_000_000), uint128(1_000_000)));
        op.preVerificationGas = 100_000;
        op.gasFees = bytes32(abi.encodePacked(uint128(1 gwei), uint128(1 gwei)));
    }

    function _call(address to, uint256 value, bytes memory data) internal pure returns (bytes memory) {
        return abi.encodeCall(INexus.execute, (MODE_SINGLE, abi.encodePacked(to, value, data)));
    }

    /// Signs the operation with the account's key: the double is told that this exact key, signature and operation hash pass.
    function _sign(PackedUserOperation memory op, bytes memory key, string memory label) internal returns (bytes memory sig) {
        sig = fakeSignature(label);
        accept(key, sig, abi.encodePacked(ep.getUserOpHash(op)));
        op.signature = sig;
    }

    /// The gas of the last `handleOps`.
    uint256 internal lastHandleOpsGas;

    function _send(PackedUserOperation memory op) internal {
        PackedUserOperation[] memory ops = new PackedUserOperation[](1);
        ops[0] = op;
        vm.prank(bundler, bundler);
        uint256 g = gasleft();
        ep.handleOps(ops, beneficiary);
        lastHandleOpsGas = g - gasleft();
    }

    /// The operation goes through the EntryPoint, signed with `key`.
    function _run(address account, bytes memory key, bytes memory callData, string memory label) internal {
        PackedUserOperation memory op = _op(account, 0, callData);
        _sign(op, key, label);
        _send(op);
    }
}
