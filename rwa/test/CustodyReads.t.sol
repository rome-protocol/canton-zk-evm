// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {Gateway} from "gateway/Gateway.sol";
import {TrexFixture} from "./helpers/TrexFixture.sol";
import {IssuerGate} from "../src/IssuerGate.sol";

interface ITokenOwner {
    function setIdentityRegistry(address registry) external;
}

// The three reads the custody worker makes to ask whether a holder is verified for a pinned instrument's gate (apps/custody/intake.py `Intake.verified`), made with the
// same selectors on the real issuer gate and a real T-REX 4.1.3 suite: the token from the gate, the identity registry from the token, `isVerified` from the registry.
// The ERC-3643 token has no `isVerified` of its own. The selectors are the ones fixed in apps/custody/tests/test_intake.py.
contract CustodyReadsTest is TrexFixture {
    bytes4 internal constant ISSUER_TOKEN = 0x0d49e8aa;
    bytes4 internal constant IDENTITY_REGISTRY = 0x134e18f4;
    bytes4 internal constant IS_VERIFIED = 0xb9209e33;

    Suite internal s;
    Suite internal other;
    IssuerGate internal g;
    address internal alice = makeAddr("alice");
    address internal eve = makeAddr("eve");

    function setUp() public {
        _deployKyc();
        s = _newSuite(18, "acme");
        other = _newSuite(18, "acme-other");
        Gateway gw = new Gateway();
        g = new IssuerGate(issuer, s.token, address(gw), gw.register("Wrapped ACME", "ACME"));
        _approve(s, alice);
    }

    function _read(address to, bytes memory data) internal view returns (bool ok, bytes memory out) {
        (ok, out) = to.staticcall(data);
    }

    // What the worker does for a holder, with the raw calldata it sends.
    function _verifiedForTheGate(address gate, address holder) internal view returns (bool) {
        (bool ok, bytes memory out) = _read(gate, abi.encodePacked(ISSUER_TOKEN));
        require(ok && out.length == 32, "no gate answer");
        address erc3643 = abi.decode(out, (address));
        (ok, out) = _read(erc3643, abi.encodePacked(IDENTITY_REGISTRY));
        require(ok && out.length == 32, "no token answer");
        address registry = abi.decode(out, (address));
        (ok, out) = _read(registry, abi.encodePacked(IS_VERIFIED, bytes12(0), bytes20(holder)));
        require(ok && out.length == 32, "no registry answer");
        return abi.decode(out, (uint256)) == 1;
    }

    function test_theSelectorsAreTheWorkers() public view {
        assertEq(g.issuerToken.selector, ISSUER_TOKEN);
        assertEq(bytes4(keccak256("identityRegistry()")), IDENTITY_REGISTRY);
        assertEq(bytes4(keccak256("isVerified(address)")), IS_VERIFIED);
    }

    function test_theGateNamesTheTokenAndTheTokensRegistryAnswersForTheHolder() public view {
        assertTrue(_verifiedForTheGate(address(g), alice));
        assertFalse(_verifiedForTheGate(address(g), eve));
    }

    function test_theTokenItselfHasNoIsVerified() public view {
        // Asking the token, as the worker used to, reverts: every transfer of a pinned instrument would have stayed pending.
        (bool ok,) = _read(s.token, abi.encodePacked(IS_VERIFIED, bytes12(0), bytes20(alice)));
        assertFalse(ok);
    }

    function test_theRegistryTheIssuerSetsLaterIsTheOneAsked() public {
        assertTrue(_verifiedForTheGate(address(g), alice));
        vm.prank(issuer);
        ITokenOwner(s.token).setIdentityRegistry(other.registry);
        assertFalse(_verifiedForTheGate(address(g), alice), "alice is not in the new registry; a registry address kept by hand would still say yes");
    }
}
