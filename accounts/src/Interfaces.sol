// SPDX-License-Identifier: Apache-2.0
pragma solidity 0.8.28;

// The parts of ERC-4337, ERC-7579, ERC-5267 and Nexus that our contracts use, declared here so no outside file is imported (accounts/check-licence.sh).

/// ERC-4337 v0.7 to v0.9 packed operation.
struct PackedUserOperation {
    address sender;
    uint256 nonce;
    bytes initCode;
    bytes callData;
    bytes32 accountGasLimits;
    uint256 preVerificationGas;
    bytes32 gasFees;
    bytes paymasterAndData;
    bytes signature;
}

/// ERC-7579 module.
interface IModule {
    function onInstall(bytes calldata data) external;
    function onUninstall(bytes calldata data) external;
    function isModuleType(uint256 moduleTypeId) external view returns (bool);
    function isInitialized(address smartAccount) external view returns (bool);
}

/// ERC-7579 validator.
interface IValidator is IModule {
    function validateUserOp(PackedUserOperation calldata userOp, bytes32 userOpHash) external returns (uint256);
    function isValidSignatureWithSender(address sender, bytes32 hash, bytes calldata data) external view returns (bytes4);
}

/// The account's call that an executor uses (ERC-7579).
interface IAccountExecutor {
    function executeFromExecutor(bytes32 mode, bytes calldata executionCalldata) external payable returns (bytes[] memory returnData);
}

/// ERC-5267.
interface IERC5267 {
    function eip712Domain()
        external
        view
        returns (bytes1 fields, string memory name, string memory version, uint256 chainId, address verifyingContract, bytes32 salt, uint256[] memory extensions);
}

/// The key replacement of our validator.
interface IKeyHolder {
    function replaceKey(bytes calldata newPublicKey) external;
    function replaceKeyFromPointer(address pointer, bytes32 newKeyHash) external;
}

/// What the factory calls on Nexus v1.2.0 and on its NexusBootstrap.
interface INexusInit {
    function initializeAccount(bytes calldata initData) external payable;
    function isInitialized() external view returns (bool);
}

interface INexusBootstrap {
    function initNexusWithDefaultValidator(bytes calldata data) external payable;
}
