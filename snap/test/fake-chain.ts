// A fake Ostia node for the Snap's tests: the reads and the two sends the Snap makes through MetaMask's provider, answered from a state the test controls.
// It checks what a real node and the EntryPoint would: the gas key's transaction is signed and its sender recovered, a first operation's ML-DSA-65 signature is verified against the key in its init code.
import { decodeFunctionData, encodeAbiParameters, getAddress, keccak256, parseTransaction, recoverTransactionAddress, toHex, type Address, type Hex } from "viem";
import { CHAIN_ID, ENTRY_POINT, FACTORY, TOKENS } from "../src/config.ts";
import { ENTRY_POINT_ABI, USER_OP_EVENT } from "../src/submit.ts";
import { userOpHash, type PackedUserOp } from "../src/userop.ts";
import { verifyUserOpHash } from "../../shared/pq/signer.ts";

const CREATOR: Address = "0x1111111111111111111111111111111111111111";
const word = (n: bigint): Hex => `0x${n.toString(16).padStart(64, "0")}`;
export const GAS_PRICE = 100_000_000_000n;

export interface SentTx { raw: Hex; from: Address; to: Address; data: Hex; value: bigint; gas: bigint; maxFeePerGas: bigint; kind: "handleOps" | "depositTo" | "other"; hash: Hex }

