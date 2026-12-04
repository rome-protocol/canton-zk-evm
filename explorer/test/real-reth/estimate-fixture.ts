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
