/**
 * The contract of the estimate test (public-rpc-estimate.test.ts), as raw runtime code, and the account that calls it.
 *
 * It does extra work in the first transaction of a block: it writes a slot named by `block.timestamp` unless the slot is set, so a call in a block whose time is
 * new pays for a write to a fresh slot (20,000 gas), and a call in a block whose time an earlier call already used does not.
 *
 *   TIMESTAMP DUP1 SLOAD PUSH1 0x0a JUMPI   if slot[block.timestamp] is set, go to the end
 *   PUSH1 1 SWAP1 SSTORE                    slot[block.timestamp] = 1
 *   JUMPDEST STOP
 */
export const CONTRACT = "0x00000000000000000000000000000000c0de0001";
export const RUNTIME = "0x428054600a57600190555b00";
/** The balance the caller has in the genesis, in wei. */
export const BALANCE = "0x" + (10n ** 19n).toString(16);

/**
 * A Quantum Safe account's real code, for the faucet's payout test: the 83 bytes that the post-quantum factory's accounts hold on Ostia TestNet
 * (read with eth_getCode from 0xceeba37c4636a87f2c853a17b71135352db90748). An ERC-1967 proxy: a call with empty calldata stops before it reaches the implementation, but the code
 * runs, so a transfer to it needs more than 21,000 gas.
 */
export const ACCOUNT = "0x00000000000000000000000000000000c0de0002";
export const ACCOUNT_CODE = "0x608060405236156051577f360894a13ba1a3210667c828492db98dca3e2076cc3735a920a3ca505d382bbc545f9081906001600160a01b0316368280378136915af43d5f803e15604d573d5ff35b3d5ffd5b00";
