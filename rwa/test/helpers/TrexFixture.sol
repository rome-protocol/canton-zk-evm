// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {Test} from "forge-std/Test.sol";

// The calls the fixture makes on the real T-REX 4.1.3 and ONCHAINID 2.2.1 contracts, declared here because those files cannot be imported next to 0.8.28.

interface ITrexFactory {
    struct TokenDetails {
        address owner;
        string name;
        string symbol;
        uint8 decimals;
        address irs;
        address onchainId;
        address[] irAgents;
        address[] agentsOfToken;
        address[] complianceModules;
        bytes[] complianceSettings;
    }

    struct ClaimDetails {
        uint256[] claimTopics;
        address[] issuers;
        uint256[][] issuerClaims;
    }

    function deployTREXSuite(string memory salt, TokenDetails calldata tokenDetails, ClaimDetails calldata claimDetails) external;
    function getToken(string calldata salt) external view returns (address);
}

interface ITrexAuthority {
    struct Version {
        uint8 major;
        uint8 minor;
        uint8 patch;
    }

    struct Contracts {
        address token;
        address ctr;
        address ir;
        address irs;
        address tir;
        address mc;
    }

    function addAndUseTREXVersion(Version calldata version, Contracts calldata contracts) external;
    function setTREXFactory(address factory) external;
}

interface IIdFactory {
    function createIdentity(address wallet, string memory salt) external returns (address);
    function addTokenFactory(address factory) external;
}

interface IIdentity {
    function addKey(bytes32 key, uint256 purpose, uint256 keyType) external returns (bool);
    function addClaim(uint256 topic, uint256 scheme, address issuer, bytes memory signature, bytes memory data, string memory uri) external returns (bytes32);
}

interface ITrexToken {
    function addAgent(address agent) external;
    function removeAgent(address agent) external;
    function unpause() external;
    function pause() external;
    function setAddressFrozen(address wallet, bool freeze) external;
    function freezePartialTokens(address wallet, uint256 amount) external;
    function forcedTransfer(address from, address to, uint256 amount) external returns (bool);
    function burn(address from, uint256 amount) external;
    function mint(address to, uint256 amount) external;
    function transfer(address to, uint256 amount) external returns (bool);
    function approve(address spender, uint256 amount) external returns (bool);
    function owner() external view returns (address);
}

interface ITrexRegistry {
    function registerIdentity(address wallet, address identity, uint16 country) external;
    function deleteIdentity(address wallet) external;
}

interface ITrexCompliance {
    function addModule(address module) external;
    function removeModule(address module) external;
    function callModuleFunction(bytes calldata callData, address module) external;
}

// A real T-REX 4.1.3 suite on a real ONCHAINID 2.2.1 identity factory, with one KYC claim issuer in its slot. The fixture is the identity registry's agent
// and the token's agent, and the issuer owns the token, the compliance and the registries.
// The contracts are deployed from the artifacts that `forge build` wrote (out/), because a filtered `forge test` does not compile TrexBuild.sol.
abstract contract TrexFixture is Test {
    struct Suite {
        address token;
        address registry;
        address compliance;
        address idFactory;
    }

    uint256 internal constant KYC_TOPIC = 1;
    address internal issuer = makeAddr("issuer");
    uint256 internal kycKey = 0xA11CE;
    address internal kyc;

    function _deployKyc() internal {
        kyc = deployCode("out/ClaimIssuer.sol/ClaimIssuer.json", abi.encode(address(this)));
        IIdentity(kyc).addKey(keccak256(abi.encode(vm.addr(kycKey))), 3, 1);
    }

    function _newSuite(uint8 decimals, string memory salt) internal returns (Suite memory s) {
        ITrexAuthority.Contracts memory impl = ITrexAuthority.Contracts({
            token: deployCode("out/Token.sol/Token.json"),
            ctr: deployCode("out/ClaimTopicsRegistry.sol/ClaimTopicsRegistry.json"),
            ir: deployCode("out/IdentityRegistry.sol/IdentityRegistry.json"),
            irs: deployCode("out/IdentityRegistryStorage.sol/IdentityRegistryStorage.json"),
            tir: deployCode("out/TrustedIssuersRegistry.sol/TrustedIssuersRegistry.json"),
            mc: deployCode("out/ModularCompliance.sol/ModularCompliance.json")
        });
        address authority = deployCode("out/TREXImplementationAuthority.sol/TREXImplementationAuthority.json", abi.encode(true, address(0), address(0)));
        ITrexAuthority(authority).addAndUseTREXVersion(ITrexAuthority.Version(4, 1, 3), impl);
        address identityImpl = deployCode("out/Identity.sol/Identity.json", abi.encode(address(this), true));
        address identityAuthority = deployCode("out/ImplementationAuthority.sol/ImplementationAuthority.json", abi.encode(identityImpl));
        s.idFactory = deployCode("out/IdFactory.sol/IdFactory.json", abi.encode(identityAuthority));
        address factory = deployCode("out/TREXFactory.sol/TREXFactory.json", abi.encode(authority, s.idFactory));
        ITrexAuthority(authority).setTREXFactory(factory);
        IIdFactory(s.idFactory).addTokenFactory(factory);

        address[] memory agents = new address[](1);
        agents[0] = address(this);
        address[] memory issuers = new address[](1);
        issuers[0] = kyc;
        uint256[] memory topics = new uint256[](1);
        topics[0] = KYC_TOPIC;
        uint256[][] memory issuerClaims = new uint256[][](1);
        issuerClaims[0] = topics;
        ITrexFactory.TokenDetails memory details = ITrexFactory.TokenDetails({
            owner: issuer,
            name: "Acme Fund",
            symbol: "ACME",
            decimals: decimals,
            irs: address(0),
            onchainId: address(0),
            irAgents: agents,
            agentsOfToken: agents,
            complianceModules: new address[](0),
            complianceSettings: new bytes[](0)
        });
        ITrexFactory(factory).deployTREXSuite(salt, details, ITrexFactory.ClaimDetails(topics, issuers, issuerClaims));
        s.token = ITrexFactory(factory).getToken(salt);
        s.registry = _read(s.token, "identityRegistry()");
        s.compliance = _read(s.token, "compliance()");
        ITrexToken(s.token).unpause();
    }

    // The KYC provider approves the wallet: its identity gets the provider's signed claim and the issuer registers it.
    function _approve(Suite memory s, address wallet) internal {
        address id = IIdFactory(s.idFactory).createIdentity(wallet, vm.toString(wallet));
        bytes memory data = "kyc";
        (uint8 v, bytes32 r, bytes32 sg) = vm.sign(kycKey, keccak256(abi.encodePacked("\x19Ethereum Signed Message:\n32", keccak256(abi.encode(id, KYC_TOPIC, data)))));
        vm.prank(wallet);
        IIdentity(id).addClaim(KYC_TOPIC, 1, kyc, abi.encodePacked(r, sg, v), data, "");
        ITrexRegistry(s.registry).registerIdentity(wallet, id, 276);
    }

    function _read(address target, string memory sig) private view returns (address a) {
        (bool ok, bytes memory out) = target.staticcall(abi.encodeWithSignature(sig));
        require(ok, "read failed");
        a = abi.decode(out, (address));
    }
}