export function createFakeChain() {
  const st = {
    chainId: CHAIN_ID,
    /** wallet_switchEthereumChain: "ok", or an error code to throw. */
    switchResult: "ok" as "ok" | number,
    balances: new Map<string, bigint>(),
    deposits: new Map<string, bigint>(),
    nonces: new Map<string, bigint>(),      // the account's EntryPoint nonce
    txNonces: new Map<string, number>(),    // an address's transaction count
    deployed: new Set<string>(),
    keys: new Map<string, Uint8Array>(),    // account -> ML-DSA public key, learned from init code
    erc20s: new Map<string, Map<string, bigint>>(),
    /** A wallet's provider answers "latest" from the block its tracker saw some seconds ago: a coin balance read at "latest" gives this older value (the address is absent: 0). A read at another tag is fresh. */
    staleLatest: null as Map<string, bigint> | null,
    estimateError: null as string | null,
    /** Every eth_get* read fails: the node is down. */
    failReads: false,
    sendError: null as { message: string; code?: number } | null,
    /** The receipt is visible after this many polls (Infinity: never mined). */
    mineAfterPolls: 0,
    opSuccess: true,
    polls: new Map<string, number>(),
    receipts: new Map<string, unknown>(),
    sent: [] as SentTx[],
    calls: [] as { method: string; params: unknown[] }[],
  };
  const bal = (a: string) => st.balances.get(a.toLowerCase()) ?? 0n;
  const addrOfKey = (pk: Uint8Array) => getAddress(`0x${keccak256(pk).slice(26)}`);

  async function handle(method: string, params: unknown[] = []): Promise<unknown> {
    st.calls.push({ method, params });
    if (st.failReads && method.startsWith("eth_get")) throw new Error("network down");
    switch (method) {
      case "eth_chainId": return `0x${st.chainId.toString(16)}`;
      case "wallet_switchEthereumChain": {
        if (st.switchResult !== "ok") throw Object.assign(new Error("Unrecognized chain ID"), { code: st.switchResult });
        st.chainId = CHAIN_ID; return null;
      }
      case "eth_gasPrice": return toHex(GAS_PRICE);
      case "eth_getBalance": return toHex(params[1] === "latest" && st.staleLatest ? st.staleLatest.get((params[0] as string).toLowerCase()) ?? 0n : bal(params[0] as string));
      case "eth_getCode": return st.deployed.has((params[0] as string).toLowerCase()) ? "0x6080" : "0x";
      case "eth_getTransactionCount": return toHex(st.txNonces.get((params[0] as string).toLowerCase()) ?? 0);
      case "eth_call": {
        const { to, data } = params[0] as { to: string; data: Hex };
        const sel = data.slice(0, 10);
        const target = to.toLowerCase();
        if (target === ENTRY_POINT) {
          if (sel === "0x09ccb880") return word(BigInt(CREATOR));
          if (sel === "0x35567e1a") return word(st.nonces.get(`0x${data.slice(34, 74)}`.toLowerCase()) ?? 0n);
          if (sel === "0x70a08231") return word(st.deposits.get(`0x${data.slice(34, 74)}`.toLowerCase()) ?? 0n);
        }
        if (target === FACTORY && sel === "0xeeb6b70b") {
          const { args } = decodeFunctionData({ abi: [{ type: "function", name: "computeAddress", stateMutability: "view", inputs: [{ name: "owner", type: "address" }, { name: "publicKey", type: "bytes" }], outputs: [{ type: "address" }] }], data });
          return word(BigInt(addrOfKey(Uint8Array.from(Buffer.from((args![1] as string).slice(2), "hex")))));
        }
        const held = st.erc20s.get(target);
        const meta = TOKENS.find((t) => t.address === target);
        if ((held || meta) && sel === "0x70a08231") return word(held?.get(`0x${data.slice(34, 74)}`.toLowerCase()) ?? 0n);
        if (meta && sel === "0x313ce567") return word(BigInt(meta.decimals));
        if (meta && sel === "0x95d89b41") return encodeAbiParameters([{ type: "string" }], [meta.symbol]);
        throw new Error("execution reverted");
      }
      case "eth_estimateGas": {
        const { to, data } = params[0] as { to: string; data: Hex };
        if (st.estimateError) throw new Error(st.estimateError);
        if (to.toLowerCase() === ENTRY_POINT && data.startsWith("0x765e827f")) return toHex(1_058_812n);
        if (to.toLowerCase() === ENTRY_POINT && data.startsWith("0xb760faf9")) return toHex(45_000n);
        throw new Error("execution reverted");
      }
      case "eth_sendRawTransaction": return send(params[0] as Hex);
      case "eth_getTransactionReceipt": {
        const hash = params[0] as string;
        const n = (st.polls.get(hash) ?? 0) + 1; st.polls.set(hash, n);
        return n > st.mineAfterPolls ? (st.receipts.get(hash) ?? null) : null;
      }
      default: throw new Error(`unexpected method ${method}`);
    }
  }

  async function send(raw: Hex): Promise<Hex> {
    if (st.sendError) throw Object.assign(new Error(st.sendError.message), st.sendError.code === undefined ? {} : { code: st.sendError.code });
    const tx = parseTransaction(raw);
    if (tx.chainId !== CHAIN_ID) throw new Error("invalid chain id");
    const from = await recoverTransactionAddress({ serializedTransaction: raw as `0x02${string}` });
    const hash = keccak256(raw);
    const value = tx.value ?? 0n, data = (tx.data ?? "0x") as Hex, to = getAddress(tx.to!);
    if (BigInt(tx.nonce ?? 0) !== BigInt(st.txNonces.get(from.toLowerCase()) ?? 0)) throw new Error("nonce too low");
    if (bal(from) < (tx.gas ?? 0n) * (tx.maxFeePerGas ?? 0n) + value) throw new Error("insufficient funds for gas * price + value");
    st.txNonces.set(from.toLowerCase(), (st.txNonces.get(from.toLowerCase()) ?? 0) + 1);
    const kind = to.toLowerCase() === ENTRY_POINT && data.startsWith("0x765e827f") ? "handleOps" : to.toLowerCase() === ENTRY_POINT && data.startsWith("0xb760faf9") ? "depositTo" : "other";
    st.sent.push({ raw, from, to, data, value, gas: tx.gas ?? 0n, maxFeePerGas: tx.maxFeePerGas ?? 0n, kind, hash });
    let logs: unknown[] = [];
    let status = "0x1";
    st.balances.set(from.toLowerCase(), bal(from) - value - 50_000n * GAS_PRICE);
    if (kind === "depositTo") {
      const { args } = decodeFunctionData({ abi: ENTRY_POINT_ABI, data });
      const acc = (args![0] as string).toLowerCase();
      st.deposits.set(acc, (st.deposits.get(acc) ?? 0n) + value);
    } else if (kind === "handleOps") {
      const { args } = decodeFunctionData({ abi: ENTRY_POINT_ABI, data });
      const op = (args![0] as readonly PackedUserOp[])[0]!;
      const acc = op.sender.toLowerCase();
      const hashOp = userOpHash(op, ENTRY_POINT, CHAIN_ID);
      if (op.initCode !== "0x") {
        const { args: a } = decodeFunctionData({ abi: [{ type: "function", name: "createAccount", stateMutability: "nonpayable", inputs: [{ name: "publicKey", type: "bytes" }], outputs: [{ type: "address" }] }], data: `0x${op.initCode.slice(42)}` as Hex });
        const pk = Uint8Array.from(Buffer.from((a![0] as string).slice(2), "hex"));
        if (addrOfKey(pk).toLowerCase() !== acc) throw new Error("AA14 initCode must return sender");
        st.keys.set(acc, pk); st.deployed.add(acc);
      }
      const pk = st.keys.get(acc);
      const sigBytes = Uint8Array.from(Buffer.from(op.signature.slice(2), "hex"));
      if (!pk || !verifyUserOpHash(pk, hashOp, sigBytes)) throw new Error("AA24 signature error");
      st.nonces.set(acc, (st.nonces.get(acc) ?? 0n) + 1n);
      logs = [{ address: ENTRY_POINT, topics: [USER_OP_EVENT, hashOp, word(BigInt(op.sender)), word(0n)], data: `0x${word(op.nonce).slice(2)}${word(st.opSuccess ? 1n : 0n).slice(2)}${word(95_500_000_000_000_000n).slice(2)}${word(959_220n).slice(2)}` }];
    }
    st.receipts.set(hash, { status, logs, transactionHash: hash, blockNumber: "0x10" });
    return hash;
  }

  return {
    st,
    request: (method: string, params: unknown[] = []) => handle(method, params),
    fund: (a: string, v: bigint) => st.balances.set(a.toLowerCase(), v),
    setToken: (contract: string, holder: string, v: bigint) => { const m = st.erc20s.get(contract.toLowerCase()) ?? new Map(); m.set(holder.toLowerCase(), v); st.erc20s.set(contract.toLowerCase(), m); },
    addrOfKey,
    sentOfKind: (k: SentTx["kind"]) => st.sent.filter((t) => t.kind === k),
  };
}
export type FakeChain = ReturnType<typeof createFakeChain>;
