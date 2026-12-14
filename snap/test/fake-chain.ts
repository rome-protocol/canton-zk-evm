// A fake Ostia node for the Snap's tests: the reads and the sends the Snap makes through MetaMask's provider, answered from a state the test controls.
// It checks what a real node and the EntryPoint would: a frame transaction is read by the explorer's reader, its static rules, nonce, fee terms and ML-DSA signature checked and its sender compared with the key's address;
// the gas key's transaction is signed and its sender recovered, a first operation's ML-DSA-65 signature is verified against the key in its init code.
import { decodeFunctionData, encodeAbiParameters, getAddress, hexToBytes, keccak256, parseTransaction, recoverTransactionAddress, toHex, type Address, type Hex } from "viem";
import { decodeFrameTx, feeTerms, anchors, sigHash, staticCheck, txHash, type FrameTx } from "../../explorer/server/frame-tx.ts";
import DIRECT from "../../accounts/direct/template.json" with { type: "json" };
import { LEVELS, directAddress, type Level } from "../../shared/pq/frame.ts";
import { CHAIN_ID, ENTRY_POINT, FACTORY, ROUTER, TOKENS } from "../src/config.ts";
import { ENTRY_POINT_ABI, USER_OP_EVENT } from "../src/submit.ts";
import { userOpHash, type PackedUserOp } from "../src/userop.ts";
import { verifyUserOpHash } from "../../shared/pq/signer.ts";

/** The pool's own refusals (node/src/node/frame_pool.rs, Refusal), word for word, with sample values. */
export const POOL = {
  Nonce: "nonce 0: the sender's next nonce is 1, and the pool holds one pending transaction for a sender",
  MaxFee: "max_fee 5 is below the least the block's base fee needs, 9",
  PriorityFeeBelowMinimum: "max_priority_fee_per_gas 1 is below the pool's minimum 100000000000",
  PayerBalance: "the payer's balance 5 does not cover the transaction's 9",
  SenderBalance: "the sender's balance 5 does not cover the frames' value 9",
  ReplacementUnderpriced: "the replacement does not raise both max_fee and max_priority_fee_per_gas by at least 10 percent",
};

const CREATOR: Address = "0x1111111111111111111111111111111111111111";
const ROUTER_QUOTE = [{ type: "function", name: "getAmountsOut", stateMutability: "view", inputs: [{ name: "amountIn", type: "uint256" }, { name: "path", type: "address[]" }], outputs: [{ name: "amounts", type: "uint256[]" }] }] as const;
const word = (n: bigint): Hex => `0x${n.toString(16).padStart(64, "0")}`;
export const GAS_PRICE = 100_000_000_000n;
export const BASE_FEE = 7n;
export const BLOCK_TIME = 1_700_000_000n;

/** The methods MetaMask lets a Snap call through its provider (unrestrictedMethods in metamask-extension, app/scripts/controllers/permissions/specifications.ts); the permission middleware answers method-not-found for any other. */
export const UNRESTRICTED_METHODS: readonly string[] = [
  "eth_blockNumber", "eth_call", "eth_chainId", "eth_coinbase", "eth_estimateGas", "eth_feeHistory", "eth_gasPrice", "eth_getBalance", "eth_getBlockByHash", "eth_getBlockByNumber",
  "eth_getBlockTransactionCountByHash", "eth_getBlockTransactionCountByNumber", "eth_getCode", "eth_getFilterChanges", "eth_getFilterLogs", "eth_getLogs", "eth_getProof", "eth_getStorageAt",
  "eth_getTransactionByBlockHashAndIndex", "eth_getTransactionByBlockNumberAndIndex", "eth_getTransactionByHash", "eth_getTransactionCount", "eth_getTransactionReceipt",
  "eth_getUncleByBlockHashAndIndex", "eth_getUncleByBlockNumberAndIndex", "eth_getUncleCountByBlockHash", "eth_getUncleCountByBlockNumber", "eth_newBlockFilter", "eth_newFilter",
  "eth_newPendingTransactionFilter", "eth_sendRawTransaction", "eth_syncing", "eth_uninstallFilter", "net_listening", "net_peerCount", "net_version", "wallet_switchEthereumChain", "web3_clientVersion", "web3_sha3",
];

