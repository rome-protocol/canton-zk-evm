// SPDX-License-Identifier: Apache-2.0
pragma solidity ^0.8.28;

import {Vm} from "forge-std/Vm.sol";
import {MldsaDouble} from "./MldsaDouble.sol";
import {PqValidator} from "../src/PqValidator.sol";
import {MlDsa65} from "../src/MlDsa65.sol";

/// Replays vectors/validator-authority.json, which formal/OstiaValidator/Vectors.lean writes from the Lean model of the validator's authorization state
/// (formal/OstiaValidator/Spec.lean), against the compiled PqValidator: every call of every sequence by its caller, from a validator with no key installed.
/// After each call it checks the outcome (success, or the error's selector), every account's key (installed or not, its hash, the code of its pointer),
/// and in the storage that the call wrote: only the two slots of the caller's own entry, and nothing at all when the call reverted.
/// The model's theorems (formal/OstiaValidator/Proofs.lean) say what follows for every state and every caller; this shows the contract does what the model does.
contract AuthorityTest is MldsaDouble {
    // The fields are in the order the JSON decoder gives them: by name.
    struct Step {
        uint256 caller;
        string expect;
        string fn;
        uint256 hash;
        uint256[] held;
        uint256 key;
        uint256 keyLen;
        string pointer;
        uint256 pointerKey;
    }

    struct Sequence {
        string name;
        Step[] steps;
    }

    uint256 internal constant CHUNK = 80;
    uint256 internal constant CHUNKS = 8;

    PqValidator internal v;
    string internal json;
    uint256 internal pointers;

    /// The three keys of the file, made once (key `id` is `keyBytes[id]`).
    bytes[4] internal keyBytes;

    function setUp() public {
        installFileVectors();
        v = new PqValidator();
        json = vm.readFile("test/vectors/validator-authority.json");
        for (uint256 id = 1; id <= 3; ++id) {
            keyBytes[id] = fakeBytes(string.concat("key authority ", vm.toString(id)), PK);
        }
    }

    // ---- the file ----

    function _count() internal view returns (uint256) {
        return abi.decode(vm.parseJson(json, ".sequences[*].name"), (string[])).length;
    }

    /// The file has no more sequences than the tests below replay.
    function test_everySequenceIsReplayed() public {
        assertGt(_count(), 0);
        assertLe(_count(), CHUNK * CHUNKS, "raise CHUNKS: the vector file has sequences no test replays");
    }

    function test_replay0() public { _replay(0 * CHUNK); }
    function test_replay1() public { _replay(1 * CHUNK); }
    function test_replay2() public { _replay(2 * CHUNK); }
    function test_replay3() public { _replay(3 * CHUNK); }
    function test_replay4() public { _replay(4 * CHUNK); }
    function test_replay5() public { _replay(5 * CHUNK); }
    function test_replay6() public { _replay(6 * CHUNK); }
    function test_replay7() public { _replay(7 * CHUNK); }

    function _replay(uint256 from) internal {
        uint256 n = _count();
        for (uint256 i = from; i < from + CHUNK && i < n; ++i) {
            uint256 free;
            assembly ("memory-safe") {
                free := mload(0x40)
            }
            Sequence memory s = abi.decode(vm.parseJson(json, string.concat(".sequences[", vm.toString(i), "]")), (Sequence));
            uint256 snap = vm.snapshotState();
            for (uint256 j; j < s.steps.length; ++j) {
                _step(s.name, j, s.steps[j]);
            }
            vm.revertToState(snap);
            // Nothing made for this sequence is used again: take its memory back.
            assembly ("memory-safe") {
                mstore(0x40, free)
            }
        }
    }

    // ---- one call ----

    function _step(string memory name, uint256 j, Step memory s) internal {
        string memory where_ = string.concat(name, ", call ", vm.toString(j + 1), " (", s.fn, " by ", vm.toString(s.caller), ")");
        bytes memory data = _calldata(s);
        address caller = _account(s.caller);
        vm.startStateDiffRecording();
        vm.prank(caller);
        (bool ok, bytes memory ret) = address(v).call(data);
        Vm.AccountAccess[] memory accesses = vm.stopAndReturnStateDiff();
        bool expectOk = _same(s.expect, "ok");
        assertEq(ok, expectOk, where_);
        if (!expectOk) assertEq(bytes4(ret), _selector(s.expect), where_);
        _checkWrites(accesses, caller, expectOk, where_);
        _checkKeys(s.held, where_);
    }

    /// Whatever the call wrote lies in the two slots of `_keys[caller]` (the mapping is at slot 0, the entry takes two slots), and a revert wrote nothing that stayed.
    function _checkWrites(Vm.AccountAccess[] memory accesses, address caller, bool expectOk, string memory where_) internal {
        uint256 base = uint256(keccak256(abi.encode(caller, uint256(0))));
        for (uint256 i; i < accesses.length; ++i) {
            for (uint256 k; k < accesses[i].storageAccesses.length; ++k) {
                Vm.StorageAccess memory a = accesses[i].storageAccesses[k];
                if (!a.isWrite || a.reverted) continue;
                assertTrue(expectOk, string.concat("a revert wrote storage: ", where_));
                assertEq(a.account, address(v), where_);
                assertTrue(uint256(a.slot) == base || uint256(a.slot) == base + 1, string.concat("a write outside the caller's entry: ", where_));
            }
        }
    }

    /// Every account holds the key the model says (0: none): the hash, and the code of the pointer (STOP, then the key).
    function _checkKeys(uint256[] memory keys, string memory where_) internal {
        for (uint256 a; a < keys.length; ++a) {
            address account = _account(a + 1);
            (address pointer, bytes32 hash) = v.keyOf(account);
            assertEq(v.isInitialized(account), keys[a] != 0, where_);
            if (keys[a] == 0) {
                assertEq(pointer, address(0), where_);
                assertEq(hash, bytes32(0), where_);
            } else {
                bytes memory key = _key(keys[a], PK);
                assertEq(hash, keccak256(key), where_);
                assertEq(pointer.code, bytes.concat(hex"00", key), where_);
            }
        }
    }

    // ---- building a call ----

    function _calldata(Step memory s) internal returns (bytes memory) {
        if (_same(s.fn, "onInstall")) return abi.encodeCall(v.onInstall, (_key(s.key, s.keyLen)));
        if (_same(s.fn, "replaceKey")) return abi.encodeCall(v.replaceKey, (_key(s.key, s.keyLen)));
        if (_same(s.fn, "onUninstall")) return abi.encodeCall(v.onUninstall, (_key(s.key, s.keyLen)));
        assertTrue(_same(s.fn, "replaceKeyFromPointer"), "an entry point the file names and the test does not know");
        return abi.encodeCall(v.replaceKeyFromPointer, (_pointer(s), keccak256(_key(s.hash, PK))));
    }

    /// A contract of the shape the vector names, holding key `pointerKey`.
    function _pointer(Step memory s) internal returns (address p) {
        if (_same(s.pointer, "good")) return MlDsa65.writeMemory(_key(s.pointerKey, PK));
        p = address(uint160(0xB0B000 + ++pointers));
        if (_same(s.pointer, "short")) vm.etch(p, bytes.concat(hex"00", _key(s.pointerKey, PK - 1)));
        else if (_same(s.pointer, "long")) vm.etch(p, bytes.concat(hex"00", _key(s.pointerKey, PK), hex"00"));
        else if (_same(s.pointer, "nostop")) vm.etch(p, bytes.concat(hex"01", _key(s.pointerKey, PK)));
        else assertTrue(_same(s.pointer, "eoa"), "a pointer shape the file names and the test does not know");
    }

    function _account(uint256 id) internal pure returns (address) {
        return address(uint160(0xA11CE000 + id));
    }

    /// The first `length` bytes of the key with id `id`, with zero bytes after them when `length` is more than a key (key 0 is not a key: the file gives it where a call has no key).
    function _key(uint256 id, uint256 length) internal view returns (bytes memory out) {
        if (id == 0) return new bytes(length);
        bytes memory key = keyBytes[id];
        if (length == PK) return key;
        if (length > PK) return bytes.concat(key, new bytes(length - PK));
        out = new bytes(length);
        assembly ("memory-safe") {
            mcopy(add(out, 32), add(key, 32), length)
        }
    }

    function _selector(string memory err) internal pure returns (bytes4) {
        if (_same(err, "AlreadyInstalled")) return PqValidator.AlreadyInstalled.selector;
        if (_same(err, "NotInstalled")) return PqValidator.NotInstalled.selector;
        if (_same(err, "CannotUninstall")) return PqValidator.CannotUninstall.selector;
        if (_same(err, "BadPointer")) return PqValidator.BadPointer.selector;
        if (_same(err, "BadKeyLength")) return MlDsa65.BadKeyLength.selector;
        revert("an error the file names and the test does not know");
    }

    function _same(string memory a, string memory b) internal pure returns (bool) {
        return keccak256(bytes(a)) == keccak256(bytes(b));
    }

    // ---- the entry points ----

    /// The model has four entry points. Three can change state, and the contract has exactly these three that are not `view` or `pure` (the compiler stops a
    /// `view` or `pure` function from writing), so a new state-changing function fails here until the model and its vectors have it too. The fourth, `onUninstall`,
    /// is `pure`: it cannot write, and the vectors check that it always reverts. The contract also has no `fallback` and no `receive`: both are entry points
    /// that the list of functions does not show, and either can write.
    function test_theOnlyStateChangingEntryPointsAreTheModelsThree() public {
        string memory abi_ = vm.readFile("out/PqValidator.sol/PqValidator.json");
        string[] memory kinds = abi.decode(vm.parseJson(abi_, ".abi[*].type"), (string[]));
        for (uint256 i; i < kinds.length; ++i) {
            assertFalse(_same(kinds[i], "fallback"), "the contract has a fallback, an entry point the model does not have");
            assertFalse(_same(kinds[i], "receive"), "the contract has a receive, an entry point the model does not have");
        }
        string[] memory names = abi.decode(
            vm.parseJson(abi_, ".abi[?(@.type=='function' && @.stateMutability!='view' && @.stateMutability!='pure')].name"), (string[])
        );
        assertEq(names.length, 3);
        bool[3] memory seen;
        for (uint256 i; i < names.length; ++i) {
            if (_same(names[i], "onInstall")) seen[0] = true;
            else if (_same(names[i], "replaceKey")) seen[1] = true;
            else if (_same(names[i], "replaceKeyFromPointer")) seen[2] = true;
            else revert(string.concat("a state-changing entry point the model does not have: ", names[i]));
        }
        assertTrue(seen[0] && seen[1] && seen[2]);
        // One match comes back as the one value.
        assertEq(abi.decode(vm.parseJson(abi_, ".abi[?(@.type=='function' && @.name=='onUninstall')].stateMutability"), (string)), "pure");
    }

    /// The model's key length is the contract's.
    function test_keyLengthIsTheModels() public {
        assertEq(MlDsa65.PUBLIC_KEY_LENGTH, 1952);
    }
}
