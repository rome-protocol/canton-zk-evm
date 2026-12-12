import { stringToHex } from "viem";
import { injected, noWalletWords, walletWords } from "../wallet.ts";
import type { FaucetClient } from "./faucet-client.ts";

/** Gets the message the faucet makes for this account and has the visitor's wallet sign it (personal_sign). `error` is what to show when it cannot be done. */
export async function signChallenge(client: Pick<FaucetClient, "challenge">, account: string): Promise<{ message: string; signature: string } | { error: string }> {
  const wallet = injected();
  if (!wallet) return { error: noWalletWords() };
  const made = await client.challenge(account);
  if (made.kind !== "message") return { error: made.message };
  try {
    const signature = await wallet.request({ method: "personal_sign", params: [stringToHex(made.message), account] });
    return typeof signature === "string" ? { message: made.message, signature } : { error: "The wallet did not sign." };
  } catch (e) {
    return { error: walletWords(e) };
  }
}
