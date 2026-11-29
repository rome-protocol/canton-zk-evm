// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma solidity 0.8.28;

// One channel of an issuer's token into a chain: what flowed in, net of what flowed out, in the token's own units; negative when more went out than came in. Reverts if it cannot say.

interface IBackingChannel {
    function netInflow() external view returns (int256);
}
