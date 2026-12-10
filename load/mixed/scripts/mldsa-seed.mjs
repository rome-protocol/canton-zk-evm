// Seed step for the ML-DSA wallets: the CREATE2 factory (once), then for each wallet its frame account at the address the factory gives it, funded before it is made
// (the account's code refuses a plain transfer). The keys are in keys/mldsa.json (0600, never printed). The accounts' nonces start at 1.
import { ethers } from "ethers";
import { state, save, step, done, log, provider, RUN } from "./lib.mjs";
import { KINDS, namesOf, mldsaKeys, accountOf, deployCall, initcode } from "./mldsa.mjs";

export const mldsaNames = (M) => KINDS.flatMap((k) => namesOf(k, M.mldsa.walletsPerKind));
export const mldsaKeysOf = (M, create = false) => mldsaKeys(`${RUN}/keys/mldsa.json`, mldsaNames(M), create);

export async function seedMldsa(d, M) {
  const keys = mldsaKeysOf(M, true);
  await step("mldsa-factory", async () => {
    const rc = await done("deploy the frame accounts' CREATE2 factory", d.sendTransaction({ data: initcode("factory"), gasLimit: 200_000 }));
    state.mldsa = { factory: rc.contractAddress };
    return rc;
  });
  const factory = state.mldsa.factory;
  const todo = Object.values(keys).filter((k) => !state.steps[`mldsa-${k.name}`]);
  if (!todo.length) return;
  // every send goes out first, in nonce order (the funding before the account is made); the last one's receipt shows the rest are in
  let nonce = await provider.getTransactionCount(d.address, "pending"), last;
  for (const k of todo) {
    await d.sendTransaction({ to: accountOf(factory, k), value: ethers.parseEther(M.mldsa.tromeEach), gasLimit: 30_000, nonce: nonce++ });
    last = await d.sendTransaction({ to: factory, data: deployCall(k), gasLimit: 200_000, nonce: nonce++ });
  }
  const rc = await done(`fund and make ${todo.length} frame accounts`, Promise.resolve(last));
  for (const k of todo) {
    if ((await provider.getCode(accountOf(factory, k))).length <= 2) throw new Error(`${k.name}: the frame account was not made`);
    state.steps[`mldsa-${k.name}`] = { tx: rc.hash, block: rc.blockNumber };
  }
  save();
  log(`${todo.length} ML-DSA frame accounts made and funded`);
}
