// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

import {Test, Vm} from "forge-std/Test.sol";

// The calls the tests make on the real v12.2.3 bridge and its sovereign global exit root manager, written from their public ABI. Nothing is imported from them.
interface IRealBridge {
    function initialize(
        uint32 networkID,
        address gasTokenAddress,
        uint32 gasTokenNetwork,
        address globalExitRootManager,
        address rollupManager,
        bytes memory gasTokenMetadata,
        address bridgeManager,
        address sovereignWETHAddress,
        bool sovereignWETHAddressIsNotMintable,
        address emergencyBridgePauser,
        address emergencyBridgeUnpauser,
        address proxiedTokensManager
    ) external;

    function bridgeMessage(uint32 destinationNetwork, address destinationAddress, bool forceUpdateGlobalExitRoot, bytes calldata metadata) external payable;

    function claimMessage(
        bytes32[32] calldata smtProofLocalExitRoot,
        bytes32[32] calldata smtProofRollupExitRoot,
        uint256 globalIndex,
        bytes32 mainnetExitRoot,
        bytes32 rollupExitRoot,
        uint32 originNetwork,
        address originAddress,
        uint32 destinationNetwork,
        address destinationAddress,
        uint256 amount,
        bytes calldata metadata
    ) external;

    function getRoot() external view returns (bytes32);
    function depositCount() external view returns (uint256);
    function unsetMultipleClaims(uint256[] memory globalIndexes) external;
}

interface IRealGer {
    function initialize(address globalExitRootUpdater, address globalExitRootRemover) external;
    function insertGlobalExitRoot(bytes32 newRoot) external;
    function globalExitRootMap(bytes32 root) external view returns (uint256);
}

