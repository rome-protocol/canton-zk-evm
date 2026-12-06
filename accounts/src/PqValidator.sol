// SPDX-License-Identifier: Apache-2.0
pragma solidity 0.8.28;

import {IValidator, IERC5267, PackedUserOperation} from "./Interfaces.sol";
import {MlDsa65} from "./MlDsa65.sol";

/// The post-quantum validator of an ERC-7579 account (Nexus v1.2.0's default validator): ML-DSA-65, checked at precompile 0x13.
/// One singleton for every account; its state is keyed by the calling account. An account's key is the code of a small contract (SSTORE2) and its hash.
/// - User operations: ML-DSA over `userOpHash` (the 32-byte hash, empty context), the signature being the 3,309 raw bytes of the operation's `signature`.
/// - ERC-1271: ML-DSA over the 32-byte digest that ERC-7739 defines (PersonalSign and TypedDataSign nested EIP-712), never over the bare hash.
/// - The key can be replaced only by the account itself (an operation its key signed, or its recovery executor).
contract PqValidator is IValidator {
    struct Key {
        address pointer;
        bytes32 hash;
    }

    mapping(address account => Key) private _keys;

    uint256 internal constant SIG_VALIDATION_FAILED = 1;
    bytes4 internal constant MAGIC = 0x1626ba7e;
    bytes4 internal constant INVALID = 0xffffffff;
    /// ERC-7739 support detection: the answer to isValidSignature(0x7739...7739, "").
    bytes4 internal constant ERC7739_V1 = 0x77390001;
    bytes32 internal constant ERC7739_DETECT = 0x7739773977397739773977397739773977397739773977397739773977397739;
    bytes32 internal constant PERSONAL_SIGN_TYPEHASH = keccak256("PersonalSign(bytes prefixed)");
    bytes32 internal constant DOMAIN_TYPEHASH = keccak256("EIP712Domain(string name,string version,uint256 chainId,address verifyingContract)");
    /// ERC-5267 `fields` of an account whose domain has name, version, chainId and verifyingContract and no salt (Nexus: 0x0f).
    bytes1 internal constant DOMAIN_FIELDS = 0x0f;

    event KeyInstalled(address indexed account, bytes32 keyHash);
    event KeyReplaced(address indexed account, bytes32 keyHash);

    error AlreadyInstalled();
    error NotInstalled();
    error CannotUninstall();
    error BadPointer();

    constructor() {
        MlDsa65.knownAnswerCheck();
    }

    // ---- ERC-7579 module ----

    /// `data` is the 1,952-byte ML-DSA-65 public key. A second install is refused: the key changes only through `replaceKey`.
    function onInstall(bytes calldata data) external {
        if (_keys[msg.sender].pointer != address(0)) revert AlreadyInstalled();
        _set(msg.sender, MlDsa65.write(data), keccak256(data), false);
    }

    /// There is no way to remove the key: an account that could would have no signer. It can only be replaced.
    function onUninstall(bytes calldata) external pure {
        revert CannotUninstall();
    }

    function isModuleType(uint256 moduleTypeId) external pure returns (bool) {
        return moduleTypeId == 1;
    }

    function isInitialized(address smartAccount) external view returns (bool) {
        return _keys[smartAccount].pointer != address(0);
    }

    function keyOf(address account) external view returns (address pointer, bytes32 hash) {
        Key storage k = _keys[account];
        return (k.pointer, k.hash);
    }

    // ---- key replacement: only the account itself (msg.sender) ----

    function replaceKey(bytes calldata newPublicKey) external {
        if (_keys[msg.sender].pointer == address(0)) revert NotInstalled();
        _set(msg.sender, MlDsa65.write(newPublicKey), keccak256(newPublicKey), true);
    }

    /// For the recovery executor, which wrote the new key when the recovery started: the pointer must hold exactly that key (STOP byte, then 1,952 bytes of hash `newKeyHash`).
    function replaceKeyFromPointer(address pointer, bytes32 newKeyHash) external {
        if (_keys[msg.sender].pointer == address(0)) revert NotInstalled();
        bytes memory code = pointer.code;
        if (code.length != MlDsa65.PUBLIC_KEY_LENGTH + 1 || code[0] != 0x00) revert BadPointer();
        bytes32 h;
        assembly ("memory-safe") {
            h := keccak256(add(code, 33), 1952)
        }
        if (h != newKeyHash) revert BadPointer();
        _set(msg.sender, pointer, newKeyHash, true);
    }

    function _set(address account, address pointer, bytes32 hash, bool replaced) private {
        _keys[account] = Key(pointer, hash);
        if (replaced) emit KeyReplaced(account, hash);
        else emit KeyInstalled(account, hash);
    }

    // ---- user operations ----

    function validateUserOp(PackedUserOperation calldata userOp, bytes32 userOpHash) external view returns (uint256) {
        address pointer = _keys[msg.sender].pointer;
        if (pointer == address(0)) return SIG_VALIDATION_FAILED;
        return MlDsa65.verify(pointer, userOp.signature, abi.encodePacked(userOpHash)) ? 0 : SIG_VALIDATION_FAILED;
    }

    // ---- ERC-1271 with ERC-7739 ----

    /// `hash` and `data` are what the account's `isValidSignature` was given (the account has taken the validator address off the front of the signature).
    /// The signer signs the digest of `erc7739Digest`, and `data` is the 3,309-byte signature (PersonalSign), or that signature followed by
    /// APP_DOMAIN_SEPARATOR || contents || contentsDescription || uint16(contentsDescription.length) (TypedDataSign), as ERC-7739 lays it out.
    function isValidSignatureWithSender(address, bytes32 hash, bytes calldata data) external view returns (bytes4) {
        if (data.length == 0 && hash == ERC7739_DETECT) return ERC7739_V1;
        address pointer = _keys[msg.sender].pointer;
        if (pointer == address(0)) return INVALID;
        (bool ok, bytes32 digest) = erc7739Digest(msg.sender, hash, data);
        if (!ok) return INVALID;
        return MlDsa65.verify(pointer, data[:MlDsa65.SIGNATURE_LENGTH], abi.encodePacked(digest)) ? MAGIC : INVALID;
    }

    /// The 32-byte digest the signer signs for `account` (ERC-7739, pinned text in accounts/PINS), or ok = false when `data` is neither workflow.
    function erc7739Digest(address account, bytes32 hash, bytes calldata data) public view returns (bool ok, bytes32 digest) {
        bytes32[2] memory dom; // the hashes of the account's domain name and version
        if (!_domain(account, dom)) return (false, 0);
        // TypedDataSign when the data has its shape and the hash is the rebuilt one (and then, whatever else is wrong with it, no other workflow).
        (uint256 status, bytes32 d) = _typedDataSign(account, hash, data, dom);
        if (status != 0) return (status == 2, d);
        // PersonalSign: no data is added to the signature.
        if (data.length != MlDsa65.SIGNATURE_LENGTH) return (false, 0);
        bytes32 accountDomain = keccak256(abi.encode(DOMAIN_TYPEHASH, dom[0], dom[1], block.chainid, account));
        return (true, keccak256(abi.encodePacked(hex"1901", accountDomain, keccak256(abi.encode(PERSONAL_SIGN_TYPEHASH, hash)))));
    }

    /// The account's own EIP-712 domain (ERC-5267). Its chain id and verifying contract must be this chain and the account itself.
    function _domain(address account, bytes32[2] memory dom) private view returns (bool) {
        (bytes1 fields, string memory name, string memory version, uint256 chainId, address verifyingContract, bytes32 salt,) = IERC5267(account).eip712Domain();
        if (fields != DOMAIN_FIELDS || salt != bytes32(0) || chainId != block.chainid || verifyingContract != account) return false;
        dom[0] = keccak256(bytes(name));
        dom[1] = keccak256(bytes(version));
        return true;
    }

    /// The TypedDataSign workflow: status 0 when the data has not its shape with the hash it rebuilds, 1 when it has and is invalid, 2 when it has and the digest is valid.
    function _typedDataSign(address account, bytes32 hash, bytes calldata data, bytes32[2] memory dom) private view returns (uint256 status, bytes32 digest) {
        (bool typed, bytes32 appDomain, bytes32 contents) = _typedShape(hash, data);
        if (!typed) return (0, 0);
        (bool ok, bytes32 typeHash) = _typeHash(data[MlDsa65.SIGNATURE_LENGTH + 64:data.length - 2]);
        if (!ok) return (1, 0);
        return (2, keccak256(abi.encodePacked(hex"1901", appDomain, _structHash(typeHash, contents, dom, account))));
    }

    /// signature || APP_DOMAIN_SEPARATOR || contents || contentsDescription || uint16(length), where the hash is the one rebuilt from APP_DOMAIN_SEPARATOR and contents.
    function _typedShape(bytes32 hash, bytes calldata data) private pure returns (bool typed, bytes32 appDomain, bytes32 contents) {
        uint256 n = data.length;
        if (n < MlDsa65.SIGNATURE_LENGTH + 66 || n != MlDsa65.SIGNATURE_LENGTH + 66 + uint16(bytes2(data[n - 2:]))) return (false, 0, 0);
        appDomain = bytes32(data[MlDsa65.SIGNATURE_LENGTH:MlDsa65.SIGNATURE_LENGTH + 32]);
        contents = bytes32(data[MlDsa65.SIGNATURE_LENGTH + 32:MlDsa65.SIGNATURE_LENGTH + 64]);
        typed = hash == keccak256(abi.encodePacked(hex"1901", appDomain, contents));
    }

    /// typedDataSignTypehash of ERC-7739, built from the contentsDescription of the signature.
    function _typeHash(bytes calldata description) private pure returns (bool, bytes32) {
        (bool ok, bytes calldata contentsName, bytes calldata contentsType) = _parseDescription(description);
        if (!ok || !_validName(contentsName)) return (false, 0);
        return (
            true,
            keccak256(
                abi.encodePacked("TypedDataSign(", contentsName, " contents,string name,string version,uint256 chainId,address verifyingContract,bytes32 salt)", contentsType)
            )
        );
    }

    /// hashStruct(TypedDataSign{contents, name, version, chainId, verifyingContract, salt}).
    function _structHash(bytes32 typeHash, bytes32 contents, bytes32[2] memory dom, address account) private view returns (bytes32) {
        return keccak256(abi.encode(typeHash, contents, dom[0], dom[1], block.chainid, uint256(uint160(account)), bytes32(0)));
    }

    /// contentsDescription is contentsType (implicit mode: it ends with ")" and starts with contentsName, which ends at the first "(")
    /// or contentsType || contentsName (explicit mode: contentsType ends at the last ")", and the name has none).
    function _parseDescription(bytes calldata d) private pure returns (bool ok, bytes calldata contentsName, bytes calldata contentsType) {
        uint256 c = d.length;
        if (c == 0) return (false, d[0:0], d[0:0]);
        if (d[c - 1] == ")") {
            for (uint256 i; i < c; ++i) {
                if (d[i] == "(") return (true, d[0:i], d);
            }
            return (false, d[0:0], d[0:0]);
        }
        uint256 j = c;
        while (j > 0 && d[j - 1] != ")") --j;
        if (j == 0) return (false, d[0:0], d[0:0]);
        return (true, d[j:c], d[0:j]);
    }

    /// ERC-7739's recommended checks on contentsName: not empty; not starting with a-z or "("; none of "," " " ")" and 0x00 inside.
    function _validName(bytes calldata name) private pure returns (bool) {
        uint256 len = name.length;
        if (len == 0) return false;
        bytes1 first = name[0];
        if ((first >= "a" && first <= "z") || first == "(") return false;
        for (uint256 i; i < len; ++i) {
            bytes1 b = name[i];
            if (b == "," || b == " " || b == ")" || b == 0x00) return false;
        }
        return true;
    }
}
