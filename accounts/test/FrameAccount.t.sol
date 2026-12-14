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
    // The SLH-DSA-SHA2-128s protocol verifier of rule set 2.
    uint16 internal constant VERIFIER_SLH = 0x7715;

    bytes32 internal constant KEY_A = keccak256("frame test account: key A");
    bytes32 internal constant KEY_B = keccak256("frame test account: key B");
    bytes32 internal constant SIG_HASH = keccak256("frame test account: a signature hash");

    string internal json;

    // Three factories, deployed in setUp so that each is cold when a test starts (an account created in the test's own transaction is warm).
    address[3] internal factories;

    function setUp() public {
        json = vm.readFile("test/vectors/frame-account.json");
        for (uint256 i; i < 3; ++i) {
            factories[i] = _create(_initcode("factory"));
        }
        callMeter = new CallMeter();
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

    /// A valid tail: three pushes and APPROVE, once, last. Each bad code below is its named opcode followed by this tail, so nothing but that opcode can make the checker refuse it.
    bytes internal constant TAIL = hex"5f5f5faa";

    /// The checker itself: it refuses a branch, a revert path, a stop, a state write and a self-destruct, which no EELS price would match. The tail alone passes, so each refusal below is the named opcode's.
    function test_straightLineCheckerRefusesTheRest() public view {
        this.straight(TAIL);
        bytes[11] memory bad = [
            bytes(hex"600256"), // JUMP
            hex"6001600257", // JUMPI
            hex"5b", // JUMPDEST
            hex"5f5ffd", // REVERT
            hex"5f5ff3", // RETURN
            hex"5f5f55", // SSTORE
            hex"5f54", // SLOAD
            hex"5fff", // SELFDESTRUCT
            hex"00", // STOP
            hex"5f5f5f5f5f5f5ff1", // CALL
            hex"5f5ffe" // INVALID
        ];
        for (uint256 i; i < bad.length; ++i) {
            try this.straight(abi.encodePacked(bad[i], TAIL)) {
                revert("the checker accepted bad code");
            } catch {}
        }
        // Not an opcode check: a byte after APPROVE, a second APPROVE, no APPROVE, and a push that runs past the end.
        try this.straight(abi.encodePacked(TAIL, hex"5f")) {
            revert("a byte after APPROVE was accepted");
        } catch {}
        try this.straight(abi.encodePacked(TAIL, TAIL)) {
            revert("two APPROVEs were accepted");
        } catch {}
        try this.straight(hex"5f5f5f") {
            revert("code with no APPROVE was accepted");
        } catch {}
        try this.straight(hex"7f00") {
            revert("a push past the end was accepted");
        } catch {}
    }

    /// Every opcode byte that is not a push, PUSH0, MUL or one of the four frame opcodes is refused in front of a valid tail: the checker accepts exactly that set, so a mutant that lets one more opcode through fails here.
    function test_straightLineCheckerAcceptsOnlyTheAllowedOpcodes() public view {
        for (uint256 op; op < 256; ++op) {
            bool allowed = op == 0x5f || op == 0x02 || op == TXPARAM || op == FRAMEPARAM || op == HASCLAIM || (op >= 0x60 && op <= 0x7f);
            if (op == APPROVE) continue; // the tail's own opcode: a second one is refused as a byte after APPROVE, above
            if (allowed) continue;
            try this.straight(abi.encodePacked(bytes1(uint8(op)), TAIL)) {
                revert(string.concat("opcode accepted: ", vm.toString(op)));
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

    // ---- the SLH-DSA-SHA2-128s account (slh128s, claims to 0x7715) ----

    function test_slh128sRuntimeIsTheExactBytes() public {
        bytes memory code = _deployClaim("slh128s", KEY_B);
        assertEq(code, _claimRuntime(VERIFIER_SLH, KEY_B));
        assertEq(code, abi.encodePacked(hex"6008b07f", KEY_B, hex"617715b46006600ab0b3025f5faa"));
        assertEq(code.length, 50);
        assertEq(_word(code, 4), KEY_B);
    }

    /// The account is the ML-DSA-87 account with the verifier's last byte 0x15 for 0x14 (and the ML-DSA-65 account's with 0x15 for 0x13), and nothing else differs.
    function test_slh128sDiffersFromTheMlDsaAccountsOnlyInTheVerifier() public {
        bytes memory s = _deployClaim("slh128s", KEY_A);
        bytes[2] memory others = [_deployClaim("mldsa87", KEY_A), _deployClaim("mldsa65", KEY_A)];
        uint8[2] memory last = [0x14, 0x13];
        for (uint256 k; k < 2; ++k) {
            assertEq(s.length, others[k].length);
            uint256 diffs;
            for (uint256 i; i < s.length; ++i) {
                if (s[i] != others[k][i]) {
                    ++diffs;
                    assertEq(i, 38);
                    assertEq(uint8(others[k][i]), last[k]);
                    assertEq(uint8(s[i]), 0x15);
                }
            }
            assertEq(diffs, 1);
        }
    }

    function test_slh128sCreationRefusesAWrongArgumentLength() public {
        bytes memory c = _initcode("slh128s");
        assertEq(_create(c), address(0), "no argument");
        assertEq(_create(abi.encodePacked(c, bytes31(KEY_A))), address(0), "31 bytes");
        assertEq(_create(abi.encodePacked(c, KEY_A, hex"00")), address(0), "33 bytes");
        assertTrue(_create(abi.encodePacked(c, KEY_A)) != address(0));
    }

    function test_slh128sCodeIsStraightLineAndItsGasIsTheCount() public {
        bytes memory code = _deployClaim("slh128s", KEY_A);
        _assertStraightLine(code);
        assertEq(_staticGas(code), 33);
        Ctx memory c = _ctx(3);
        _withClaim(c, VERIFIER_SLH, KEY_A, SIG_HASH);
        Out memory o = _run(code, c);
        assertEq(o.hasClaimCalls, 1);
        assertEq(o.ops, 13);
        assertEq(o.gas, 33);
    }

    /// A claim to 0x7715 that holds reaches APPROVE with the scope the frame allows, whatever it is (0 to 3).
    function test_slh128sClaimHoldsApprovesTheAllowedScope() public {
        bytes memory code = _deployClaim("slh128s", KEY_A);
        for (uint256 allowed; allowed < 4; ++allowed) {
            Ctx memory c = _ctx(allowed);
            _withClaim(c, VERIFIER_SLH, KEY_A, SIG_HASH);
            assertEq(_approvedScope(code, c), allowed);
        }
    }

    /// Each way a claim can differ in one operand gives scope 0: another key hash, another message, the other levels' verifiers (0x7713 and 0x7714), a verifier word with upper bits, and no claim; and the other levels' accounts do not take a claim to 0x7715.
    function test_slh128sNoMatchingClaimApprovesNothing() public {
        bytes memory code = _deployClaim("slh128s", KEY_A);
        for (uint256 allowed = 1; allowed < 4; ++allowed) {
            Ctx memory c = _ctx(allowed);
            _withClaim(c, VERIFIER_SLH, KEY_B, SIG_HASH);
            assertEq(_approvedScope(code, c), 0, "wrong key hash");
            _withClaim(c, VERIFIER_SLH, KEY_A, keccak256("another message"));
            assertEq(_approvedScope(code, c), 0, "another message");
            _withClaim(c, VERIFIER_65, KEY_A, SIG_HASH);
            assertEq(_approvedScope(code, c), 0, "the ML-DSA-65 verifier");
            _withClaim(c, VERIFIER_87, KEY_A, SIG_HASH);
            assertEq(_approvedScope(code, c), 0, "the ML-DSA-87 verifier");
            _withClaim(c, uint256(VERIFIER_SLH) | (uint256(1) << 160), KEY_A, SIG_HASH);
            assertEq(_approvedScope(code, c), 0, "a verifier word with upper bits");
            Ctx memory empty = _ctx(allowed);
            empty.claimVerifier = new uint256[](0);
            empty.claimKey = new bytes32[](0);
            empty.claimMsg = new bytes32[](0);
            assertEq(_approvedScope(code, empty), 0, "no claim");
            _withClaim(c, VERIFIER_SLH, KEY_A, SIG_HASH);
            assertEq(_approvedScope(_deployClaim("mldsa65", KEY_A), c), 0, "a claim to 0x7715, at the ML-DSA-65 account");
            assertEq(_approvedScope(_deployClaim("mldsa87", KEY_A), c), 0, "a claim to 0x7715, at the ML-DSA-87 account");
        }
    }

    /// The claim is found among the claims of the other levels, in any position.
    function test_slh128sClaimIsFoundAmongOthers() public {
        Ctx memory c = _ctx(3);
        c.claimVerifier = new uint256[](3);
        c.claimKey = new bytes32[](3);
        c.claimMsg = new bytes32[](3);
        c.claimVerifier[0] = VERIFIER_87;
        c.claimKey[0] = KEY_A;
        c.claimMsg[0] = SIG_HASH;
        c.claimVerifier[1] = VERIFIER_SLH;
        c.claimKey[1] = KEY_A;
        c.claimMsg[1] = SIG_HASH;
        c.claimVerifier[2] = VERIFIER_65;
        c.claimKey[2] = KEY_B;
        c.claimMsg[2] = SIG_HASH;
        assertEq(_approvedScope(_deployClaim("slh128s", KEY_A), c), 3);
        assertEq(_approvedScope(_deployClaim("slh128s", KEY_B), c), 0);
    }

    /// The creation is the claim accounts' creation: its gas, measured and counted, is the ML-DSA accounts'.
    function test_slh128sCreateGasIsTheClaimAccountsGas() public {
        meter = new Create2Meter();
        uint256 overhead = _overhead();
        bytes memory init = abi.encodePacked(_initcode("slh128s"), KEY_B);
        assertEq(init.length, 120);
        (uint256 used, address a) = _create2Gas(init, keccak256("slh128s"));
        assertEq(a.code, _claimRuntime(VERIFIER_SLH, KEY_B), "the creation did not deploy the account");
        assertEq(used - overhead, _counted(120, CTOR_CLAIM, 50));
        assertEq(used - overhead, 42_124);
    }

    // ---- the EELS Op form ----

    /// How EELS (execution-specs at fe2dd431, vm/opcodes.py `_stack_argument_to_bytecode`) renders a stack argument of an `Op` expression: an int as a push of its minimal width, and the int 0 as PUSH1 0x00, not PUSH0.
    function _eelsInt(uint256 v) internal pure returns (bytes memory) {
        if (v == 0) return hex"6000";
        uint256 n;
        for (uint256 t = v; t != 0; t >>= 8) ++n;
        bytes memory out = new bytes(n + 1);
        out[0] = bytes1(uint8(0x5f + n));
        for (uint256 i; i < n; ++i) {
            out[n - i] = bytes1(uint8(v >> (8 * i)));
        }
        return out;
    }

    /// `Op.PUSH0` and `Op.PUSH32[KEY]` as EELS renders them: PUSH0 as that opcode, PUSH32 at full width whatever the key's first bytes.
    function _push0() internal pure returns (bytes memory) {
        return hex"5f";
    }

    function _eelsPush32(bytes32 key) internal pure returns (bytes memory) {
        return abi.encodePacked(hex"7f", key);
    }

    /// Op.APPROVE(a, b, Op.MUL(Op.FRAMEPARAM(Op.TXPARAM(0x0a), 0x06), Op.HASCLAIM(V, KEY, Op.TXPARAM(0x08)))): each call pushes its arguments last first, so the first argument ends on top, then the opcode.
    function _eelsClaim(bytes memory a, bytes memory b, bytes memory key, uint256 verifier) internal pure returns (bytes memory) {
        bytes memory hasClaim = abi.encodePacked(_eelsInt(0x08), hex"b0", key, _eelsInt(verifier), hex"b4");
        bytes memory frameParam = abi.encodePacked(_eelsInt(0x06), _eelsInt(0x0a), hex"b0", hex"b3");
        bytes memory mul = abi.encodePacked(hasClaim, frameParam, hex"02");
        return abi.encodePacked(mul, b, a, hex"aa");
    }

    function _eelsNoClaim(bytes memory a, bytes memory b) internal pure returns (bytes memory) {
        return abi.encodePacked(_eelsInt(0x06), _eelsInt(0x0a), hex"b0", hex"b3", b, a, hex"aa");
    }

    /// The Op form the README gives, `Op.APPROVE(Op.PUSH0, Op.PUSH0, ..., Op.HASCLAIM(V, Op.PUSH32[KEY], ...))`, renders to exactly the reference bytes and prices at 33 and 14.
    function test_eelsOpFormRendersToTheReferenceBytes() public pure {
        bytes memory ref65 = _claimRuntime(VERIFIER_65, KEY_A);
        bytes memory ref87 = _claimRuntime(VERIFIER_87, KEY_B);
        assertEq(_eelsClaim(_push0(), _push0(), _eelsPush32(KEY_A), VERIFIER_65), ref65);
        assertEq(_eelsClaim(_push0(), _push0(), _eelsPush32(KEY_B), VERIFIER_87), ref87);
        assertEq(_eelsNoClaim(_push0(), _push0()), _noClaimRuntime());
        assertEq(_staticGas(_eelsClaim(_push0(), _push0(), _eelsPush32(KEY_A), VERIFIER_65)), 33);
        assertEq(_staticGas(_eelsNoClaim(_push0(), _push0())), 14);
    }

    /// The forms that differ, and why the README does not use them: literal 0 for the APPROVE arguments is PUSH1 0x00 (35 and 16 gas, 52 and 11 bytes), and a key hash given as an int loses a leading zero byte (PUSH31).
    function test_eelsOtherFormsDoNotRenderToTheReferenceBytes() public pure {
        bytes memory zeros = _eelsClaim(_eelsInt(0), _eelsInt(0), _eelsPush32(KEY_A), VERIFIER_65);
        assertTrue(keccak256(zeros) != keccak256(_claimRuntime(VERIFIER_65, KEY_A)));
        assertEq(_staticGas(zeros), 35);
        assertEq(zeros.length, 52);
        bytes memory zerosNoClaim = _eelsNoClaim(_eelsInt(0), _eelsInt(0));
        assertEq(_staticGas(zerosNoClaim), 16);
        assertEq(zerosNoClaim.length, 11);
        bytes32 leadingZero = bytes32(uint256(KEY_A) >> 8);
        bytes memory asInt = _eelsClaim(_push0(), _push0(), _eelsInt(uint256(leadingZero)), VERIFIER_65);
        assertEq(asInt.length, 49);
        assertEq(uint8(asInt[3]), 0x7e, "PUSH31");
        assertEq(_eelsClaim(_push0(), _push0(), _eelsPush32(leadingZero), VERIFIER_65).length, 50);
    }

    function _has(string memory hay, string memory needle) internal pure returns (bool) {
        bytes memory h = bytes(hay);
        bytes memory n = bytes(needle);
        if (n.length > h.length) return false;
        for (uint256 i; i + n.length <= h.length; ++i) {
            uint256 j;
            while (j < n.length && h[i + j] == n[j]) ++j;
            if (j == n.length) return true;
        }
        return false;
    }

    /// The README carries the two Op forms word for word, the rule on funding and the deploy frame's measured gas.
    function test_readmeStatesTheOpFormsTheFundingRuleAndTheDeployGas() public view {
        string memory readme = vm.readFile("README.md");
        assertTrue(
            _has(readme, "Op.APPROVE(Op.PUSH0, Op.PUSH0, Op.MUL(Op.FRAMEPARAM(Op.TXPARAM(0x0a), 0x06), Op.HASCLAIM(V, Op.PUSH32[KEY], Op.TXPARAM(0x08))))"),
            "claim Op form"
        );
        assertTrue(_has(readme, "Op.APPROVE(Op.PUSH0, Op.PUSH0, Op.FRAMEPARAM(Op.TXPARAM(0x0a), 0x06))"), "no-claim Op form");
        assertTrue(_has(readme, "funded at its address before it is deployed"), "funding rule");
        assertTrue(_has(readme, "42,124"), "claim creation gas");
        assertTrue(_has(readme, "33,852"), "no-claim creation gas");
        assertTrue(_has(readme, "44,790"), "claim deploy frame gas");
        assertTrue(_has(readme, "36,500"), "no-claim deploy frame gas");
        assertTrue(_has(readme, "frame_data_cost"), "the frame's data is charged in the intrinsic cost");
        assertTrue(_has(readme, "44,940"), "claim deploy frame minimum limit");
        assertTrue(_has(readme, "36,519"), "no-claim deploy frame minimum limit");
        assertTrue(_has(readme, "EIP-150"), "the reason for the minimum limit");
        assertTrue(_has(readme, "limits.execution"), "the limit the minimum is for");
        assertTrue(_has(readme, "returns 0 and the deploy frame still succeeds"), "what a limit below the minimum does");
        assertFalse(_has(readme, "a short proof or the other level's proof approve nothing"), "a short proof fails its own proof frame");
        assertTrue(_has(readme, "a short proof fails its own proof frame, so the transaction is invalid before the account runs"), "short proof");
        assertFalse(_has(readme, "or a call from another contract, where `ADDRESS` is not the resolved target) reverts, because `APPROVE` is given scope 0"), "the old reason for a call from another contract");
        assertTrue(_has(readme, "the code reads the allowed scope of the transaction frame that runs it, and that scope can be nonzero"), "a call from another contract: the scope can be nonzero");
        assertTrue(_has(readme, "`APPROVE` reverts there because `ADDRESS` is not the resolved target"), "a call from another contract: why it reverts");
        assertFalse(_has(readme, "estimate"), "an estimate cited");
        assertFalse(_has(readme, "58,000"), "an unmeasured remainder");
        assertFalse(_has(readme, "100 or 2,600"), "the factory is always cold");
        assertFalse(_has(readme, "inside a frame transaction a call to the account reverts"), "the old account of the code outside a VERIFY frame");
        assertTrue(_has(readme, "A DEFAULT or SENDER frame to the account that carries a scope runs `APPROVE` as a VERIFY frame does"), "scope on DEFAULT and SENDER frames");
    }

    // ---- the deploy frame: what CREATE2 of the account costs, measured in forge ----

    Create2Meter internal meter;

    /// The CREATE2 instruction's own gas. The meter's GAS reads and argument moves add a constant, found by a CREATE2 of empty initcode, which costs exactly 32,000.
    function _create2Gas(bytes memory init, bytes32 salt) internal returns (uint256 used, address a) {
        (used, a) = meter.meter(init, salt);
    }

    function _overhead() internal returns (uint256) {
        (uint256 used,) = _create2Gas("", keccak256("calibration"));
        assertTrue(used >= 32_000 && used < 32_100, "the calibration is off");
        return used - 32_000;
    }

    /// The part of the creation that does not depend on the factory: CREATE2 32,000, hashing 6 per word of the initcode, EIP-3860's 2 per word, the constructor run, and the code deposit 200 per byte of runtime code.
    function _counted(uint256 initLen, uint256 ctor, uint256 runtimeLen) internal pure returns (uint256) {
        uint256 words = (initLen + 31) / 32;
        return 32_000 + 6 * words + 2 * words + ctor + 200 * runtimeLen;
    }

    /// The claim account's constructor, opcode by opcode: PUSH1 3, PUSH1 3, ADD 3, CODESIZE 2, EQ 3, PUSH1 3, JUMPI 10, JUMPDEST 1; PUSH1 3, PUSH1 3, PUSH0 2, CODECOPY (3 + 6 for two words + 6 for memory to 50 bytes); PUSH1 3, PUSH1 3, PUSH1 3, CODECOPY (3 + 3 for one word + 9 for memory from 2 words to 5); PUSH1 3, MLOAD 3, PUSH1 3, MSTORE 3; PUSH1 3, PUSH0 2, RETURN 0.
    uint256 internal constant CTOR_CLAIM = (3 + 3 + 3 + 2 + 3 + 3 + 10 + 1) + (3 + 3 + 2 + (3 + 6 + 6)) + (3 + 3 + 3 + (3 + 3 + 9)) + (3 + 3 + 3 + 3) + (3 + 2 + 0);

    /// The no-claim account's: PUSH1 3, CODESIZE 2, EQ 3, PUSH1 3, JUMPI 10, JUMPDEST 1; PUSH1 3, PUSH1 3, PUSH0 2, CODECOPY (3 + 3 for one word + 3 for memory to 9 bytes); PUSH1 3, PUSH0 2, RETURN 0.
    uint256 internal constant CTOR_NOCLAIM = (3 + 2 + 3 + 3 + 10 + 1) + (3 + 3 + 2 + (3 + 3 + 3)) + (3 + 2 + 0);

    function test_createGasOfTheClaimAccountsIsMeasuredAndCounted() public {
        meter = new Create2Meter();
        uint256 overhead = _overhead();
        bytes memory init65 = abi.encodePacked(_initcode("mldsa65"), KEY_A);
        bytes memory init87 = abi.encodePacked(_initcode("mldsa87"), KEY_B);
        assertEq(init65.length, 120);
        uint256 counted = _counted(120, CTOR_CLAIM, 50);
        assertEq(CTOR_CLAIM, 92);
        assertEq(counted, 42_124);
        (uint256 used65, address a65) = _create2Gas(init65, keccak256("65"));
        (uint256 used87, address a87) = _create2Gas(init87, keccak256("87"));
        assertEq(a65.code, _claimRuntime(VERIFIER_65, KEY_A), "the creation did not deploy the account");
        assertEq(a87.code, _claimRuntime(VERIFIER_87, KEY_B));
        assertEq(used65 - overhead, counted, "measured, level 65");
        assertEq(used87 - overhead, counted, "measured, level 87");
    }

    function test_createGasOfTheNoClaimAccountIsMeasuredAndCounted() public {
        meter = new Create2Meter();
        uint256 overhead = _overhead();
        bytes memory init = _initcode("noclaim");
        assertEq(init.length, 31);
        uint256 counted = _counted(31, CTOR_NOCLAIM, 9);
        assertEq(CTOR_NOCLAIM, 44);
        assertEq(counted, 33_852);
        (uint256 used, address a) = _create2Gas(init, keccak256("no claim"));
        assertEq(a.code, _noClaimRuntime());
        assertEq(used - overhead, counted, "measured, no claim");
    }

    // ---- the CREATE2 factory the deploy frame calls ----

    /// The factory's runtime code, assembled by hand: salt = calldata[0:32], initcode = calldata[32:]; it CREATE2s the initcode with the salt and returns the address (0 if the creation failed).
    function _factoryRuntime() internal pure returns (bytes memory) {
        return abi.encodePacked(
            hex"6020", hex"36", hex"03", // size = CALLDATASIZE - 32
            hex"80", hex"6020", hex"5f", hex"37", // CALLDATACOPY(0, 32, size)
            hex"5f", hex"35", hex"90", // salt = CALLDATALOAD(0), under size
            hex"5f", hex"80", hex"f5", // CREATE2(0, 0, size, salt)
            hex"5f", hex"52", // MSTORE(0, address)
            hex"6020", hex"5f", hex"f3" // RETURN(0, 32)
        );
    }

    function _deployFactory() internal returns (address f) {
        f = _create(_initcode("factory"));
        assertTrue(f != address(0), "the factory creation reverted");
    }

    function test_factoryRuntimeIsTheExactBytes() public {
        address f = _deployFactory();
        assertEq(f.code, _factoryRuntime());
        assertEq(f.code.length, 21);
    }

    function _create2Address(address f, bytes32 salt, bytes memory init) internal pure returns (address) {
        return address(uint160(uint256(keccak256(abi.encodePacked(bytes1(0xff), f, salt, keccak256(init))))));
    }

    /// The deploy frame's call: salt, then the creation code (with the key hash for a claim account). The factory returns the address CREATE2 gave.
    function test_factoryDeploysEachAccountAtItsCreate2Address() public {
        address f = _deployFactory();
        bytes[3] memory inits = [
            abi.encodePacked(_initcode("mldsa65"), KEY_A),
            abi.encodePacked(_initcode("mldsa87"), KEY_B),
            _initcode("noclaim")
        ];
        bytes[3] memory runtimes = [_claimRuntime(VERIFIER_65, KEY_A), _claimRuntime(VERIFIER_87, KEY_B), _noClaimRuntime()];
        for (uint256 i; i < 3; ++i) {
            bytes32 salt = keccak256(abi.encode("salt", i));
            (bool ok, bytes memory ret) = f.call(abi.encodePacked(salt, inits[i]));
            assertTrue(ok);
            assertEq(ret.length, 32);
            address a = abi.decode(ret, (address));
            assertEq(a, _create2Address(f, salt, inits[i]), "the address");
            assertEq(a.code, runtimes[i], "the account");
        }
    }

    /// A creation that fails (a claim account with no key hash) gives address 0 and does not revert: the factory has no branch.
    function test_factoryReturnsZeroWhenTheCreationFails() public {
        address f = _deployFactory();
        (bool ok, bytes memory ret) = f.call(abi.encodePacked(bytes32(uint256(1)), _initcode("mldsa65")));
        assertTrue(ok);
        assertEq(abi.decode(ret, (address)), address(0));
    }

    /// The factory is called by a deploy frame, so every opcode must pass EIP-8141's validation trace rules: no storage, no GAS, none of the banned opcodes, no jump. Pushes, DUP1, SWAP1, SUB, the three calldata opcodes, MSTORE, CREATE2 once, and RETURN last.
    function _assertDeployFrameRules(bytes memory code) internal pure {
        uint256 pc;
        uint256 creates;
        while (pc < code.length) {
            uint8 op = uint8(code[pc]);
            ++pc;
            if (op == 0x5f || op == 0x80 || op == 0x90 || op == 0x03 || op == 0x35 || op == 0x36 || op == 0x37 || op == 0x52) {
                // allowed
            } else if (op >= 0x60 && op <= 0x7f) {
                pc += op - 0x5f;
            } else if (op == 0xf5) {
                ++creates;
            } else if (op == 0xf3) {
                require(pc == code.length, "bytes after RETURN");
            } else {
                revert("an opcode the deploy frame's trace rules or the factory's shape do not allow");
            }
        }
        require(pc == code.length, "a push runs past the end");
        require(creates == 1, "not exactly one CREATE2");
        require(uint8(code[code.length - 1]) == 0xf3, "does not end in RETURN");
    }

    function check(bytes memory code) external pure {
        _assertDeployFrameRules(code);
    }

    function test_factoryCodeKeepsTheDeployFrameTraceRules() public {
        this.check(_deployFactory().code);
        this.check(_factoryRuntime());
    }

    /// Each banned opcode of EIP-8141's list, and GAS, SLOAD, SSTORE and the jumps, in front of the factory's own code: only that opcode can cause the refusal.
    function test_deployFrameCheckerRefusesTheBannedOpcodes() public view {
        bytes memory good = _factoryRuntime();
        this.check(good);
        uint8[24] memory banned = [
            0x3a, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x48, 0x4a, 0x4b, 0x5a, 0xf0, 0xf6, 0xfe, 0xff, 0x31,
            0x47, 0x55, 0x54, 0x56, 0x57, 0x5b, 0xfd, 0x00
        ];
        for (uint256 i; i < banned.length; ++i) {
            try this.check(abi.encodePacked(bytes1(banned[i]), good)) {
                revert(string.concat("accepted: ", vm.toString(uint256(banned[i]))));
            } catch {}
        }
        // A second CREATE2, a byte after RETURN, no CREATE2 and a push past the end.
        try this.check(abi.encodePacked(hex"f5", good)) { revert("two CREATE2s"); } catch {}
        try this.check(abi.encodePacked(good, hex"5f")) { revert("a byte after RETURN"); } catch {}
        try this.check(hex"5f5ff3") { revert("no CREATE2"); } catch {}
        try this.check(hex"7f00") { revert("a push past the end"); } catch {}
    }

    /// Of the 256 opcode bytes (pushes aside), the checker accepts in front of the factory's code exactly the allowed ones that may repeat.
    function test_deployFrameCheckerAcceptsOnlyTheAllowedOpcodes() public view {
        bytes memory good = _factoryRuntime();
        for (uint256 op; op < 256; ++op) {
            if (op >= 0x60 && op <= 0x7f) continue; // a push takes the next byte as its data
            bool allowed = op == 0x5f || op == 0x80 || op == 0x90 || op == 0x03 || op == 0x35 || op == 0x36 || op == 0x37 || op == 0x52;
            bool accepted;
            try this.check(abi.encodePacked(bytes1(uint8(op)), good)) {
                accepted = true;
            } catch {}
            assertEq(accepted, allowed, string.concat("opcode ", vm.toString(op)));
        }
    }

    // ---- the whole deploy frame, measured in forge ----

    uint256 internal constant COLD_ACCESS = 2_600;

    /// The factory's own code, opcode by opcode, apart from CREATE2 (counted above) and the CALLDATACOPY's per-word part: PUSH1 3, CALLDATASIZE 2, SUB 3, DUP1 3, PUSH1 3, PUSH0 2, CALLDATACOPY 3; PUSH0 2, CALLDATALOAD 3, SWAP1 3; PUSH0 2, DUP1 3; PUSH0 2, MSTORE 3 (memory is already 32 bytes); PUSH1 3, PUSH0 2, RETURN 0.
    uint256 internal constant FACTORY_FIXED = (3 + 2 + 3 + 3 + 3 + 2 + 3) + (2 + 3 + 3) + (2 + 3) + (2 + 3) + (3 + 2 + 0);

    /// CALLDATACOPY of the initcode: 3 per word copied, and 3 per word of memory expansion (no quadratic term below 724 words).
    function _factoryGas(uint256 initLen) internal pure returns (uint256) {
        uint256 words = (initLen + 31) / 32;
        return FACTORY_FIXED + 3 * words + 3 * words;
    }

    CallMeter internal callMeter;
    uint256 internal emptyCount;

    /// The call's gas as seen by the caller, minus what a call to an address with no code costs beyond the cold access (the GAS reads and argument pushes).
    function _callOverhead(uint256 len) internal returns (uint256) {
        address empty = address(uint160(0xe0e0e0 + ++emptyCount)); // a fresh address each time, cold
        (uint256 used,) = callMeter.meter(empty, new bytes(len));
        assertTrue(used >= COLD_ACCESS && used < COLD_ACCESS + 100, "the calibration is off");
        return used - COLD_ACCESS;
    }

    function _deployFrame(address f, bytes memory init, bytes32 salt) internal returns (uint256 used, address a) {
        bytes memory data = abi.encodePacked(salt, init);
        bytes32 ret;
        (used, ret) = callMeter.meter(f, data);
        a = address(uint160(uint256(ret)));
        used -= _callOverhead(data.length);
    }

    /// The deploy frame's whole execution gas: the factory's entry access (cold, 2,600: only proof frames, with their own access sets, and an expiry frame come before the deploy frame), the factory's code, and the creation. The frame's data is charged in the transaction's intrinsic cost, not here.
    function test_deployFrameGasIsMeasuredAndCounted() public {
        bytes32 salt = keccak256("frame");
        bytes memory init65 = abi.encodePacked(_initcode("mldsa65"), KEY_A);
        bytes memory init87 = abi.encodePacked(_initcode("mldsa87"), KEY_B);
        bytes memory initNo = _initcode("noclaim");
        assertEq(FACTORY_FIXED, 42);
        assertEq(_factoryGas(120), 66);
        assertEq(_factoryGas(31), 48);
        uint256 claim = COLD_ACCESS + _factoryGas(120) + _counted(120, CTOR_CLAIM, 50);
        uint256 noClaim = COLD_ACCESS + _factoryGas(31) + _counted(31, CTOR_NOCLAIM, 9);
        assertEq(claim, 44_790);
        assertEq(noClaim, 36_500);
        (uint256 u65, address a65) = _deployFrame(factories[0], init65, salt);
        assertTrue(a65.code.length == 50, "the account was not created");
        (uint256 u87, address a87) = _deployFrame(factories[1], init87, salt);
        assertTrue(a87.code.length == 50, "the account was not created");
        (uint256 uNo, address aNo) = _deployFrame(factories[2], initNo, salt);
        assertTrue(aNo.code.length == 9, "the account was not created");
        assertEq(u65, claim, "measured, level 65");
        assertEq(u87, claim, "measured, level 87");
        assertEq(uNo, noClaim, "measured, no claim");
    }

    // ---- the deploy frame's minimum limit: CREATE2 passes on all but 1/64 of the gas left (EIP-150) ----

    /// The deploy frame's limits.execution has to be at least the gas the frame uses plus the 1/64 that CREATE2 keeps back from the constructor and the code deposit: 44,940 (claim) and 36,519 (no claim). The factory runs with the limit less its entry access (2,600).
    uint256 internal constant MIN_LIMIT_CLAIM = 44_940;
    uint256 internal constant MIN_LIMIT_NOCLAIM = 36_519;

    function _callWithGas(address f, bytes memory data, uint256 g) internal returns (address a, bool ok) {
        bytes memory ret;
        (ok, ret) = f.call{gas: g}(data);
        a = ok && ret.length == 32 ? abi.decode(ret, (address)) : address(0);
    }

    function _minimumLimit(bytes memory init, bytes memory runtime, uint256 limit, uint256 factoryIdx) internal {
        bytes32 salt = keccak256("minimum limit");
        bytes memory data = abi.encodePacked(salt, init);
        uint256 g = limit - COLD_ACCESS;
        // The limit itself: the account is deployed at its CREATE2 address.
        (address a, bool ok) = _callWithGas(factories[factoryIdx], data, g);
        assertTrue(ok, "the factory call failed at the minimum limit");
        assertEq(a, _create2Address(factories[factoryIdx], salt, init), "no account at the minimum limit");
        assertEq(a.code, runtime, "the account's code at the minimum limit");
        // One gas less: the creation fails, the factory returns address 0 and does not revert, nothing is deployed.
        address f2 = _create(_initcode("factory"));
        (address b, bool ok2) = _callWithGas(f2, data, g - 1);
        assertTrue(ok2, "the factory reverted below the minimum limit");
        assertEq(b, address(0), "an account was created one gas below the minimum limit");
        assertEq(_create2Address(f2, salt, init).code.length, 0, "code at the address one gas below the minimum limit");
    }

    function test_deployFrameMinimumLimitOfTheClaimAccount() public {
        assertEq(MIN_LIMIT_CLAIM - COLD_ACCESS, 42_340);
        _minimumLimit(abi.encodePacked(_initcode("mldsa65"), KEY_A), _claimRuntime(VERIFIER_65, KEY_A), MIN_LIMIT_CLAIM, 0);
    }

    function test_deployFrameMinimumLimitOfTheNoClaimAccount() public {
        assertEq(MIN_LIMIT_NOCLAIM - COLD_ACCESS, 33_919);
        _minimumLimit(_initcode("noclaim"), _noClaimRuntime(), MIN_LIMIT_NOCLAIM, 2);
    }

    /// The gas the frame uses is not a limit that works: with 44,790 and 36,500 the creation fails with address 0 and the factory does not revert (the deploy frame succeeds with no code at the address).
    function test_theGasUsedIsNotAWorkingLimit() public {
        bytes memory init65 = abi.encodePacked(_initcode("mldsa65"), KEY_A);
        (address a, bool ok) = _callWithGas(factories[1], abi.encodePacked(keccak256("used"), init65), 44_790 - COLD_ACCESS);
        assertTrue(ok);
        assertEq(a, address(0), "claim: created at the gas used");
        (address b, bool ok2) = _callWithGas(factories[2], abi.encodePacked(keccak256("used"), _initcode("noclaim")), 36_500 - COLD_ACCESS);
        assertTrue(ok2);
        assertEq(b, address(0), "no claim: created at the gas used");
    }

    // ---- the account's constructor runs in the deploy frame too: its executed path has no banned opcode ----

    /// Follows the constructor from byte 0: a push sets the jump target, a JUMPI is taken (the creation argument has the right length), RETURN ends it. Bytes never reached (the INVALID after RETURN, the REVERT on the refusing branch) are not on the path.
    function _executedPath(bytes memory code) internal pure returns (uint8[] memory path) {
        uint8[] memory tmp = new uint8[](code.length);
        uint256 n;
        uint256 pc;
        uint256 target;
        while (true) {
            require(pc < code.length, "the path runs off the end");
            uint8 op = uint8(code[pc]);
            tmp[n++] = op;
            require(n <= code.length, "a loop");
            if (op >= 0x60 && op <= 0x7f) {
                uint256 len = op - 0x5f;
                target = 0;
                for (uint256 i; i < len; ++i) target = (target << 8) | uint8(code[pc + 1 + i]);
                pc += 1 + len;
            } else if (op == 0x57) {
                pc = target;
                require(uint8(code[pc]) == 0x5b, "a jump to a byte that is not a JUMPDEST");
            } else if (op == 0xf3) {
                break;
            } else {
                ++pc;
            }
        }
        path = new uint8[](n);
        for (uint256 i; i < n; ++i) path[i] = tmp[i];
    }

    function _isBannedInDeployFrame(uint8 op) internal pure returns (bool) {
        // EIP-8141's banned list, GAS, the storage opcodes, the account reads, creation, calls, INVALID, REVERT and SELFDESTRUCT.
        uint8[27] memory banned = [
            0x3a, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x48, 0x4a, 0x4b, 0x5a, 0xf0, 0xf5, 0xf6, 0xfe, 0xff, 0x31,
            0x47, 0x55, 0x54, 0xf1, 0xf2, 0xf4, 0xfa, 0xfd, 0x3b, 0x3f
        ];
        for (uint256 i; i < banned.length; ++i) {
            if (banned[i] == op) return true;
        }
        return false;
    }

    function test_constructorsExecutedPathHasNoBannedOpcode() public view {
        bytes[3] memory inits = [_initcode("mldsa65"), _initcode("mldsa87"), _initcode("noclaim")];
        uint256[3] memory runtimeLens = [uint256(50), 50, 9];
        for (uint256 k; k < 3; ++k) {
            // The creation code in the vector file is the constructor, then the runtime code; the claim accounts take the key hash after it.
            bytes memory ctorAndRuntime = inits[k];
            uint8[] memory path = _executedPath(ctorAndRuntime);
            assertEq(path[path.length - 1], 0xf3, "the path does not end in RETURN");
            bool jumped;
            for (uint256 i; i < path.length; ++i) {
                assertFalse(_isBannedInDeployFrame(path[i]), string.concat("a banned opcode on the executed path: ", vm.toString(uint256(path[i]))));
                if (path[i] == 0x57) jumped = true;
            }
            assertTrue(jumped, "the length check's jump is on the path");
            // The INVALID byte after RETURN is not on the path, and nothing but the runtime code follows it.
            uint256 ret = ctorAndRuntime.length - runtimeLens[k] - 1;
            assertEq(uint8(ctorAndRuntime[ret]), 0xfe, "the byte before the runtime code");
            assertEq(uint8(ctorAndRuntime[ret - 1]), 0xf3, "RETURN before it");
        }
    }

    /// The check sees a banned opcode that is on the path: a GAS read placed right after the no-claim constructor's JUMPDEST (byte 10).
    function test_constructorPathCheckSeesABannedOpcode() public view {
        bytes memory init = _initcode("noclaim");
        assertEq(uint8(init[10]), 0x5b, "the JUMPDEST");
        bytes memory bad = new bytes(init.length + 1);
        for (uint256 i; i < bad.length; ++i) {
            bad[i] = i <= 10 ? init[i] : (i == 11 ? bytes1(0x5a) : init[i - 1]);
        }
        uint8[] memory path = _executedPath(bad);
        bool found;
        for (uint256 i; i < path.length; ++i) {
            if (_isBannedInDeployFrame(path[i])) found = true;
        }
        assertTrue(found, "the check did not see GAS");
    }
}

/// A harness for the creation's gas: a CREATE2 between two GAS reads.
contract Create2Meter {
    function meter(bytes calldata init, bytes32 salt) external returns (uint256 used, address a) {
        assembly {
            let p := mload(0x40)
            calldatacopy(p, init.offset, init.length)
            let n := init.length
            let g0 := gas()
            a := create2(0, p, n, salt)
            let g1 := gas()
            used := sub(g0, g1)
        }
    }
}

/// A harness for a call's gas: the CALL between two GAS reads, in memory that is already expanded.
contract CallMeter {
    function meter(address target, bytes calldata data) external returns (uint256 used, bytes32 ret) {
        assembly {
            let p := mload(0x40)
            calldatacopy(p, data.offset, data.length)
            mstore(add(p, 0x1e0), 0)
            let g0 := gas()
            let ok := call(gas(), target, 0, p, data.length, add(p, 0x100), 0x20)
            let g1 := gas()
            if iszero(ok) { revert(0, 0) }
            used := sub(g0, g1)
            ret := mload(add(p, 0x100))
        }
    }
}
