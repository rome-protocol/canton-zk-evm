// SPDX-License-Identifier: Apache-2.0
pragma solidity ^0.8.28;

import {Test} from "forge-std/Test.sol";

/// The user account of frame transactions (accounts/direct/DirectAccount.yul): its creation, its runtime on every input it branches on, its transfers, its opcodes, its deploy frame and its address vectors
/// (test/vectors/direct-account.json). Forge cannot run the frame opcodes, so a small interpreter below runs the account's real bytes with the opcode numbers and stack orders of EIP-8141 at d44d2fd4.
contract DirectAccountTest is Test {
    uint8 internal constant APPROVE = 0xaa;
    uint8 internal constant TXPARAM = 0xb0;
    uint8 internal constant FRAMEPARAM = 0xb3;
    uint8 internal constant HASCLAIM = 0xb4;
    uint256 internal constant TX_SIG_HASH = 0x08;
    uint256 internal constant TX_CURRENT_FRAME_INDEX = 0x0a;
    uint256 internal constant FRAME_MODE = 0x02;
    uint256 internal constant FRAME_ALLOWED_SCOPE = 0x06;
    uint256 internal constant MODE_VERIFY = 1;
    uint256 internal constant ENTRY_POINT = 0xaa;
    address internal constant DEPLOYER = 0x4e59b44847b379578588920cA78FbF26c0B4956C;
    uint256 internal constant COLD_ACCESS = 2_600;
    uint256 internal constant V_OFFSET = 61;
    uint256 internal constant KEY_OFFSET = 28;
    uint256 internal constant RUNTIME_LEN = 102;

    string internal json;
    bytes internal creation;
    uint256 internal deployerCount;

    function setUp() public {
        json = vm.readFile("test/vectors/direct-account.json");
        creation = vm.parseJsonBytes(json, ".creation");
    }

    // ---- the vector file ----

    function _levelName(uint256 i) internal pure returns (string memory) {
        return i == 0 ? "mldsa65" : "mldsa87";
    }

    function _verifier(string memory level) internal view returns (uint160) {
        return uint160(vm.parseJsonAddress(json, string.concat(".levels.", level, ".verifier")));
    }

    function _levelInit(string memory level) internal view returns (bytes memory) {
        return vm.parseJsonBytes(json, string.concat(".levels.", level, ".initcode"));
    }

    function _template(string memory level) internal view returns (bytes memory) {
        return vm.parseJsonBytes(json, string.concat(".levels.", level, ".template"));
    }

    function _accountKey(uint256 i, string memory field) internal pure returns (string memory) {
        return string.concat(".accounts[", vm.toString(i), "].", field);
    }

    function _accountLevel(uint256 i) internal view returns (string memory) {
        return vm.parseJsonString(json, _accountKey(i, "level"));
    }

    function _accountInit(uint256 i) internal view returns (bytes memory) {
        return vm.parseJsonBytes(json, _accountKey(i, "initcode"));
    }

    function _accountKeyHash(uint256 i) internal view returns (bytes32) {
        return vm.parseJsonBytes32(json, _accountKey(i, "keyHash"));
    }

    function _transferGas() internal view returns (uint256) {
        return vm.parseJsonUint(json, ".transferGas");
    }

    function _deployLimit() internal view returns (uint256) {
        return vm.parseJsonUint(json, ".deployLimit");
    }

    uint256 internal constant ACCOUNTS = 6; // three seeds at each of the two levels

    // ---- creating ----

    function _create(bytes memory init) internal returns (address a) {
        assembly {
            a := create(0, add(init, 32), mload(init))
        }
    }

    function _newAccount(string memory level, bytes32 key) internal returns (address a) {
        a = _create(abi.encodePacked(_levelInit(level), key));
        assertTrue(a != address(0), "the creation reverted");
    }

    /// The standard deployer's bytes from the vector file, put at a fresh address each time (a deployer that created an account at salt 0 cannot create it again).
    function _freshDeployer() internal returns (address d) {
        d = address(uint160(0xd0d0d0 + ++deployerCount));
        vm.etch(d, vm.parseJsonBytes(json, ".deployer.runtime"));
    }

    /// The deploy frame's call: 32 zero bytes (the salt), then the creation code. `ok` is false when the deployer reverted (it does when the creation fails).
    function _deployWithGas(address d, bytes memory init, uint256 gasLimit) internal returns (bool ok, address created) {
        bytes memory ret;
        (ok, ret) = d.call{gas: gasLimit}(abi.encodePacked(bytes32(0), init));
        if (ok) {
            assertEq(ret.length, 20, "the deployer returns the address");
            created = address(bytes20(ret));
        }
    }

    // ---- T-len: the creation takes exactly V and KEY ----

    function test_creationRefusesAnyOtherArgumentLength() public {
        bytes32 key = keccak256("key");
        for (uint256 i; i < 2; ++i) {
            bytes memory v = abi.encodePacked(bytes20(uint160(_verifier(_levelName(i)))));
            assertEq(_create(creation), address(0), "no arguments");
            assertEq(_create(abi.encodePacked(creation, v)), address(0), "V alone");
            assertEq(_create(abi.encodePacked(creation, v, bytes31(key))), address(0), "51 bytes");
            assertEq(_create(abi.encodePacked(creation, v, key, hex"00")), address(0), "53 bytes");
            assertEq(_create(abi.encodePacked(creation, v, key, key)), address(0), "84 bytes");
            assertTrue(_create(abi.encodePacked(creation, v, key)) != address(0), "52 bytes");
        }
    }

    // ---- T-table: the real runtime on every input it branches on ----

    struct Ctx {
        uint256 caller;
        uint256 dataSize;
        uint256 current; // TXPARAM(0x0a)
        uint256[] mode; // FRAMEPARAM(i, 0x02) of each frame
        uint256[] allowed; // FRAMEPARAM(i, 0x06) of each frame
        bytes32 sigHash; // TXPARAM(0x08)
        uint256[] claimVerifier; // the claims of the proof frames, whole words
        bytes32[] claimKey;
        bytes32[] claimMsg;
    }

    enum End {
        Stop,
        Revert,
        Approve
    }

    struct Out {
        End end;
        uint256 scope;
        uint256 offset;
        uint256 length;
        uint256 gas;
    }

    /// Runs the code as the EVM does, with the opcodes this account's code has and no others. The stack orders are EIP-8141's: APPROVE offset, length, scope; TXPARAM param; FRAMEPARAM frameIndex then param; HASCLAIM verifier, key, msg; each first operand on top.
    /// It refuses a TXPARAM other than 0x08 and 0x0a, a FRAMEPARAM other than 0x02 and 0x06, and any opcode it does not model.
    function _run(bytes memory code, Ctx memory c) internal pure returns (Out memory o) {
        uint256[16] memory st;
        uint256 sp;
        uint256 pc;
        bool done;
        for (uint256 steps; !done; ++steps) {
            require(steps < 100 && pc < code.length, "the code does not end");
            uint8 op = uint8(code[pc]);
            ++pc;
            if (op == 0x00) {
                o.end = End.Stop;
                done = true;
            } else if (op == 0x02) {
                require(sp >= 2, "stack underflow at MUL");
                uint256 a = st[--sp];
                uint256 b = st[--sp];
                st[sp++] = a * b;
                o.gas += 5;
            } else if (op == 0x03) {
                require(sp >= 2, "stack underflow at SUB");
                uint256 a = st[--sp];
                uint256 b = st[--sp];
                unchecked {
                    st[sp++] = a - b;
                }
                o.gas += 3;
            } else if (op == 0x14) {
                require(sp >= 2, "stack underflow at EQ");
                st[sp - 2] = st[sp - 1] == st[sp - 2] ? 1 : 0;
                --sp;
                o.gas += 3;
            } else if (op == 0x15) {
                require(sp >= 1, "stack underflow at ISZERO");
                st[sp - 1] = st[sp - 1] == 0 ? 1 : 0;
                o.gas += 3;
            } else if (op == 0x33) {
                st[sp++] = c.caller;
                o.gas += 2;
            } else if (op == 0x36) {
                st[sp++] = c.dataSize;
                o.gas += 2;
            } else if (op == 0x50) {
                require(sp >= 1, "stack underflow at POP");
                --sp;
                o.gas += 2;
            } else if (op == 0x57) {
                require(sp >= 2, "stack underflow at JUMPI");
                uint256 dest = st[--sp]; // the destination on top
                uint256 cond = st[--sp];
                if (cond != 0) {
                    require(dest < code.length && uint8(code[dest]) == 0x5b, "a jump to a byte that is not a JUMPDEST");
                    pc = dest;
                }
                o.gas += 10;
            } else if (op == 0x5b) {
                o.gas += 1;
            } else if (op == 0x5f) {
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
            } else if (op == 0x82) {
                require(sp >= 3, "stack underflow at DUP3");
                st[sp] = st[sp - 3];
                ++sp;
                o.gas += 3;
            } else if (op == 0xfd) {
                require(sp >= 2, "stack underflow at REVERT");
                sp -= 2;
                o.end = End.Revert;
                done = true;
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
                if (p == FRAME_MODE) st[sp++] = c.mode[index];
                else if (p == FRAME_ALLOWED_SCOPE) st[sp++] = c.allowed[index];
                else revert("FRAMEPARAM: a parameter this account must not read");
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
                o.gas += 3;
            } else if (op == APPROVE) {
                require(sp >= 3, "stack underflow at APPROVE");
                o.offset = st[--sp]; // offset on top
                o.length = st[--sp];
                o.scope = st[--sp];
                o.end = End.Approve;
                done = true;
            } else {
                revert("opcode the interpreter does not run");
            }
        }
    }

    function run(bytes memory code, Ctx memory c) external pure returns (Out memory) {
        return _run(code, c);
    }

    bytes32 internal constant KEY = keccak256("direct account: the key");
    bytes32 internal constant OTHER_KEY = keccak256("direct account: another key");
    bytes32 internal constant SIG_HASH = keccak256("direct account: a signature hash");

    /// Frame 3 of four runs; the other frames' modes and allowed scopes differ from it, so a wrong frame index is caught.
    function _ctx(uint256 caller, uint256 dataSize, uint256 mode, uint256 allowed) internal pure returns (Ctx memory c) {
        c.caller = caller;
        c.dataSize = dataSize;
        c.current = 3;
        c.mode = new uint256[](4);
        c.allowed = new uint256[](4);
        for (uint256 i; i < 3; ++i) {
            c.mode[i] = (mode + i + 1) % 4;
            c.allowed[i] = (allowed + i + 1) % 4;
        }
        c.mode[3] = mode;
        c.allowed[3] = allowed;
        c.sigHash = SIG_HASH;
    }

    function _claim(Ctx memory c, uint256 verifier, bytes32 key, bytes32 msg_) internal pure {
        c.claimVerifier = new uint256[](1);
        c.claimKey = new bytes32[](1);
        c.claimMsg = new bytes32[](1);
        c.claimVerifier[0] = verifier;
        c.claimKey[0] = key;
        c.claimMsg[0] = msg_;
    }

    /// Both levels' accounts as created, with KEY.
    function _accounts() internal returns (bytes[2] memory code) {
        for (uint256 i; i < 2; ++i) {
            code[i] = _newAccount(_levelName(i), KEY).code;
        }
    }

    /// 2 callers x 4 modes x 2 data sizes x 4 allowed scopes x 2 claims = 128 cases at each level: APPROVE is reached if and only if the caller is the entry point and the frame is a VERIFY frame, with scope = allowed x claim;
    /// otherwise the code reverts if the caller is the entry point or there is data, and stops if not.
    function test_everyInputTheRuntimeBranchesOn() public {
        bytes[2] memory code = _accounts();
        uint256 cases;
        for (uint256 level; level < 2; ++level) {
            uint256 verifier = _verifier(_levelName(level));
            for (uint256 who; who < 2; ++who) {
                for (uint256 mode; mode < 4; ++mode) {
                    for (uint256 data; data < 2; ++data) {
                        for (uint256 allowed; allowed < 4; ++allowed) {
                            for (uint256 holds; holds < 2; ++holds) {
                                Ctx memory c = _ctx(who == 0 ? ENTRY_POINT : 0xe0a, data, mode, allowed);
                                _claim(c, verifier, holds == 1 ? KEY : OTHER_KEY, SIG_HASH);
                                Out memory o = _run(code[level], c);
                                string memory at = string.concat(vm.toString(level), vm.toString(who), vm.toString(mode), vm.toString(data), vm.toString(allowed), vm.toString(holds));
                                if (who == 0 && mode == MODE_VERIFY) {
                                    assertTrue(o.end == End.Approve, at);
                                    assertEq(o.scope, allowed * holds, at);
                                    assertEq(o.offset, 0, at);
                                    assertEq(o.length, 0, at);
                                } else if (who == 0 || data == 1) {
                                    assertTrue(o.end == End.Revert, at);
                                } else {
                                    assertTrue(o.end == End.Stop, at);
                                }
                                ++cases;
                            }
                        }
                    }
                }
            }
        }
        assertEq(cases, 256);
    }

    /// A2 in forge: a claim of another key at the verifier, the right key over another message, a valid claim at the other level's verifier, and no claim at all give scope 0, so APPROVE reverts.
    function test_noMatchingClaimApprovesNothing() public {
        bytes[2] memory code = _accounts();
        for (uint256 level; level < 2; ++level) {
            uint256 verifier = _verifier(_levelName(level));
            uint256 otherVerifier = _verifier(_levelName(1 - level));
            for (uint256 allowed = 1; allowed < 4; ++allowed) {
                Ctx memory c = _ctx(ENTRY_POINT, 0, MODE_VERIFY, allowed);
                _claim(c, verifier, KEY, SIG_HASH);
                assertEq(_run(code[level], c).scope, allowed, "the claim holds");
                _claim(c, verifier, OTHER_KEY, SIG_HASH);
                assertEq(_run(code[level], c).scope, 0, "another key");
                _claim(c, verifier, KEY, keccak256("another message"));
                assertEq(_run(code[level], c).scope, 0, "another message");
                _claim(c, otherVerifier, KEY, SIG_HASH);
                assertEq(_run(code[level], c).scope, 0, "the other level's verifier");
                _claim(c, verifier | (uint256(1) << 160), KEY, SIG_HASH);
                assertEq(_run(code[level], c).scope, 0, "a verifier word with upper bits");
                c.claimVerifier = new uint256[](0);
                c.claimKey = new bytes32[](0);
                c.claimMsg = new bytes32[](0);
                assertEq(_run(code[level], c).scope, 0, "no proof frame");
            }
        }
    }

    /// The interpreter refuses what the account must not do, so the tests above cannot pass by running something else.
    function test_interpreterRefusesWhatTheAccountMustNotDo() public view {
        Ctx memory c = _ctx(ENTRY_POINT, 0, MODE_VERIFY, 3);
        bytes[7] memory bad = [
            bytes(hex"6001b05f5faa"), // TXPARAM 1
            hex"600fb05f5faa", // TXPARAM 0x0f
            hex"6007600ab0b35f5faa", // FRAMEPARAM 7
            hex"60026009b35f5faa", // a frame index out of range
            hex"fe", // INVALID
            hex"5f5f5f5fa4", // LOG4
            hex"5f5f55" // SSTORE
        ];
        for (uint256 i; i < bad.length; ++i) {
            try this.run(bad[i], c) {
                revert(string.concat("the interpreter ran bad code ", vm.toString(i)));
            } catch {}
        }
        // The good reads run.
        this.run(hex"6002600ab0b35f5faa", c);
        this.run(hex"6006600ab0b35f5faa", c);
    }

    // ---- A5, A6: plain transfers and calls with data, on the real code ----

    function test_theTransferPathCostsExactlyTheVectorsGas() public {
        uint256 g = _transferGas();
        for (uint256 i; i < 2; ++i) {
            address a = _newAccount(_levelName(i), KEY);
            (bool ok,) = a.call{gas: g}("");
            assertTrue(ok, "the path fails at G");
            (bool ok2,) = a.call{gas: g - 1}("");
            assertFalse(ok2, "the path succeeds at G - 1");
            // The interpreter counts the same.
            Out memory o = _run(a.code, _ctx(0xe0a, 0, 0, 0));
            assertTrue(o.end == End.Stop);
            assertEq(o.gas, g, "counted");
        }
    }

    function test_transfersSucceed() public {
        vm.deal(address(this), 10 ether);
        Withdrawer weth = new Withdrawer{value: 1 ether}();
        for (uint256 i; i < 2; ++i) {
            address a = _newAccount(_levelName(i), KEY);
            (bool ok,) = a.call{value: 7}("");
            assertTrue(ok, "a call with value and empty data");
            assertEq(a.balance, 7);
            weth.withdraw(payable(a), 5); // payable.transfer: the 2,300-gas stipend, as WETH9 sends
            assertEq(a.balance, 12);
            payable(a).transfer(3);
            assertEq(a.balance, 15);
            (bool ok2,) = a.call("");
            assertTrue(ok2, "a call with no value and no data");
        }
    }

    function test_aCallWithDataRevertsAndMovesNothing() public {
        vm.deal(address(this), 10 ether);
        address eoa = address(0xe0a);
        vm.deal(eoa, 10 ether);
        for (uint256 i; i < 2; ++i) {
            address a = _newAccount(_levelName(i), KEY);
            vm.prank(eoa);
            (bool ok,) = a.call{value: 1}(hex"01");
            assertFalse(ok, "an EOA's call with data and value");
            vm.prank(eoa);
            (ok,) = a.call(hex"01");
            assertFalse(ok, "an EOA's call with data");
            (ok,) = a.call{value: 1}(hex"01");
            assertFalse(ok, "a contract's call with data and value");
            (ok,) = a.call(hex"deadbeef");
            assertFalse(ok, "a contract's call with data");
            assertEq(a.balance, 0);
            assertEq(eoa.balance, 10 ether);
        }
    }

    // ---- A8: no call, create, state or log opcode ----

    function _forbidden(uint8 op) internal pure returns (bool) {
        return (op >= 0xf0 && op <= 0xf2) || op == 0xf4 || op == 0xf5 || op == 0xf6 || op == 0xfa || op == 0xff || op == 0x54 || op == 0x55 || (op >= 0xa0 && op <= 0xa4);
    }

    /// Whether the code, read opcode by opcode with push data skipped, has a forbidden opcode.
    function _has(bytes memory code) internal pure returns (bool) {
        uint256 pc;
        while (pc < code.length) {
            uint8 op = uint8(code[pc]);
            if (_forbidden(op)) return true;
            pc += op >= 0x60 && op <= 0x7f ? 1 + op - 0x5f : 1;
        }
        return false;
    }

    function check(bytes memory code) external pure returns (bool) {
        return _has(code);
    }

    function test_noCallCreateStateOrLogOpcode() public {
        for (uint256 i; i < 2; ++i) {
            assertFalse(_has(_template(_levelName(i))), "a template");
        }
        for (uint256 i; i < ACCOUNTS; ++i) {
            address a = _create(_accountInit(i));
            assertTrue(a != address(0));
            assertFalse(_has(a.code), "a deployed runtime");
        }
    }

    /// The scan itself finds each forbidden opcode and no other, and skips push data (a 0xf1 inside PUSH2 is not a CALL).
    function test_theScanFindsExactlyTheForbiddenOpcodes() public pure {
        for (uint256 op; op < 256; ++op) {
            bytes memory code = abi.encodePacked(uint8(op), new bytes(32)); // a push takes the zeros as its data
            assertEq(_has(code), _forbidden(uint8(op)), string.concat("opcode ", vm.toString(op)));
        }
        assertFalse(_has(hex"61f1f1"), "push data skipped");
        assertTrue(_has(hex"61f1f1f1"), "the byte after the push data");
    }

    // ---- A9: the deploy frame ----

    /// The deploy frame's limit L (entry access to the deployer included, 2,600) is the least that creates the account: with L - 2,600 for the deployer's code the account exists, with one gas less it does not.
    function test_theDeployLimitIsTheLeastThatCreatesTheAccount() public {
        uint256 limit = _deployLimit();
        for (uint256 i; i < ACCOUNTS; ++i) {
            bytes memory init = _accountInit(i);
            (bool ok, address a) = _deployWithGas(_freshDeployer(), init, limit - COLD_ACCESS);
            assertTrue(ok, "no account at L");
            assertEq(a.code.length, RUNTIME_LEN);
            (bool ok2,) = _deployWithGas(_freshDeployer(), init, limit - COLD_ACCESS - 1);
            assertFalse(ok2, "an account at L - 1");
        }
    }

    // ---- A10, A11: the address vectors and the templates ----

    function test_theDeployersBytes() public view {
        bytes memory runtime = vm.parseJsonBytes(json, ".deployer.runtime");
        assertEq(runtime.length, 69);
        assertEq(keccak256(runtime), vm.parseJsonBytes32(json, ".deployer.runtimeCodeHash"));
        assertEq(vm.parseJsonAddress(json, ".deployer.address"), DEPLOYER);
        assertEq(vm.parseJsonBytes32(json, ".deployer.salt"), bytes32(0));
    }

    function test_everyAddressVector() public {
        vm.etch(DEPLOYER, vm.parseJsonBytes(json, ".deployer.runtime"));
        for (uint256 i; i < ACCOUNTS; ++i) {
            string memory level = _accountLevel(i);
            bytes memory publicKey = vm.parseJsonBytes(json, _accountKey(i, "publicKey"));
            bytes32 keyHash = _accountKeyHash(i);
            bytes memory init = _accountInit(i);
            assertEq(publicKey.length, i % 2 == 0 ? 1952 : 2592, "the public key's size");
            assertEq(level, _levelName(i % 2), "the vectors alternate the levels");
            assertEq(keyHash, keccak256(publicKey), "the key hash");
            assertEq(init, abi.encodePacked(_levelInit(level), keyHash), "the init code");
            address expected = address(uint160(uint256(keccak256(abi.encodePacked(bytes1(0xff), DEPLOYER, bytes32(0), keccak256(init))))));
            assertEq(vm.parseJsonAddress(json, _accountKey(i, "address")), expected, "the address");
            (bool ok, bytes memory ret) = DEPLOYER.call(abi.encodePacked(bytes32(0), init));
            assertTrue(ok);
            assertEq(address(bytes20(ret)), expected, "what the deployer creates");
            assertEq(expected.code.length, RUNTIME_LEN);
        }
    }

    function test_theLevelsAndTheirInitCode() public view {
        assertEq(_verifier("mldsa65"), 0x7713);
        assertEq(_verifier("mldsa87"), 0x7714);
        for (uint256 i; i < 2; ++i) {
            string memory level = _levelName(i);
            assertEq(_levelInit(level), abi.encodePacked(creation, bytes20(_verifier(level))));
            assertEq(vm.parseJsonUint(json, string.concat(".levels.", level, ".keyOffset")), KEY_OFFSET);
        }
    }

    function _zeroKey(bytes memory runtime) internal pure returns (bytes memory t) {
        t = runtime;
        for (uint256 i; i < 32; ++i) {
            t[KEY_OFFSET + i] = 0;
        }
    }

    function test_theTemplates() public {
        for (uint256 i; i < 2; ++i) {
            string memory level = _levelName(i);
            bytes memory template = _template(level);
            assertEq(template.length, RUNTIME_LEN);
            assertEq(keccak256(template), vm.parseJsonBytes32(json, string.concat(".levels.", level, ".templateHash")), "the template hash");
        }
        // Every vector's deployed runtime is its level's template with KEY in its field and nothing else: the key hash is at the key offset.
        for (uint256 i; i < ACCOUNTS; ++i) {
            bytes memory code = _create(_accountInit(i)).code;
            assertEq(bytes32(this.slice(code, KEY_OFFSET)), _accountKeyHash(i), "KEY in its field");
            assertEq(_zeroKey(code), _template(_accountLevel(i)), "the runtime with KEY zeroed is the template");
        }
        // Two keys give one template; the levels' templates differ only in V.
        assertEq(_zeroKey(_newAccount("mldsa65", KEY).code), _zeroKey(_newAccount("mldsa65", OTHER_KEY).code));
        bytes memory a = _template("mldsa65");
        bytes memory b = _template("mldsa87");
        uint256 differences;
        for (uint256 i; i < RUNTIME_LEN; ++i) {
            if (a[i] != b[i]) {
                assertTrue(i >= V_OFFSET && i < V_OFFSET + 20, "a difference outside V");
                ++differences;
            }
        }
        assertEq(differences, 1, "the levels differ in the last byte of V");
        assertEq(uint8(a[V_OFFSET + 19]), 0x13);
        assertEq(uint8(b[V_OFFSET + 19]), 0x14);
    }

    function slice(bytes memory data, uint256 at) external pure returns (bytes memory out) {
        out = new bytes(32);
        for (uint256 i; i < 32; ++i) {
            out[i] = data[at + i];
        }
    }
}

/// WETH9's way of paying out: `transfer`, with the 2,300-gas stipend.
contract Withdrawer {
    constructor() payable {}

    function withdraw(address payable to, uint256 amount) external {
        to.transfer(amount);
    }
}