// Two real bridges (the published, unchanged compiled L2 bridge behind its proxy, with its sovereign global exit root manager) in one test EVM, one standing for
// each chain. A message sent on one is proven against that bridge's real exit tree and claimed on the other, which calls the receiver the way a chain does.
// The artifacts are read from the pinned bridge contracts (AGPL-3.0, a test dependency only; nothing of it is imported).
abstract contract BridgeFixture is Test {
    string internal constant COMPILED = "lib/agglayer-contracts/compiled-contracts/";
    address internal constant PROXY_ADMIN = address(0xAD);
    bytes32 internal constant ROLLUP_ROOT = keccak256("rollup exit root");
    bytes32 private constant BRIDGE_EVENT = keccak256("BridgeEvent(uint8,uint32,address,uint32,address,uint256,bytes,uint32)");

    struct Net {
        IRealBridge bridge;
        IRealGer ger;
        uint32 id;
    }

    // What a bridge event carries: the leaf of a message.
    struct Sent {
        uint32 originNetwork;
        address originAddress;
        uint32 destinationNetwork;
        address destinationAddress;
        uint256 amount;
        bytes metadata;
        uint32 depositCount;
    }

    // Everything a claim carries.
    struct Claim {
        bytes32[32] proof;
        uint256 globalIndex;
        bytes32 mainnetRoot;
        Sent sent;
    }

    mapping(address => bytes32[]) private _leaves;

    // A bridge with network id `id`; a non-zero `gasToken` makes it a gas-token network, as Ostia is.
    function _newNet(uint32 id, address gasToken) internal returns (Net memory n) {
        n.id = id;
        address impl = _create("AgglayerBridgeL2", "");
        uint64 nonce = vm.getNonce(address(this));
        address proxy = vm.computeCreateAddress(address(this), nonce + 2);
        address gerImpl = _create("GlobalExitRootManagerL2SovereignChain", abi.encode(proxy));
        n.ger = IRealGer(
            _create("TransparentUpgradeableProxy", abi.encode(gerImpl, PROXY_ADMIN, abi.encodeCall(IRealGer.initialize, (address(this), address(this)))))
        );
        n.bridge = IRealBridge(_create("TransparentUpgradeableProxy", abi.encode(impl, PROXY_ADMIN, "")));
        require(address(n.bridge) == proxy, "bridge proxy address");
        n.bridge.initialize(
            id,
            gasToken,
            0,
            address(n.ger),
            address(0),
            gasToken == address(0) ? bytes("") : abi.encode("Gas", "GAS", uint8(18)),
            address(this),
            address(0),
            false,
            address(0),
            address(0),
            PROXY_ADMIN
        );
    }

    function _create(string memory name, bytes memory args) private returns (address deployed) {
        bytes memory code = bytes.concat(vm.parseJsonBytes(vm.readFile(string.concat(COMPILED, name, ".json")), ".bytecode"), args);
        require(code.length > args.length, "no creation code");
        assembly {
            deployed := create(0, add(code, 0x20), mload(code))
        }
        require(deployed != address(0), "deployment failed");
    }

    // Reads the bridge event of the send that was just recorded (call vm.recordLogs() before the send) and keeps its leaf for the proofs.
    function _collect(Net memory from) internal returns (Sent memory e) {
        Vm.Log[] memory logs = vm.getRecordedLogs();
        for (uint256 i = 0; i < logs.length; i++) {
            if (logs[i].emitter != address(from.bridge) || logs[i].topics[0] != BRIDGE_EVENT) continue;
            uint8 leafType;
            (leafType, e.originNetwork, e.originAddress, e.destinationNetwork, e.destinationAddress, e.amount) =
                abi.decode(logs[i].data, (uint8, uint32, address, uint32, address, uint256));
            (,,,,,, e.metadata, e.depositCount) = abi.decode(logs[i].data, (uint8, uint32, address, uint32, address, uint256, bytes, uint32));
            require(leafType == 1, "not a message");
            require(e.depositCount == _leaves[address(from.bridge)].length, "a leaf was missed");
            _leaves[address(from.bridge)].push(
                keccak256(abi.encodePacked(leafType, e.originNetwork, e.originAddress, e.destinationNetwork, e.destinationAddress, e.amount, keccak256(e.metadata)))
            );
            return e;
        }
        revert("no bridge event");
    }

    // The proof of a sent message against the source bridge's real exit tree, and the global exit root inserted on the destination so that it can be claimed.
    function _claimOf(Net memory from, Net memory to, Sent memory e) internal returns (Claim memory c) {
        c.sent = e;
        (c.mainnetRoot, c.proof) = _prove(address(from.bridge), e.depositCount);
        assertEq(c.mainnetRoot, from.bridge.getRoot(), "the proof is against the bridge's real root");
        bytes32 ger = keccak256(abi.encodePacked(c.mainnetRoot, ROLLUP_ROOT));
        if (to.ger.globalExitRootMap(ger) == 0) to.ger.insertGlobalExitRoot(ger);
        c.globalIndex = (uint256(1) << 64) + e.depositCount;
    }

    // The one call of a claim, so that a test can expect it to revert.
    function _submit(Net memory to, Claim memory c) internal {
        bytes32[32] memory none;
        Sent memory e = c.sent;
        to.bridge.claimMessage(
            c.proof, none, c.globalIndex, c.mainnetRoot, ROLLUP_ROOT, e.originNetwork, e.originAddress, e.destinationNetwork, e.destinationAddress, e.amount, e.metadata
        );
    }

    function _deliver(Net memory from, Net memory to, Sent memory e) internal {
        _submit(to, _claimOf(from, to, e));
    }

    function _prove(address bridge, uint256 index) private view returns (bytes32 root, bytes32[32] memory proof) {
        bytes32[] memory level = _leaves[bridge];
        bytes32 zero;
        for (uint256 h = 0; h < 32; h++) {
            proof[h] = (index ^ 1) < level.length ? level[index ^ 1] : zero;
            bytes32[] memory next = new bytes32[]((level.length + 1) / 2);
            for (uint256 i = 0; i < next.length; i++) {
                next[i] = keccak256(abi.encodePacked(level[2 * i], 2 * i + 1 < level.length ? level[2 * i + 1] : zero));
            }
            level = next;
            index >>= 1;
            zero = keccak256(abi.encodePacked(zero, zero));
        }
        root = level[0];
    }
}
