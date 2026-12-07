// The keyring: one ERC-4337 account per seed. The seed is kept only in the Snap's encrypted state (snap_manageState); an account object, which MetaMask and dapps see, holds none of it.
import { EthAccountType, EthMethod, KeyringEvent, type Keyring, type KeyringAccount, type KeyringRequest, type KeyringResponse } from "@metamask/keyring-api";
import { MethodNotSupportedError } from "@metamask/keyring-snap-sdk";
import type { Json } from "@metamask/utils";
import { getAddress, isAddress, isHex, type Address, type Hex } from "viem";
import { accountAddress, keyFromSeed, phraseToSeed, publicKeyHash, seedFromHex, seedToHex, seedToPhrase, signHash, toHex } from "./account.ts";
import type { Chain } from "./chain.ts";
import { BUNDLER_URL, ENTRY_POINT, FACTORY, CHAIN_ID, GAS, SCOPE } from "./config.ts";
import { DUMMY_SIGNATURE, executeCallData, initCodeFor, packUserOp, userOpHash, type UserOp } from "./userop.ts";

export interface StoredAccount { seed: string; account: KeyringAccount }
export interface State { accounts: Record<string, StoredAccount> }
export const EMPTY_STATE: State = { accounts: {} };

export interface Deps {
  chain: Chain;
  load(): Promise<State>;
  save(state: State): Promise<void>;
  /** Shows the new account's 24 words once; true when the person confirms they have kept them. */
  showNewPhrase(phrase: string): Promise<boolean>;
  /** Asks for the 24 words inside the Snap (the page never sees them); null when cancelled. */
  askPhrase(): Promise<string | null>;
  confirmRemove(address: Address): Promise<boolean>;
  randomBytes(n: number): Uint8Array;
  emit(event: KeyringEvent, data: Record<string, Json>): Promise<void>;
}

const METHODS = [EthMethod.PrepareUserOperation, EthMethod.PatchUserOperation, EthMethod.SignUserOperation];
const hexNum = (n: bigint): string => `0x${n.toString(16)}`;
const big = (v: unknown, what: string): bigint => {
  if (typeof v !== "string" || !/^0x[0-9a-fA-F]*$/.test(v)) throw new Error(`${what} must be a hex string.`);
  return v === "0x" ? 0n : BigInt(v);
};

/** A version-4 UUID from the Snap's random bytes. */
export function uuid4(bytes: Uint8Array): string {
  const b = Uint8Array.from(bytes.slice(0, 16));
  b[6] = (b[6]! & 0x0f) | 0x40; b[8] = (b[8]! & 0x3f) | 0x80;
  const h = Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("");
  return `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20)}`;
}

export class PqKeyring implements Keyring {
  private readonly deps: Deps;
  constructor(deps: Deps) { this.deps = deps; }

  async listAccounts(): Promise<KeyringAccount[]> {
    return Object.values((await this.deps.load()).accounts).map((s) => s.account);
  }

  async getAccount(id: string): Promise<KeyringAccount | undefined> {
    return (await this.deps.load()).accounts[id]?.account;
  }

  /** options.mode: "create" (default; a new seed, its 24 words shown once in a Snap dialog) or "import" (the 24 words typed into a Snap dialog). Nothing secret travels through the options or the account. */
  async createAccount(options: Record<string, Json> = {}): Promise<KeyringAccount> {
    const mode = options.mode ?? "create";
    let seed: Uint8Array;
    if (mode === "create") {
      seed = this.deps.randomBytes(32);
      if (!(await this.deps.showNewPhrase(seedToPhrase(seed)))) throw new Error("The account was not created: the 24 words were not confirmed.");
    } else if (mode === "import") {
      const phrase = await this.deps.askPhrase();
      if (phrase === null) throw new Error("The import was cancelled.");
      const s = phraseToSeed(phrase);
      if (!s) throw new Error("That is not 24 words of the list with a good checksum.");
      seed = s;
    } else throw new Error(`Unknown mode ${JSON.stringify(mode)}: use "create" or "import".`);

    const key = keyFromSeed(seed);
    const address = await accountAddress(this.deps.chain, key);
    const state = await this.deps.load();
    const stored = Object.values(state.accounts).find((s) => s.account.address.toLowerCase() === address.toLowerCase());
    if (stored) {
      // MetaMask drops an account from its list even when the removal is rejected here (the seed stays): announce the stored one again.
      try { await this.deps.emit(KeyringEvent.AccountCreated, { account: stored.account as unknown as Json, accountNameSuggestion: "Ostia PQ account" }); }
      catch (e) { throw new Error(`The account ${address} is already in this Snap. MetaMask did not list it again: ${e instanceof Error ? e.message : String(e)}`); }
      return stored.account;
    }
    const account: KeyringAccount = {
      id: uuid4(this.deps.randomBytes(16)), address, type: EthAccountType.Erc4337, scopes: [SCOPE], methods: [...METHODS],
      options: { entryPoint: ENTRY_POINT, factory: FACTORY, publicKeyHash: publicKeyHash(key.publicKey) },
    };
    // MetaMask is told first: if it refuses the account, no seed is kept.
    await this.deps.emit(KeyringEvent.AccountCreated, { account: account as unknown as Json, accountNameSuggestion: "Ostia PQ account" });
    await this.deps.save({ accounts: { ...state.accounts, [account.id]: { seed: seedToHex(seed), account } } });
    return account;
  }

