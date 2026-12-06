// SPDX-License-Identifier: Apache-2.0
pragma solidity ^0.8.28;

import {MldsaDouble} from "./MldsaDouble.sol";
import {PqValidator} from "../src/PqValidator.sol";

/// An account with a fixed EIP-712 domain (ERC-5267), as Nexus has: name "Nexus", version "1.2.0", this chain, itself.
contract DomainAccount {
    function eip712Domain() external view returns (bytes1, string memory, string memory, uint256, address, bytes32, uint256[] memory) {
        return (hex"0f", "Nexus", "1.2.0", block.chainid, address(this), bytes32(0), new uint256[](0));
    }
}

/// The digest the signer signs (ERC-7739, the text pinned in PINS), against digests worked out outside Solidity with `cast` from the ERC's formulas.
contract Erc7739Test is MldsaDouble {
    PqValidator internal validator;
    address internal constant ACCOUNT = address(uint160(0xA11CE));

    bytes32 internal constant HASH = 0x1c8aff950685c2ed4bc3174f3472287b56d9517b9c948127319a09a7a36deac8; // keccak256("hello")
    bytes32 internal constant APP_DOMAIN = keccak256("app domain separator example");
    bytes32 internal constant CONTENTS = keccak256("contents example");
    // Worked out with cast (chain id 31337), see accounts/README.md.
    bytes32 internal constant PERSONAL_DIGEST = 0xb10b9464d9baab03638f2b4f2df0109060bd5d5b19e580bdba95fd9c5ea7e597;
    bytes32 internal constant TYPED_HASH = 0xbd8d9e3f6695926fa0862592f238e2020a2e2359b2496e835b30412fb9e19718;
    bytes32 internal constant TYPED_IMPLICIT_DIGEST = 0xc686b31970b10b489a36b668fb6c466a931b9869eeaace5a73818a56b1998d36;
    bytes32 internal constant TYPED_EXPLICIT_DIGEST = 0x2d5e833416c9474fce61132f95b764822435c4f67552783b2000bf1fd03acdc2;
    string internal constant MAIL = "Mail(address from,address to,string message)";
    string internal constant MAIL_NESTED = "Person(string name,address wallet)Mail(Person from,Person to,string message)";

    function setUp() public {
        installFileVectors();
        validator = new PqValidator();
        vm.etch(ACCOUNT, type(DomainAccount).runtimeCode);
    }

    function _sig() internal pure returns (bytes memory) {
        return fakeSignature("erc7739");
    }

    function _typed(bytes memory description) internal pure returns (bytes memory) {
        return abi.encodePacked(_sig(), APP_DOMAIN, CONTENTS, description, uint16(description.length));
    }

    function _digest(bytes32 hash, bytes memory data) internal view returns (bool ok, bytes32 digest) {
        return validator.erc7739Digest(ACCOUNT, hash, data);
    }

    function test_chainIdIsTheOneOfTheVectors() public view {
        assertEq(block.chainid, 31337);
    }

    function test_personalSign() public view {
        (bool ok, bytes32 d) = _digest(HASH, _sig());
        assertTrue(ok);
        assertEq(d, PERSONAL_DIGEST);
    }

    function test_typedDataSign_implicitMode() public view {
        (bool ok, bytes32 d) = _digest(TYPED_HASH, _typed(bytes(MAIL)));
        assertTrue(ok);
        assertEq(d, TYPED_IMPLICIT_DIGEST);
    }

    function test_typedDataSign_explicitMode() public view {
        // contentsType || contentsName: the type does not start with the name of the contents.
        (bool ok, bytes32 d) = _digest(TYPED_HASH, _typed(bytes(string.concat(MAIL_NESTED, "Mail"))));
        assertTrue(ok);
        assertEq(d, TYPED_EXPLICIT_DIGEST);
    }

    function test_typedDataSign_implicitWithNestedTypes() public view {
        // Mail(...)Person(...): starts with its name, so implicit; the digest is the ERC's formula with that contentsType.
        string memory t = "Mail(Person from,Person to,string message)Person(string name,address wallet)";
        bytes32 typeHash = keccak256(abi.encodePacked("TypedDataSign(Mail contents,string name,string version,uint256 chainId,address verifyingContract,bytes32 salt)", t));
        bytes32 structHash = keccak256(abi.encode(typeHash, CONTENTS, keccak256("Nexus"), keccak256("1.2.0"), block.chainid, uint256(uint160(ACCOUNT)), bytes32(0)));
        (bool ok, bytes32 d) = _digest(TYPED_HASH, _typed(bytes(t)));
        assertTrue(ok);
        assertEq(d, keccak256(abi.encodePacked(hex"1901", APP_DOMAIN, structHash)));
    }

    function test_theDigestBindsTheAccountAndTheChain() public {
        (, bytes32 d) = _digest(HASH, _sig());
        address other = address(0xB0B);
        vm.etch(other, type(DomainAccount).runtimeCode);
        (bool ok, bytes32 d2) = validator.erc7739Digest(other, HASH, _sig());
        assertTrue(ok);
        assertTrue(d != d2, "another account, another digest");
        vm.chainId(1);
        (, bytes32 d3) = _digest(HASH, _sig());
        assertTrue(d != d3, "another chain, another digest");
        (, bytes32 t1) = _digest(TYPED_HASH, _typed(bytes(MAIL)));
        other = address(0xB0C);
        vm.etch(other, type(DomainAccount).runtimeCode);
        (, bytes32 t2) = validator.erc7739Digest(other, TYPED_HASH, _typed(bytes(MAIL)));
        assertTrue(t1 != t2);
    }

    function test_neverTheBareHash() public view {
        (, bytes32 d) = _digest(HASH, _sig());
        assertTrue(d != HASH);
        (, d) = _digest(TYPED_HASH, _typed(bytes(MAIL)));
        assertTrue(d != TYPED_HASH);
    }

    // ---- the data is neither workflow ----

    function test_wrongLengths() public view {
        (bool ok,) = _digest(HASH, new bytes(0));
        assertFalse(ok);
        (ok,) = _digest(HASH, new bytes(3308));
        assertFalse(ok);
        (ok,) = _digest(HASH, new bytes(3310));
        assertFalse(ok);
        (ok,) = _digest(HASH, abi.encodePacked(_sig(), hex"00"));
        assertFalse(ok);
    }

    function test_typedDataWithAHashItDoesNotRebuildIsNotTypedAndNotPersonal() public view {
        // The hash differs from keccak256(0x1901 || APP_DOMAIN || contents): not TypedDataSign; the longer data is not PersonalSign either.
        (bool ok,) = _digest(HASH, _typed(bytes(MAIL)));
        assertFalse(ok);
    }

    function test_typedDataWithAWrongDescriptionLength() public view {
        bytes memory data = abi.encodePacked(_sig(), APP_DOMAIN, CONTENTS, bytes(MAIL), uint16(bytes(MAIL).length + 1));
        (bool ok,) = _digest(TYPED_HASH, data);
        assertFalse(ok);
    }

    function _invalidName(string memory description) internal view {
        (bool ok,) = _digest(TYPED_HASH, _typed(bytes(description)));
        assertFalse(ok, description);
    }

    function test_contentsNameSanitised() public view {
        _invalidName("(address from)"); // empty name
        _invalidName("mail(address from)"); // starts with a lowercase letter
        _invalidName("uint256(address from)");
        _invalidName("Ma il(address from)"); // a space in the name
        _invalidName("Ma,il(address from)"); // a comma
        _invalidName(string(abi.encodePacked("Ma", bytes1(0x00), "il(address from)"))); // a zero byte
        _invalidName("Mail"); // no type at all
        _invalidName(")"); // empty name
        _invalidName(""); // nothing
        // explicit mode: the name after the last ")" is checked the same way
        _invalidName(string.concat(MAIL_NESTED, "mail"));
        _invalidName(string.concat(MAIL_NESTED, "Ma il"));
        _invalidName(string.concat(MAIL_NESTED, "(Mail"));
    }

    function test_theAccountMustBeTheOneInItsOwnDomain() public {
        // An account whose domain names another contract or chain, or has a salt, or other fields, gets no digest.
        address liar = address(0xBAD);
        vm.etch(liar, type(LyingAccount).runtimeCode);
        for (uint256 mode; mode < 4; ++mode) {
            LyingAccount(liar).set(mode);
            (bool ok,) = validator.erc7739Digest(liar, HASH, _sig());
            assertFalse(ok);
        }
        LyingAccount(liar).set(99);
        (bool ok2,) = validator.erc7739Digest(liar, HASH, _sig());
        assertTrue(ok2);
    }

    function test_detection() public {
        // "isValidSignature(0x7739...7739, "") returns 0x77390001": the validator answers it for the account (Nexus forwards it).
        vm.prank(ACCOUNT);
        assertEq(validator.isValidSignatureWithSender(address(1), 0x7739773977397739773977397739773977397739773977397739773977397739, ""), bytes4(0x77390001));
        // Any other hash with an empty signature is no detection and no signature.
        vm.prank(ACCOUNT);
        assertEq(validator.isValidSignatureWithSender(address(1), HASH, ""), bytes4(0xffffffff));
    }
}

contract LyingAccount {
    uint256 public mode;

    function set(uint256 m) external {
        mode = m;
    }

    function eip712Domain() external view returns (bytes1, string memory, string memory, uint256, address, bytes32, uint256[] memory) {
        uint256 m = mode;
        return (
            m == 3 ? bytes1(0x1f) : bytes1(0x0f),
            "Nexus",
            "1.2.0",
            m == 0 ? block.chainid + 1 : block.chainid,
            m == 1 ? address(0x1234) : address(this),
            m == 2 ? bytes32(uint256(1)) : bytes32(0),
            new uint256[](0)
        );
    }
}
