// SPDX-License-Identifier: Apache-2.0
pragma solidity ^0.8.28;

import {Test} from "forge-std/Test.sol";

/// The frame-transaction test account (accounts/frames/*.yul): its bytes, its gas, its shape and what it hands to APPROVE.
/// Forge cannot run the six frame opcodes, so a small interpreter below runs the account's real bytes, with the opcode numbers and stack orders of EIP-8141 at d44d2fd4.
/// The three accounts are compiled from the Yul files into test/vectors/frame-account.json (check-frame-account.sh); this file assembles the same bytes by hand from the opcodes and compares.
contract FrameAccountTest is Test {
    // EIP-8141 at d44d2fd4: the opcode numbers, TXPARAM and FRAMEPARAM parameters, and the approval scopes.
    uint8 internal constant APPROVE = 0xaa;
    uint8 internal constant TXPARAM = 0xb0;
    uint8 internal constant FRAMEPARAM = 0xb3;
    uint8 internal constant HASCLAIM = 0xb4;
    uint256 internal constant TX_SIG_HASH = 0x08;
    uint256 internal constant TX_CURRENT_FRAME_INDEX = 0x0a;
    uint256 internal constant FRAME_ALLOWED_SCOPE = 0x06;
    // The ML-DSA protocol verifiers of rule set 1 (claim-only addresses).
    uint16 internal constant VERIFIER_65 = 0x7713;
    uint16 internal constant VERIFIER_87 = 0x7714;

    bytes32 internal constant KEY_A = keccak256("frame test account: key A");
    bytes32 internal constant KEY_B = keccak256("frame test account: key B");
    bytes32 internal constant SIG_HASH = keccak256("frame test account: a signature hash");

    string internal json;

    function setUp() public {
        json = vm.readFile("test/vectors/frame-account.json");
    }

    // ---- bytes ----

    /// The runtime code of an account that approves on an ML-DSA claim, assembled by hand: HASCLAIM(verifier, key, TXPARAM(8)) times FRAMEPARAM(TXPARAM(10), 6), then APPROVE(0, 0, that).
    function _claimRuntime(uint16 verifier, bytes32 key) internal pure returns (bytes memory) {
        return abi.encodePacked(
            hex"6008", hex"b0", // msg: TXPARAM(0x08), the signature hash
            hex"7f", key, // key: PUSH32 the key hash
            hex"61", verifier, // verifier: PUSH2
            hex"b4", // HASCLAIM(verifier, key, msg) -> 0 or 1
            hex"6006", hex"600a", hex"b0", hex"b3", // FRAMEPARAM(TXPARAM(0x0a), 0x06): this frame's allowed scope
            hex"02", // MUL
            hex"5f", hex"5f", hex"aa" // APPROVE(0, 0, scope)
        );
    }

    /// The same with no claim: APPROVE(0, 0, FRAMEPARAM(TXPARAM(0x0a), 0x06)).
    function _noClaimRuntime() internal pure returns (bytes memory) {
        return abi.encodePacked(hex"6006", hex"600a", hex"b0", hex"b3", hex"5f", hex"5f", hex"aa");
    }

    function _initcode(string memory which) internal view returns (bytes memory) {
        return vm.parseJsonBytes(json, string.concat(".", which, ".initcode"));
    }

    function _create(bytes memory creation) internal returns (address a) {
        assembly {
            a := create(0, add(creation, 32), mload(creation))
        }
    }

    function _deployClaim(string memory which, bytes32 key) internal returns (bytes memory runtime) {
        address a = _create(abi.encodePacked(_initcode(which), key));
        assertTrue(a != address(0), "the creation reverted");
        runtime = a.code;
    }

    function _deployNoClaim() internal returns (bytes memory runtime) {
        address a = _create(_initcode("noclaim"));
        assertTrue(a != address(0), "the creation reverted");
        runtime = a.code;
    }

    function test_mldsa65RuntimeIsTheExactBytes() public {
        bytes memory code = _deployClaim("mldsa65", KEY_A);
        assertEq(code, _claimRuntime(VERIFIER_65, KEY_A));
        assertEq(
            code,
            abi.encodePacked(hex"6008b07f", KEY_A, hex"617713b46006600ab0b3025f5faa")
        );
        assertEq(code.length, 50);
    }

    function test_mldsa87RuntimeIsTheExactBytes() public {
        bytes memory code = _deployClaim("mldsa87", KEY_B);
        assertEq(code, _claimRuntime(VERIFIER_87, KEY_B));
        assertEq(code.length, 50);
    }

    function test_noClaimRuntimeIsTheExactBytes() public {
        bytes memory code = _deployNoClaim();
        assertEq(code, _noClaimRuntime());
        assertEq(code, hex"6006600ab0b35f5faa");
    }

    /// The key hash is set at creation and lives only in the code: another key changes the 32 bytes at offset 4 and nothing else.
    function test_keyIsTheOnlyThingTheCreationArgumentChanges() public {
        bytes memory a = _deployClaim("mldsa65", KEY_A);
        bytes memory b = _deployClaim("mldsa65", KEY_B);
        assertEq(a.length, b.length);
        for (uint256 i; i < a.length; ++i) {
            if (i >= 4 && i < 36) continue;
            assertEq(a[i], b[i], "a byte outside the key differs");
        }
        assertEq(_word(a, 4), KEY_A);
        assertEq(_word(b, 4), KEY_B);
    }

    function _word(bytes memory data, uint256 at) internal pure returns (bytes32 w) {
        assembly {
            w := mload(add(add(data, 32), at))
        }
    }

    /// The two levels differ in the verifier's last byte (0x13 and 0x14), and nowhere else.
    function test_levelsDifferOnlyInTheVerifier() public {
        bytes memory a = _deployClaim("mldsa65", KEY_A);
        bytes memory b = _deployClaim("mldsa87", KEY_A);
        uint256 diffs;
        uint256 at;
        for (uint256 i; i < a.length; ++i) {
            if (a[i] != b[i]) {
                ++diffs;
                at = i;
            }
        }
        assertEq(diffs, 1);
        assertEq(at, 38);
        assertEq(uint8(a[38]), 0x13);
        assertEq(uint8(b[38]), 0x14);
    }

    /// The creation takes exactly one 32-byte argument for the claim accounts and none for the no-claim account.
    function test_creationRefusesAWrongArgumentLength() public {
        bytes memory c65 = _initcode("mldsa65");
        bytes memory c87 = _initcode("mldsa87");
        bytes memory nc = _initcode("noclaim");
        assertEq(_create(c65), address(0), "no argument");
        assertEq(_create(abi.encodePacked(c65, bytes31(KEY_A))), address(0), "31 bytes");
        assertEq(_create(abi.encodePacked(c65, KEY_A, hex"00")), address(0), "33 bytes");
        assertEq(_create(c87), address(0), "no argument, 87");
        assertEq(_create(abi.encodePacked(c87, bytes31(KEY_A))), address(0), "31 bytes, 87");
        assertEq(_create(abi.encodePacked(nc, hex"00")), address(0), "an argument to the no-claim account");
        assertTrue(_create(abi.encodePacked(c65, KEY_A)) != address(0));
        assertTrue(_create(abi.encodePacked(c87, KEY_A)) != address(0));
        assertTrue(_create(nc) != address(0));
    }

    // ---- gas, by counting ----

    /// The static price of a code: the sum of every opcode's fixed gas, which is how the EELS framework prices `code=`. Only the opcodes of these accounts have a price here.
    function _staticGas(bytes memory code) internal pure returns (uint256 gas) {
        uint256 pc;
        while (pc < code.length) {
            uint8 op = uint8(code[pc]);
            ++pc;
            if (op == 0x5f) {
                gas += 2; // PUSH0
            } else if (op >= 0x60 && op <= 0x7f) {
                gas += 3; // PUSH1 to PUSH32
                pc += op - 0x5f;
            } else if (op == 0x02) {
                gas += 5; // MUL
            } else if (op == TXPARAM || op == FRAMEPARAM) {
                gas += 2;
            } else if (op == HASCLAIM) {
                gas += 3;
            } else if (op == APPROVE) {
                gas += 0; // memory expansion only, and the region is empty
            } else {
                revert("an opcode with no price here");
            }
        }
    }

    /// The VERIFY frame's code gas, counted opcode by opcode: PUSH1 3, TXPARAM 2, PUSH32 3, PUSH2 3, HASCLAIM 3, PUSH1 3, PUSH1 3, TXPARAM 2, FRAMEPARAM 2, MUL 5, PUSH0 2, PUSH0 2, APPROVE 0.
    function test_verifyGasByCounting() public {
        assertEq(_staticGas(_deployClaim("mldsa65", KEY_A)), 3 + 2 + 3 + 3 + 3 + 3 + 3 + 2 + 2 + 5 + 2 + 2 + 0);
        assertEq(_staticGas(_deployClaim("mldsa65", KEY_A)), 33);
        assertEq(_staticGas(_deployClaim("mldsa87", KEY_B)), 33);
        // PUSH1 3, PUSH1 3, TXPARAM 2, FRAMEPARAM 2, PUSH0 2, PUSH0 2, APPROVE 0.
        assertEq(_staticGas(_deployNoClaim()), 14);
    }

    // ---- straight line ----

    /// No jump, no revert path, no stop, no state or call opcode: only pushes, MUL and the four frame opcodes, with APPROVE once, last, and no byte after it.
    function _assertStraightLine(bytes memory code) internal pure {
        uint256 pc;
        uint256 approves;
        while (pc < code.length) {
            uint8 op = uint8(code[pc]);
            ++pc;
            if (op == 0x5f || op == 0x02 || op == TXPARAM || op == FRAMEPARAM || op == HASCLAIM) {
                // allowed
            } else if (op >= 0x60 && op <= 0x7f) {
                pc += op - 0x5f;
            } else if (op == APPROVE) {
                ++approves;
                require(pc == code.length, "bytes after APPROVE");
            } else {
                revert("an opcode that is not straight-line arithmetic or a frame opcode");
            }
        }
        require(pc == code.length, "a push runs past the end");
        assertEq(approves, 1);
    }

    function test_codeIsStraightLine() public {
        _assertStraightLine(_deployClaim("mldsa65", KEY_A));
        _assertStraightLine(_deployClaim("mldsa87", KEY_A));
        _assertStraightLine(_deployNoClaim());
    }

    /// The checker itself: it refuses a branch, a revert path, a stop, a state write and a self-destruct, which no EELS price would match.
    function test_straightLineCheckerRefusesTheRest() public view {
        bytes[7] memory bad = [
            bytes(hex"6001565b00"), // JUMP, JUMPDEST, STOP
            hex"60016001575f5faa", // JUMPI
            hex"5f5ffd", // REVERT
            hex"5f5ff3", // RETURN
            hex"5f5f55", // SSTORE
            hex"5fff", // SELFDESTRUCT
            hex"5f5faa00" // a byte after APPROVE
        ];
        for (uint256 i; i < bad.length; ++i) {
            try this.straight(bad[i]) {
                revert("the checker accepted bad code");
            } catch {}
        }
    }

    function straight(bytes memory code) external pure {
        _assertStraightLine(code);
    }

    // ---- what the code does, run by a small interpreter ----

    struct Ctx {
        uint256 current; // TXPARAM(0x0a)
        uint256[] allowed; // FRAMEPARAM(i, 0x06) of each frame
        bytes32 sigHash; // TXPARAM(0x08)
        uint256[] claimVerifier; // the claims the proof frames prove, as whole words
        bytes32[] claimKey;
        bytes32[] claimMsg;
    }

    struct Out {
        uint256 scope;
        uint256 offset;
        uint256 length;
        uint256 gas;
        uint256 hasClaimCalls;
        uint256 ops;
        uint256 height; // the stack height after APPROVE has popped its operands
    }

    /// Runs the account's code in a VERIFY frame of a frame transaction. The stack orders are EIP-8141's: APPROVE offset, length, scope; TXPARAM param; FRAMEPARAM frameIndex then param; HASCLAIM verifier, key, msg; each first operand on top.
    function _run(bytes memory code, Ctx memory c) internal pure returns (Out memory o) {
        uint256[16] memory st;
        uint256 sp;
        uint256 pc;
        bool done;
        while (pc < code.length && !done) {
            uint8 op = uint8(code[pc]);
            ++pc;
            ++o.ops;
            if (op == 0x5f) {
                st[sp++] = 0;
                o.gas += 2;
            } else if (op >= 0x60 && op <= 0x7f) {
                uint256 n = op - 0x5f;
                uint256 v;
                for (uint256 i; i < n; ++i) {
                    v = (v << 8) | uint8(code[pc + i]);
                }
                pc += n;
                st[sp++] = v;
                o.gas += 3;
            } else if (op == 0x02) {
                require(sp >= 2, "stack underflow at MUL");
                uint256 a = st[--sp];
                uint256 b = st[--sp];
                st[sp++] = a * b;
                o.gas += 5;
            } else if (op == TXPARAM) {
                require(sp >= 1, "stack underflow at TXPARAM");
                uint256 p = st[--sp];
                if (p == TX_SIG_HASH) st[sp++] = uint256(c.sigHash);
                else if (p == TX_CURRENT_FRAME_INDEX) st[sp++] = c.current;
                else revert("TXPARAM: a parameter this account must not read");
                o.gas += 2;
            } else if (op == FRAMEPARAM) {
                require(sp >= 2, "stack underflow at FRAMEPARAM");
                uint256 index = st[--sp]; // frameIndex on top
                uint256 p = st[--sp];
                require(index < c.allowed.length, "FRAMEPARAM: frame index out of range");
                require(p == FRAME_ALLOWED_SCOPE, "FRAMEPARAM: a parameter this account must not read");
                st[sp++] = c.allowed[index];
                o.gas += 2;
            } else if (op == HASCLAIM) {
                require(sp >= 3, "stack underflow at HASCLAIM");
                uint256 verifier = st[--sp]; // verifier on top
                bytes32 key = bytes32(st[--sp]);
                bytes32 msg_ = bytes32(st[--sp]);
                uint256 found;
                for (uint256 i; i < c.claimVerifier.length; ++i) {
                    if (c.claimVerifier[i] == verifier && c.claimKey[i] == key && c.claimMsg[i] == msg_) found = 1;
                }
                st[sp++] = found;
                ++o.hasClaimCalls;
                o.gas += 3;
            } else if (op == APPROVE) {
                require(sp >= 3, "stack underflow at APPROVE");
                o.offset = st[--sp]; // offset on top
                o.length = st[--sp];
                o.scope = st[--sp];
                o.height = sp;
                done = true;
            } else {
                revert("opcode the interpreter does not run");
            }
        }
        require(done, "the code ended without APPROVE");
        require(pc == code.length, "bytes after APPROVE");
    }

    /// Frame 3 of four is the one running; the other frames' allowed scopes differ from it, so a wrong frame index is caught.
    function _ctx(uint256 allowedHere) internal pure returns (Ctx memory c) {
        c.current = 3;
        c.allowed = new uint256[](4);
        c.allowed[0] = (allowedHere + 1) % 4;
        c.allowed[1] = (allowedHere + 2) % 4;
        c.allowed[2] = (allowedHere + 3) % 4;
        c.allowed[3] = allowedHere;
        c.sigHash = SIG_HASH;
    }

    function _claims(Ctx memory c, uint256[] memory v, bytes32[] memory k, bytes32[] memory m) internal pure {
        c.claimVerifier = v;
        c.claimKey = k;
        c.claimMsg = m;
    }

    function _one(uint256 v, bytes32 k, bytes32 m) internal pure returns (uint256[] memory av, bytes32[] memory ak, bytes32[] memory am) {
        av = new uint256[](1);
        ak = new bytes32[](1);
        am = new bytes32[](1);
        av[0] = v;
        ak[0] = k;
        am[0] = m;
    }

    function _withClaim(Ctx memory c, uint256 v, bytes32 k, bytes32 m) internal pure {
        (uint256[] memory av, bytes32[] memory ak, bytes32[] memory am) = _one(v, k, m);
        _claims(c, av, ak, am);
    }

    function _approvedScope(bytes memory code, Ctx memory c) internal pure returns (uint256) {
        Out memory o = _run(code, c);
        _shape(o);
        return o.scope;
    }

    // forge's assertions are not available in a pure function: the shape checks live here and revert.
    function _shape(Out memory o) internal pure {
        require(o.offset == 0 && o.length == 0, "APPROVE returns data");
        require(o.height == 0, "the stack is not empty at APPROVE");
    }

    /// A claim that holds: the scope APPROVE gets is the scope the frame allows, whatever it is (0 to 3).
    function test_claimHoldsApprovesTheAllowedScope() public {
        for (uint256 allowed; allowed < 4; ++allowed) {
            Ctx memory c = _ctx(allowed);
            _withClaim(c, VERIFIER_65, KEY_A, SIG_HASH);
            assertEq(_approvedScope(_deployClaim("mldsa65", KEY_A), c), allowed);
            _withClaim(c, VERIFIER_87, KEY_A, SIG_HASH);
            assertEq(_approvedScope(_deployClaim("mldsa87", KEY_A), c), allowed);
        }
    }

    /// Each way a claim can differ in one operand gives scope 0 (HASCLAIM answers 0): another key hash, another message, the other level's verifier, and no claim at all.
    function test_noMatchingClaimApprovesNothing() public {
        bytes memory code65 = _deployClaim("mldsa65", KEY_A);
        bytes memory code87 = _deployClaim("mldsa87", KEY_A);
        for (uint256 allowed = 1; allowed < 4; ++allowed) {
            Ctx memory c = _ctx(allowed);
            _withClaim(c, VERIFIER_65, KEY_B, SIG_HASH);
            assertEq(_approvedScope(code65, c), 0, "wrong key hash");
            _withClaim(c, VERIFIER_65, KEY_A, keccak256("another message"));
            assertEq(_approvedScope(code65, c), 0, "another message");
            _withClaim(c, VERIFIER_87, KEY_A, SIG_HASH);
            assertEq(_approvedScope(code65, c), 0, "the other level's claim, at 65");
            _withClaim(c, VERIFIER_65, KEY_A, SIG_HASH);
            assertEq(_approvedScope(code87, c), 0, "the other level's claim, at 87");
            // The claim is a whole word: the verifier with a bit set above its low 16 bits matches nothing.
            _withClaim(c, uint256(VERIFIER_65) | (uint256(1) << 160), KEY_A, SIG_HASH);
            assertEq(_approvedScope(code65, c), 0, "a verifier word with upper bits");
            Ctx memory empty = _ctx(allowed);
            empty.claimVerifier = new uint256[](0);
            empty.claimKey = new bytes32[](0);
            empty.claimMsg = new bytes32[](0);
            assertEq(_approvedScope(code65, empty), 0, "no claim");
        }
    }

    /// A claim among others is found, in any position.
    function test_theClaimIsFoundAmongOthers() public {
        Ctx memory c = _ctx(3);
        c.claimVerifier = new uint256[](3);
        c.claimKey = new bytes32[](3);
        c.claimMsg = new bytes32[](3);
        c.claimVerifier[0] = VERIFIER_87;
        c.claimKey[0] = KEY_A;
        c.claimMsg[0] = SIG_HASH;
        c.claimVerifier[1] = VERIFIER_65;
        c.claimKey[1] = KEY_A;
        c.claimMsg[1] = SIG_HASH;
        c.claimVerifier[2] = VERIFIER_65;
        c.claimKey[2] = KEY_B;
        c.claimMsg[2] = SIG_HASH;
        assertEq(_approvedScope(_deployClaim("mldsa65", KEY_A), c), 3);
        assertEq(_approvedScope(_deployClaim("mldsa87", KEY_A), c), 3);
        assertEq(_approvedScope(_deployClaim("mldsa65", KEY_B), c), 3);
        assertEq(_approvedScope(_deployClaim("mldsa65", keccak256("a third key")), c), 0);
    }

    /// The account makes exactly one HASCLAIM and one pass over the code: the executed path is the whole code, so the static price is the gas it uses.
    function test_executedPathIsTheWholeCodeAndItsGasIsTheCount() public {
        bytes memory code = _deployClaim("mldsa65", KEY_A);
        Ctx memory c = _ctx(3);
        _withClaim(c, VERIFIER_65, KEY_A, SIG_HASH);
        Out memory o = _run(code, c);
        assertEq(o.hasClaimCalls, 1);
        assertEq(o.ops, 13);
        assertEq(o.gas, _staticGas(code));
        assertEq(o.gas, 33);
        Out memory n = _run(_deployNoClaim(), _ctx(2));
        assertEq(n.hasClaimCalls, 0);
        assertEq(n.ops, 7);
        assertEq(n.gas, _staticGas(_deployNoClaim()));
        assertEq(n.gas, 14);
    }

    /// The no-claim account approves the scope the frame allows, with or without claims.
    function test_noClaimApprovesTheAllowedScope() public {
        bytes memory code = _deployNoClaim();
        for (uint256 allowed; allowed < 4; ++allowed) {
            Ctx memory c = _ctx(allowed);
            assertEq(_approvedScope(code, c), allowed);
            _withClaim(c, VERIFIER_65, KEY_B, keccak256("any"));
            assertEq(_approvedScope(code, c), allowed);
        }
    }

    /// The interpreter itself: it refuses a code that reads a parameter the account must not read, so the tests above cannot pass by running the wrong code.
    function test_interpreterRefusesOtherParameters() public view {
        Ctx memory c = _ctx(3);
        try this.run(hex"6001b05f5faa", c) {
            revert("TXPARAM 1 ran");
        } catch {}
        try this.run(hex"6007600ab0b35f5faa", c) {
            revert("FRAMEPARAM 7 ran");
        } catch {}
        try this.run(hex"6006600fb0b35f5faa", c) {
            revert("TXPARAM 0x0f ran");
        } catch {}
        try this.run(hex"60066009b35f5faa", c) {
            revert("a frame index out of range ran");
        } catch {}
    }

    function run(bytes memory code, Ctx memory c) external pure returns (Out memory) {
        return _run(code, c);
    }
}
