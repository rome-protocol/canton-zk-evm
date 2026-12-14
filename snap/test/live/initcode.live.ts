// A read-only check against the public Ostia RPC (LIVE=1 npm run live-check): does the init-code route work on the real chain, so that a first operation creates the account and needs no ECDSA transaction?
// It is an eth_call of handleOps: none of a bundler's ERC-7562 rules apply, so it does not show Rundler accepts the operation (it refuses the deploy's CREATE and storage writes, OP-032 and STO-022); the bundler front relays a first use as a direct handleOps instead (see the README).
// It sends nothing. It simulates EntryPoint.handleOps with the account's balance overridden (the account holds no tROME yet), with a fresh random seed that is never printed or kept.
import { encodeFunctionData, toHex, type Address, type Hex } from "viem";
import { expect, test } from "vitest";
import { accountAddress, signHash } from "../../../shared/pq/account.ts";
import { keyFromSeed } from "../../../shared/pq/signer.ts";
import { makeChain } from "../../src/chain.ts";
import { ENTRY_POINT, FACTORY, GAS, CHAIN_ID, RPC_URL } from "../../src/config.ts";
import { executeCallData, initCodeFor, packUserOp, packedTuple, userOpHash, type UserOp } from "../../src/userop.ts";

const live = process.env.LIVE === "1";
const BENEFICIARY = "0x000000000000000000000000000000000000bEEF";
const RECIPIENT = "0x000000000000000000000000000000000000dEaD";

const HANDLE_OPS = [{ type: "function", name: "handleOps", stateMutability: "nonpayable", inputs: [
  { name: "ops", type: "tuple[]", components: [
    { name: "sender", type: "address" }, { name: "nonce", type: "uint256" }, { name: "initCode", type: "bytes" }, { name: "callData", type: "bytes" },
    { name: "accountGasLimits", type: "bytes32" }, { name: "preVerificationGas", type: "uint256" }, { name: "gasFees", type: "bytes32" }, { name: "paymasterAndData", type: "bytes" }, { name: "signature", type: "bytes" }] },
  { name: "beneficiary", type: "address" }], outputs: [] }] as const;

async function rpc<T>(method: string, params: unknown[]): Promise<T> {
  const res = await fetch(RPC_URL, { method: "POST", headers: { "content-type": "application/json", "user-agent": "Rome Protocol rome@romeprotocol.com" }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }) });
  const body = (await res.json()) as { result?: T; error?: { message: string; data?: string } };
  if (body.error) throw new Error(`${method}: ${body.error.message} ${body.error.data ?? ""}`);
  return body.result as T;
}

test.skipIf(!live)("a first operation creates the account through the EntryPoint's sender creator, with no transaction from the user's own address", async () => {
  const seed = crypto.getRandomValues(new Uint8Array(32));
  const key = keyFromSeed(seed);
  const chain = makeChain();
  const account: Address = await accountAddress(chain, key);
  expect(await chain.hasCode(account)).toBe(false);
  expect(await chain.nonce(account)).toBe(0n);

  const gasPrice = BigInt(await rpc<Hex>("eth_gasPrice", []));
  const op: UserOp = {
    sender: account, nonce: "0x0", initCode: initCodeFor(FACTORY, toHex(key.publicKey)), callData: executeCallData(RECIPIENT, 1n, "0x"),
    callGasLimit: `0x${GAS.call.toString(16)}`, verificationGasLimit: `0x${GAS.verificationCreate.toString(16)}`, preVerificationGas: `0x${GAS.preVerificationCreate.toString(16)}`,
    maxFeePerGas: `0x${((gasPrice * 13n) / 10n).toString(16)}`, maxPriorityFeePerGas: `0x${gasPrice.toString(16)}`, paymasterAndData: "0x", signature: "0x",
  };
  const packed = packUserOp(op);
  const hash = userOpHash(packed, ENTRY_POINT, CHAIN_ID);
  // The EntryPoint itself agrees with the Snap's hash.
  const onChainHash = await rpc<Hex>("eth_call", [{ to: ENTRY_POINT, data: encodeFunctionData({ abi: [{ type: "function", name: "getUserOpHash", stateMutability: "view", inputs: [{ name: "userOp", type: "tuple", components: HANDLE_OPS[0].inputs[0].components }], outputs: [{ type: "bytes32" }] }], functionName: "getUserOpHash", args: [{ ...packed }] }) }, "latest"]);
  expect(onChainHash).toBe(hash);

  packed.signature = signHash(key, hash);
  const data = encodeFunctionData({ abi: HANDLE_OPS, functionName: "handleOps", args: [[{ ...packed }], BENEFICIARY] });
  const override = { [account]: { balance: "0xde0b6b3a7640000" } };
  const tx = { from: "0x48a7c2440c7433275dd103be1f8f50b1fd8f8f5c", to: ENTRY_POINT, data, gas: "0x7a1200" };
  // handleOps reverts (FailedOp) when the creation, the validation or the signature fail, so a call that returns means the account was created from the init code and the signature was accepted.
  await rpc("eth_call", [tx, "latest", override]);
  const gas = BigInt(await rpc<Hex>("eth_estimateGas", [tx, "latest", override]));
  console.log(`first-use op: handleOps gas ${gas};`);
  console.log("first-use op: handleOps with the init code did not revert (account created, ML-DSA-65 signature accepted)");

  // Controls: the same operation fails where it should, so the call above checked something.
  await expect(rpc("eth_call", [tx, "latest"])).rejects.toThrow(/AA21|prefund|FailedOp|revert/i);
  const bad = encodeFunctionData({ abi: HANDLE_OPS, functionName: "handleOps", args: [[{ ...packed, signature: signHash(key, `0x${"11".repeat(32)}`) }], BENEFICIARY] });
  await expect(rpc("eth_call", [{ ...tx, data: bad }, "latest", override])).rejects.toThrow(/AA24|signature|FailedOp|revert/i);
}, 120000);
