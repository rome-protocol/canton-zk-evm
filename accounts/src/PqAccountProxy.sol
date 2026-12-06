// SPDX-License-Identifier: Apache-2.0
pragma solidity 0.8.28;

import {NexusProxy} from "nexus/utils/NexusProxy.sol";
import {INIT_SLOT} from "nexus/lib/Initializable.sol";

/// Nexus's own proxy, with one addition: when its constructor has initialised the account, it clears Nexus's transient "initializable" flag.
/// NexusProxy leaves that flag set until the end of the transaction, and while it is set `initializeAccount` accepts any caller. An account created inside an
/// ERC-4337 bundle (the init-code flow) would let a later operation of the same bundle call `initializeAccount` with its own bootstrap and take the account over.
/// With the flag cleared, the account is created and initialised in this one constructor and nobody can call `initializeAccount` on it afterwards.
/// The runtime code is NexusProxy's, unchanged.
contract PqAccountProxy is NexusProxy {
    constructor(address implementation, bytes memory data) payable NexusProxy(implementation, data) {
        assembly {
            tstore(INIT_SLOT, 0)
        }
    }
}
