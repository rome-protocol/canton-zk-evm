// SPDX-License-Identifier: Apache-2.0
pragma solidity 0.8.28;

import {IModule, IAccountExecutor, IKeyHolder} from "./Interfaces.sol";
import {MlDsa65} from "./MlDsa65.sol";

/// The recovery executor (ERC-7579 executor): a cold ML-DSA-65 key can replace an account's hot key after a delay, and the account's hot key can cancel.
/// - Start: anyone sends `startRecovery(account, newPublicKey, signature)`. The cold key signs six 32-byte words (192 bytes, empty context):
///   keccak256("Rome PQ recovery v1"), chain id, this executor, the account, keccak256(newPublicKey), the account's recovery nonce.
/// - Cancel: only the account itself (an operation its hot key signed). Finish: anyone, after `readyAt`.
/// - The only call the executor makes on an account is the key replacement of the validator, through the account's `executeFromExecutor`.
/// - The cold key, the delay and the executor's install and removal are the account's own: they are state keyed by the calling account.
contract PqRecoveryExecutor is IModule {
    struct Config {
        address coldPointer;
        uint48 delay;
        bytes32 coldHash;
        uint256 nonce; // kept after an uninstall, so a request signed under an old nonce is never valid again
    }

    struct Request {
        address newPointer;
        uint48 readyAt;
        bytes32 newKeyHash;
    }

    uint48 public constant DEFAULT_DELAY = 48 hours;
    bytes32 public constant RECOVERY_TAG = keccak256("Rome PQ recovery v1");
    /// ERC-7579 execution mode: single call, default exec type, no selector or payload.
    bytes32 internal constant MODE_SINGLE = bytes32(0);

    /// The validator whose key this executor replaces (set at deploy).
    address public immutable VALIDATOR;

    mapping(address account => Config) private _config;
    mapping(address account => Request) private _request;

    event RecoveryStarted(address indexed account, bytes32 newKeyHash, uint48 readyAt, uint256 nonce);
    event RecoveryCancelled(address indexed account, uint256 nonce);
    event RecoveryFinished(address indexed account, bytes32 newKeyHash);
    event ColdKeySet(address indexed account, bytes32 coldKeyHash, uint48 delay);

    error AlreadyInstalled();
    error NotInstalled();
    error NoRequest();
    error RequestPending();
    error NotReady(uint48 readyAt);
    error BadSignature();
    error ZeroValidator();

    constructor(address validator) {
        if (validator == address(0)) revert ZeroValidator();
        VALIDATOR = validator;
        MlDsa65.knownAnswerCheck();
    }

    // ---- ERC-7579 module (state of msg.sender, the account) ----

    /// `data` = abi.encode(bytes coldPublicKey, uint48 delay); a delay of 0 means the default of 48 hours.
    function onInstall(bytes calldata data) external {
        if (_config[msg.sender].coldPointer != address(0)) revert AlreadyInstalled();
        (bytes memory key, uint48 delay) = abi.decode(data, (bytes, uint48));
        _setCold(key, delay);
    }

    function onUninstall(bytes calldata) external {
        Config storage c = _config[msg.sender];
        uint256 nonce = c.nonce;
        delete _config[msg.sender];
        delete _request[msg.sender];
        _config[msg.sender].nonce = nonce;
    }

    function isModuleType(uint256 moduleTypeId) external pure returns (bool) {
        return moduleTypeId == 2;
    }

    function isInitialized(address smartAccount) external view returns (bool) {
        return _config[smartAccount].coldPointer != address(0);
    }

    /// Changes the cold key and the delay (0 = default). Only the account itself, as every state here is the caller's.
    function setColdKey(bytes calldata coldPublicKey, uint48 delay) external {
        if (_config[msg.sender].coldPointer == address(0)) revert NotInstalled();
        _setCold(coldPublicKey, delay);
    }

    function _setCold(bytes memory key, uint48 delay) private {
        address pointer = MlDsa65.writeMemory(key);
        Config storage c = _config[msg.sender];
        c.coldPointer = pointer;
        c.delay = delay == 0 ? DEFAULT_DELAY : delay;
        c.coldHash = keccak256(key);
        emit ColdKeySet(msg.sender, c.coldHash, c.delay);
    }

    // ---- recovery ----

    function configOf(address account) external view returns (bytes32 coldKeyHash, uint48 delay, uint256 nonce) {
        Config storage c = _config[account];
        return (c.coldHash, c.delay, c.nonce);
    }

    function requestOf(address account) external view returns (bytes32 newKeyHash, uint48 readyAt) {
        Request storage r = _request[account];
        return (r.newKeyHash, r.readyAt);
    }

    /// The 192 bytes the cold key signs.
    function recoveryMessage(address account, bytes32 newKeyHash, uint256 nonce) public view returns (bytes memory) {
        return abi.encode(RECOVERY_TAG, block.chainid, address(this), account, newKeyHash, nonce);
    }

    function startRecovery(address account, bytes calldata newPublicKey, bytes calldata signature) external {
        Config storage c = _config[account];
        if (c.coldPointer == address(0)) revert NotInstalled();
        if (_request[account].readyAt != 0) revert RequestPending();
        bytes32 newKeyHash = keccak256(newPublicKey);
        uint256 nonce = c.nonce;
        if (!MlDsa65.verify(c.coldPointer, signature, recoveryMessage(account, newKeyHash, nonce))) revert BadSignature();
        c.nonce = nonce + 1;
        uint48 readyAt = uint48(block.timestamp) + c.delay;
        _request[account] = Request(MlDsa65.write(newPublicKey), readyAt, newKeyHash);
        emit RecoveryStarted(account, newKeyHash, readyAt, nonce);
    }

    /// Only the account itself.
    function cancelRecovery() external {
        if (_request[msg.sender].readyAt == 0) revert NoRequest();
        delete _request[msg.sender];
        uint256 nonce = ++_config[msg.sender].nonce;
        emit RecoveryCancelled(msg.sender, nonce);
    }

    function finishRecovery(address account) external {
        Request memory r = _request[account];
        if (r.readyAt == 0) revert NoRequest();
        if (block.timestamp < r.readyAt) revert NotReady(r.readyAt);
        delete _request[account];
        IAccountExecutor(account).executeFromExecutor(
            MODE_SINGLE, abi.encodePacked(VALIDATOR, uint256(0), abi.encodeCall(IKeyHolder.replaceKeyFromPointer, (r.newPointer, r.newKeyHash)))
        );
        emit RecoveryFinished(account, r.newKeyHash);
    }
}
