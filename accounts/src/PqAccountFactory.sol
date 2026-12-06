// SPDX-License-Identifier: Apache-2.0
pragma solidity 0.8.28;

import {PqAccountProxy} from "./PqAccountProxy.sol";
import {IModule, INexusInit, INexusBootstrap} from "./Interfaces.sol";
import {MlDsa65} from "./MlDsa65.sol";

/// Onboarding: one plain transaction from the user's EOA deploys a Nexus v1.2.0 account whose only signer is the ML-DSA-65 key it is given.
/// The account is a PqAccountProxy (Nexus's NexusProxy, which clears Nexus's transient init flag at the end of its constructor) over the one implementation this
/// factory is built with. It is created and initialised in that one constructor, through Nexus's own NexusBootstrap, which installs the key in the validator
/// (the implementation's default validator); no call can reach `initializeAccount` afterwards, not even in the same transaction or ERC-4337 bundle.
/// The factory keeps no right over an account afterwards.
/// The address is CREATE2 from this factory, the caller (the EOA, or the EntryPoint's sender creator in the init-code flow) and the key's hash (the key itself is
/// part of the init code), so nobody can deploy that address with another key: whoever deploys it, the account has the key the address was computed from.
contract PqAccountFactory {
    address public immutable IMPLEMENTATION;
    address public immutable BOOTSTRAP;
    address public immutable VALIDATOR;

    event AccountCreated(address indexed account, address indexed owner, bytes32 keyHash);

    error AlreadyDeployed(address account);
    error WrongWiring();

    /// The constructor refuses to deploy where 0x13 does not answer the known vectors, and unless the implementation and the bootstrap were both built with
    /// `validator` as their default validator (each of them installed a key in it when it was deployed, the way Nexus blocks its own implementation from use).
    constructor(address implementation, address bootstrap, address validator) {
        MlDsa65.knownAnswerCheck();
        if (
            implementation.code.length == 0 || bootstrap.code.length == 0 || !IModule(validator).isInitialized(implementation)
                || !IModule(validator).isInitialized(bootstrap) || !INexusInit(implementation).isInitialized()
        ) revert WrongWiring();
        IMPLEMENTATION = implementation;
        BOOTSTRAP = bootstrap;
        VALIDATOR = validator;
    }

    function createAccount(bytes calldata publicKey) external returns (address account) {
        bytes32 keyHash = keccak256(publicKey);
        bytes32 salt = _salt(msg.sender, keyHash);
        bytes memory initCall = _initCall(publicKey);
        account = _predict(salt, initCall);
        if (account.code.length != 0) revert AlreadyDeployed(account);
        // The key is checked for its length when the validator writes it, inside the proxy's constructor.
        address deployed = address(new PqAccountProxy{salt: salt}(IMPLEMENTATION, initCall));
        assert(deployed == account);
        emit AccountCreated(account, msg.sender, keyHash);
    }

    /// The address that `owner`'s `createAccount(publicKey)` gives.
    function computeAddress(address owner, bytes calldata publicKey) external view returns (address) {
        return _predict(_salt(owner, keccak256(publicKey)), _initCall(publicKey));
    }

    function _salt(address owner, bytes32 keyHash) private pure returns (bytes32) {
        return keccak256(abi.encode(owner, keyHash));
    }

    /// The proxy's second constructor argument: initializeAccount(abi.encode(bootstrap, initNexusWithDefaultValidator(publicKey))).
    function _initCall(bytes calldata publicKey) private view returns (bytes memory) {
        bytes memory bootstrapCall = abi.encodeCall(INexusBootstrap.initNexusWithDefaultValidator, (publicKey));
        return abi.encodeCall(INexusInit.initializeAccount, (abi.encode(BOOTSTRAP, bootstrapCall)));
    }

    function _predict(bytes32 salt, bytes memory initCall) private view returns (address) {
        bytes32 initCodeHash = keccak256(abi.encodePacked(type(PqAccountProxy).creationCode, abi.encode(IMPLEMENTATION, initCall)));
        return address(uint160(uint256(keccak256(abi.encodePacked(bytes1(0xff), address(this), salt, initCodeHash)))));
    }
}