  async filterAccountChains(_id: string, chains: string[]): Promise<string[]> {
    return chains.filter((c) => c === SCOPE);
  }

  async updateAccount(): Promise<void> {
    throw new Error("An Ostia PQ account cannot be changed.");
  }

  /** The seed leaves the Snap's state here: the person confirms in a Snap dialog and is told the 24 words restore it. */
  async deleteAccount(id: string): Promise<void> {
    const state = await this.deps.load();
    const stored = state.accounts[id];
    if (!stored) return;
    if (!(await this.deps.confirmRemove(stored.account.address as Address))) throw new Error("The account was not removed.");
    const { [id]: _gone, ...rest } = state.accounts;
    await this.deps.save({ accounts: rest });
  }

  async submitRequest(request: KeyringRequest): Promise<KeyringResponse> {
    const stored = (await this.deps.load()).accounts[request.account];
    if (!stored) throw new Error(`Account '${request.account}' not found.`);
    const { method, params } = request.request as { method: string; params?: Json };
    const list = Array.isArray(params) ? params : [];
    switch (method) {
      case EthMethod.PrepareUserOperation: return { pending: false, result: (await this.prepare(stored, list)) as unknown as Json };
      case EthMethod.PatchUserOperation: return { pending: false, result: { paymasterAndData: "0x" } };
      case EthMethod.SignUserOperation: return { pending: false, result: this.sign(stored, list) };
      default: throw new MethodNotSupportedError(method);
    }
  }

  /** callData = the account's execute for the dapp's to/value/data; the nonce and the gas as a real run on TestNet; the init code (factory + createAccount(key)) while the account has no code; the bundler's URL. */
  private async prepare(stored: StoredAccount, params: Json[]) {
    if (params.length !== 1) throw new Error("One transaction per operation is supported.");
    const tx = params[0] as { to?: unknown; value?: unknown; data?: unknown };
    if (typeof tx.to !== "string" || !isAddress(tx.to, { strict: false })) throw new Error("The transaction needs a recipient address.");
    const to = getAddress(tx.to);
    const value = tx.value === undefined || tx.value === null ? 0n : big(tx.value, "value");
    const data = tx.data === undefined || tx.data === null || tx.data === "" ? "0x" : (tx.data as string);
    if (!isHex(data) || data.length % 2 !== 0) throw new Error("The transaction's data is not hex bytes.");
    const account = stored.account.address as Address;
    const chain = this.deps.chain;
    const [nonce, deployed, inner] = await Promise.all([chain.nonce(account), chain.hasCode(account), chain.estimateCall(account, to, value, data as Hex)]);
    const initCode: Hex = deployed ? "0x" : initCodeFor(FACTORY, toHex(keyFromSeed(seedFromHex(stored.seed)).publicKey));
    // The 200,000 call gas is the floor; a bigger inner call (a swap) gets its estimate with a margin and the execute overhead.
    const call = inner === null ? GAS.call : (inner * 13n) / 10n + 80_000n;
    return {
      nonce: hexNum(nonce), initCode, callData: executeCallData(to, value, data as Hex),
      dummyPaymasterAndData: "0x", dummySignature: DUMMY_SIGNATURE, bundlerUrl: BUNDLER_URL,
      gasLimits: {
        callGasLimit: hexNum(call > GAS.call ? call : GAS.call),
        verificationGasLimit: hexNum(deployed ? GAS.verification : GAS.verificationCreate),
        preVerificationGas: hexNum(deployed ? GAS.preVerification : GAS.preVerificationCreate),
      },
    };
  }

  /** Signs only an operation of this account that uses no paymaster and whose init code is empty or exactly this account's own. */
  private sign(stored: StoredAccount, params: Json[]): string {
    const op = params[0] as unknown as UserOp | undefined;
    if (!op || typeof op !== "object") throw new Error("The operation is missing.");
    const packed = packUserOp({ ...op, signature: "0x" });
    if (packed.sender.toLowerCase() !== stored.account.address.toLowerCase()) throw new Error("The operation is not from this account.");
    const seed = seedFromHex(stored.seed);
    if (packed.initCode !== "0x" && packed.initCode !== initCodeFor(FACTORY, toHex(keyFromSeed(seed).publicKey)).toLowerCase()) throw new Error("The init code is not this account's own.");
    return signHash(seed, userOpHash(packed, ENTRY_POINT, CHAIN_ID));
  }
}
