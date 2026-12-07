// The deployment the post-quantum account lives on: Ostia TestNet (chain 770101), values checked on the chain on 2026-12-07. The Snap and any app that builds operations read them from here.
import type { Address } from "viem";

export const CHAIN_ID = 770101;
export const NETWORK = {
  name: "Ostia TestNet",
  rpc: "https://ostia.testnet.romeprotocol.xyz/rpc",
  explorer: "https://ostia.testnet.romeprotocol.xyz",
  coin: { name: "tROME", symbol: "tROME", decimals: 18 },
} as const;

/** The public bundler (the front relays a first-use operation as a direct handleOps; every later operation goes to Rundler). CORS is open. */
export const BUNDLER_URL = "https://ostia.testnet.romeprotocol.xyz/bundler";

/** EntryPoint v0.9 (not the canonical 0x4337... address), the factory and the validator. */
export const ENTRY_POINT: Address = "0x3727f1a34a72c573f3420713197e5df5e2cf19d2";
export const FACTORY: Address = "0xb7773d6f5bef02e3bf84c5e406f6561368c0558d";
export const VALIDATOR: Address = "0x650732b07cdb78ecb0fc10c9040a0dd594a6f15b";

/** The gas of a real run on TestNet: call 200000, verification 600000, preVerification 150000 (the bundler needs at least 120060 for an ML-DSA-65 signature). */
export const GAS = {
  call: 200_000n,
  verification: 600_000n,
  preVerification: 150_000n,
  /** First use: the account is created inside the operation (the factory's own test keeps that under 1,000,000 gas) and the init code adds calldata. */
  verificationCreate: 1_800_000n,
  preVerificationCreate: 200_000n,
} as const;

/** The nonce key of the account's default validator (read it with getNonce(account, 0)). */
export const NONCE_KEY = 0n;
