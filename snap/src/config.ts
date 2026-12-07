// Everything that is a setting of the Snap is in this file. The values are Ostia TestNet's (chain 770101), checked on the chain on 2026-12-07.
// OSTIA_RPC_URL is replaced at build time (snaps.config.ts); the Snap's tests build it with the address of their fake node.
import type { Address } from "viem";

export const CHAIN_ID = 770101;
/** The CAIP-2 scope of the account. */
export const SCOPE = `eip155:${CHAIN_ID}` as const;
export const NETWORK = {
  name: "Ostia TestNet",
  rpc: "https://ostia.testnet.romeprotocol.xyz/rpc",
  explorer: "https://ostia.testnet.romeprotocol.xyz",
  coin: { name: "tROME", symbol: "tROME", decimals: 18 },
} as const;

export const RPC_URL: string = process.env.OSTIA_RPC_URL || NETWORK.rpc;
/** The bundler MetaMask sends the signed operation to. For a first operation it relays a direct handleOps (bundler/README.md). */
export const BUNDLER_URL: string = process.env.OSTIA_BUNDLER_URL || "https://ostia.testnet.romeprotocol.xyz/bundler";

/** EntryPoint v0.9 (the spec's address is not the canonical 0x4337...), the factory and the validator of phase 4. */
export const ENTRY_POINT: Address = "0x3727f1a34a72c573f3420713197e5df5e2cf19d2";
export const FACTORY: Address = "0xb7773d6f5bef02e3bf84c5e406f6561368c0558d";
export const VALIDATOR: Address = "0x650732b07cdb78ecb0fc10c9040a0dd594a6f15b";

/** The gas of a real operation on TestNet: call 200000, verification 600000, preVerification 150000 (the bundler needs at least 120060 for an ML-DSA-65 signature). */
export const GAS = {
  call: 200_000n,
  verification: 600_000n,
  preVerification: 150_000n,
  /** First use: the account is created inside the operation (the factory's own test keeps that under 1,000,000 gas) and the init code adds calldata. */
  verificationCreate: 1_800_000n,
  preVerificationCreate: 200_000n,
} as const;

/** The nonce key of the account's default validator (read it with EntryPoint.getNonce(account, 0)). */
export const NONCE_KEY = 0n;