export interface SentTx { raw: Hex; from: Address; to: Address; data: Hex; value: bigint; gas: bigint; maxFeePerGas: bigint; kind: "handleOps" | "depositTo" | "other" | "frame"; hash: Hex; frame?: FrameTx; level?: Level }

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
    /** The gas of any other call the node is asked to estimate (a call from a quantum account, a transfer of the gas address); null: it reverts. */
    estimate: 50_000n as bigint | null,
    /** What eth_gasPrice answers: the base fee and a tip. */
    gasPrice: GAS_PRICE,
    /** getAmountsOut of the router: the output per unit of input for a path "in,out" (lowercase); a path that is absent has no pool. */
    pools: new Map<string, bigint>(),
    /** Tokens other than the listed ones that answer decimals and symbol. */
    metas: new Map<string, { symbol: string; decimals: number }>(),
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
    if (!UNRESTRICTED_METHODS.includes(method)) throw Object.assign(new Error(`The method "${method}" does not exist / is not available.`), { code: -32601 });
    if (st.failReads && method.startsWith("eth_get")) throw new Error("network down");
    switch (method) {
      case "eth_chainId": return `0x${st.chainId.toString(16)}`;
      case "wallet_switchEthereumChain": {
        if (st.switchResult !== "ok") throw Object.assign(new Error("Unrecognized chain ID"), { code: st.switchResult });
        st.chainId = CHAIN_ID; return null;
      }
      case "eth_gasPrice": return toHex(st.gasPrice);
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
        if (target === ROUTER && sel === "0xd06ca61f") {
          const { args } = decodeFunctionData({ abi: ROUTER_QUOTE, data });
          const rate = st.pools.get((args[1] as string[]).join(",").toLowerCase());
          if (rate === undefined) throw new Error("execution reverted");
          return encodeAbiParameters([{ type: "uint256[]" }], [[args[0], args[0] * rate]]);
        }
        const held = st.erc20s.get(target);
        const meta = TOKENS.find((t) => t.address === target) ?? st.metas.get(target);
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
        if (st.estimate === null) throw new Error("execution reverted");
        return toHex(st.estimate);
      }
      case "eth_getBlockByNumber": return { number: "0x10", timestamp: toHex(BLOCK_TIME), baseFeePerGas: toHex(BASE_FEE) };
      case "eth_sendRawTransaction": return (params[0] as string).startsWith("0x06") ? sendFrame(params[0] as Hex) : send(params[0] as Hex);
      case "eth_getTransactionReceipt": {
        const hash = params[0] as string;
        const n = (st.polls.get(hash) ?? 0) + 1; st.polls.set(hash, n);
        return n > st.mineAfterPolls ? (st.receipts.get(hash) ?? null) : null;
      }
      default: throw new Error(`unexpected method ${method}`);
    }
  }

  /** A type 0x06 transaction: read, checked as the node checks it, and kept. A refusal is an error with the node's words. */
  async function sendFrame(raw: Hex): Promise<Hex> {
    if (st.sendError) throw Object.assign(new Error(st.sendError.message), st.sendError.code === undefined ? {} : { code: st.sendError.code });
    const tx = decodeFrameTx(hexToBytes(raw));
    const bad = staticCheck(tx);
    if (bad) throw new Error(`invalid frame transaction: ${bad}`);
    if (tx.chainId !== BigInt(CHAIN_ID)) throw new Error("invalid chain id");
    const proof = tx.frames[0]!, level = (Object.keys(LEVELS) as Level[]).find((l) => DIRECT.levels[l].verifier === proof.target)!;
    const pk = proof.data.subarray(64, 64 + LEVELS[level].alg.lengths.publicKey!), sig = proof.data.subarray(64 + pk.length);
    if (directAddress(level, pk).toLowerCase() !== tx.sender) throw new Error("the proof's key is not the sender's");
    if (!LEVELS[level].alg.verify(sig, hexToBytes(sigHash(tx)), pk)) throw new Error("invalid signature");
    if (tx.nonce !== BigInt(st.txNonces.get(tx.sender) ?? 0)) throw new Error(`nonce ${tx.nonce}: the sender's next nonce is ${st.txNonces.get(tx.sender) ?? 0}, and the pool holds one pending transaction for a sender`);
    const required = feeTerms(tx, anchors(tx).maxGas, BASE_FEE).requiredMaxFee;
    if (tx.maxFee < required) throw new Error(`max_fee ${tx.maxFee} is below the least the block's base fee needs, ${required}`);
    const cost = tx.maxFee + tx.frames.reduce((n, f) => n + f.value, 0n);
    if (bal(tx.sender) < cost) throw new Error(`the payer's balance ${bal(tx.sender)} does not cover the transaction's ${cost}`);
    const hash = txHash(tx);
    st.txNonces.set(tx.sender, (st.txNonces.get(tx.sender) ?? 0) + 1);
    if (tx.nonce === 0n) st.deployed.add(tx.sender);
    st.sent.push({ raw, from: getAddress(tx.sender), to: getAddress(tx.sender), data: "0x", value: 0n, gas: 0n, maxFeePerGas: tx.maxFee, kind: "frame", hash, frame: tx, level });
    st.receipts.set(hash, { status: "0x1", type: "0x6", transactionHash: hash, logs: [] });
    return hash;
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
