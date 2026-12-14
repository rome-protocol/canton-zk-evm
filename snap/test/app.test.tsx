import { entropyToMnemonic } from "@scure/bip39";
import { wordlist } from "@scure/bip39/wordlists/english.js";
import { beforeEach, describe, expect, it } from "vitest";
import { pickPositions } from "../src/app.tsx";
import { CHAIN_ID, READ_TAG, TOKENS } from "../src/config.ts";
import { seedFromHex, seedToPhrase } from "../src/seed.ts";
import { find, hasButton } from "./helpers.ts";
import { harness, holdVectorKey, text, vectorAddress, vectorSeed, wordsOf, type Harness } from "./harness.ts";

const TROME = 10n ** 18n;
const CC = TOKENS.find((t) => t.symbol === "CC")!;

/** Creates a key the way a person does: show the words, check them. Gives the 24 words. */
export async function createKey(h: Harness): Promise<string[]> {
  const shown = await h.click("new-key");
  const words = wordsOf(shown);
  await h.click("words-written");
  const check = await h.click("show-words-again").then(() => h.click("words-written"));
  const positions = find(check!.ui as never, (e) => e.type === "Input").map((e) => Number(String(e.props.name).slice(5)));
  await h.submit("check-form", Object.fromEntries(positions.map((p) => [`word-${p}`, words[p - 1]])));
  return words;
}

let h: Harness;
beforeEach(() => { h = harness(); });

describe("step 1: the key", () => {
  it("opens on the choice of a new key or the person's own 24 words, with nothing stored", async () => {
    const s = await h.app.home();
    expect(hasButton(s.ui, "new-key")).toBe(true);
    expect(hasButton(s.ui, "have-words")).toBe(true);
    expect(text(s)).toMatch(/Step 1 of 3/);
    expect(text(s)).toMatch(/same 24 words as on the Swap/);
    expect(h.state).toEqual({});
  });

  it("shows 24 numbered words, keeps them only as pending, and asks for 3 of them", async () => {
    const shown = await h.click("new-key");
    expect(wordsOf(shown)).toHaveLength(24);
    expect(text(shown)).toMatch(/Write down your 24 words/);
    expect(h.state.seed).toBeUndefined();
    expect(h.state.pending?.positions).toHaveLength(3);
    const check = await h.click("words-written");
    const fields = find(check!.ui as never, (e) => e.type === "Input");
    expect(fields).toHaveLength(3);
    expect(fields.map((f) => f.props.name)).toEqual(h.state.pending!.positions.map((p) => `word-${p}`));
  });

  it("refuses a wrong word and keeps no key; accepts the right words and then keeps it, with the account on screen and no gas key made", async () => {
    const words = wordsOf(await h.click("new-key"));
    await h.click("words-written");
    const [a, b, c] = h.state.pending!.positions as [number, number, number];
    const bad = await h.submit("check-form", { [`word-${a}`]: words[a - 1], [`word-${b}`]: "wrong", [`word-${c}`]: "" });
    expect(text(bad)).toContain(`That is not word ${b}`);
    expect(text(bad)).toContain(`Type word ${c}`);
    expect(h.state.seed).toBeUndefined();
    const ok = await h.submit("check-form", { [`word-${a}`]: ` ${words[a - 1]!.toUpperCase()} `, [`word-${b}`]: words[b - 1], [`word-${c}`]: words[c - 1] });
    expect(h.state.seed).toBeDefined();
    expect(h.state.pending).toBeUndefined();
    expect(h.state.gasKey).toBeUndefined();
    expect(seedToPhrase(seedFromHex(h.state.seed!)).split(" ")).toEqual(words);
    expect(text(ok)).toMatch(/Your key is kept/);
    expect(text(ok)).toContain(h.account());
  });

  it("drops a new key whose words were never checked when the home page is opened again", async () => {
    await h.click("new-key");
    expect(h.state.pending).toBeDefined();
    const s = await h.app.home();
    expect(h.state.pending).toBeUndefined();
    expect(hasButton(s.ui, "new-key")).toBe(true);
  });

  it("forgets a new key that was cancelled", async () => {
    await h.click("new-key");
    const s = await h.click("cancel-create");
    expect(h.state.pending).toBeUndefined();
    expect(hasButton(s!.ui, "new-key")).toBe(true);
  });

  it("restores the same account from the same 24 words, on any Snap", async () => {
    const phrase = seedToPhrase(vectorSeed("mldsa65"));
    await h.click("have-words");
    const s = await h.submit("import-form", { phrase });
    expect(text(s)).toMatch(/same account as the Swap/);
    expect(text(s)).toContain(vectorAddress("mldsa65"));
    const other = harness();
    await other.submit("import-form", { phrase });
    expect(text(await other.click("refresh"))).toContain(vectorAddress("mldsa65"));
  });

  it("says plainly when the words are not a valid phrase, and keeps nothing", async () => {
    const bad = await h.submit("import-form", { phrase: "one two three" });
    expect(text(bad)).toMatch(/not 24 words of the list with a good checksum/);
    expect(h.state.seed).toBeUndefined();
    const swapped = seedToPhrase(vectorSeed("mldsa65")).split(" ").reverse().join(" ");
    expect(text(await h.submit("import-form", { phrase: swapped }))).toMatch(/good checksum/);
  });

  it("does not overwrite a key it holds with another one", async () => {
    await createKey(h);
    const before = h.state.seed;
    const s = await h.submit("import-form", { phrase: entropyToMnemonic(crypto.getRandomValues(new Uint8Array(32)), wordlist) });
    expect(text(s)).toMatch(/already holds another key/);
    expect(h.state.seed).toBe(before);
  });

  it("picks three different places among the 24, in order", () => {
    expect(pickPositions(Uint8Array.from([5, 11, 5, 17, 3]))).toEqual([6, 12, 18]);
    expect(pickPositions(new Uint8Array(0))).toEqual([1, 2, 3]);
  });
});

describe("step 2: the account and its funding (the home page)", () => {
  it("asks to switch to Ostia on another network, explains how to add it, and works after the switch", async () => {
    await createKey(h);
    h.fake.st.chainId = 1;
    const s = await h.click("refresh");
    expect(text(s)).toMatch(/Switch to Ostia TestNet/);
    expect(text(s)).toMatch(/cannot add a network/i);
    expect(text(s)).toContain(String(CHAIN_ID));
    expect(find(s!.ui as never, (e) => e.type === "Button" && e.props.name === "open-send")[0]!.props.disabled).toBe(true);
    const after = await h.click("switch-network");
    expect(h.fake.st.calls.some((c) => c.method === "wallet_switchEthereumChain" && JSON.stringify(c.params) === '[{"chainId":"0xbc035"}]')).toBe(true);
    expect(text(after)).toMatch(/Your quantum account/);
    expect(text(after)).not.toMatch(/Switch to Ostia TestNet/);
  });

  it("says the network is missing when MetaMask has never heard of Ostia", async () => {
    await createKey(h);
    h.fake.st.chainId = 1; h.fake.st.switchResult = 4902;
    const s = await h.click("switch-network");
    expect(text(s)).toMatch(/not in your MetaMask yet/);
    expect(text(s)).toMatch(/add the network by hand/);
  });

  it("shows the account of the key at once, worked out from the key (no read of the chain for it), its balances, and no gas address, no fee deposit", async () => {
    holdVectorKey(h);
    const account = vectorAddress("mldsa65");
    h.fake.fund(account, 25n * TROME / 10n);
    h.fake.setToken(CC.address, account, 5n * 10n ** 10n);
    h.fake.st.calls.length = 0;
    const s = await h.click("refresh");
    const t = text(s);
    expect(t).toContain(account);
    expect(t).toMatch(/tROME\n2\.5/);
    expect(t).toMatch(/CC\n5/);
    expect(t).toMatch(/Step 3 of 3/);
    expect(t).not.toMatch(/gas address|Gas address|Fee deposit/);
    expect(h.state.gasKey).toBeUndefined();
    expect(h.fake.st.calls.some((c) => c.method === "eth_call" && JSON.stringify(c.params).includes("0x09ccb880"))).toBe(false); // senderCreator
  });

  it("tells a person with no tROME in the account to fund it first, and is ready once it holds some", async () => {
    holdVectorKey(h);
    const s = await h.click("refresh");
    expect(text(s)).toMatch(/Fund the account first/);
    expect(text(s)).toMatch(/faucet/i);
    h.fake.fund(vectorAddress("mldsa65"), TROME);
    expect(text(await h.click("refresh"))).toMatch(/Ready to send/);
  });

  it("tells a person who funds an account that exists that only a sender that estimates gas can, and not before it exists", async () => {
    holdVectorKey(h);
    expect(text(await h.click("refresh"))).not.toMatch(/21,000/);
    h.fake.st.deployed.add(vectorAddress("mldsa65").toLowerCase());
    const s = text(await h.click("refresh"));
    expect(s).toMatch(/Fund the account first/);
    expect(s).toMatch(/only a sender that estimates gas can fund it/);
    expect(s).toMatch(/21,000 gas fails/);
  });

  it("a Refresh right after the account was funded shows the funds, though the wallet's provider still answers \"latest\" from an older block", async () => {
    holdVectorKey(h);
    expect(text(await h.click("refresh"))).toMatch(/Fund the account first/);
    h.fake.st.staleLatest = new Map(); // the provider's tracker has not seen the new block yet
    h.fake.fund(vectorAddress("mldsa65"), TROME);
    const after = text(await h.click("refresh"));
    expect(after).toMatch(/tROME\n1\n/);
    expect(after).toMatch(/Ready to send/);
  });

  it("every balance and contract read of the Snap asks for the block the Snap reads, never \"latest\"", async () => {
    holdVectorKey(h);
    h.fake.st.calls.length = 0;
    await h.click("refresh");
    const reads = h.fake.st.calls.filter((c) => c.method === "eth_getBalance" || c.method === "eth_getCode" || c.method === "eth_call");
    expect(reads.length).toBeGreaterThan(3);
    for (const r of reads) expect(r.params[r.params.length - 1], `${r.method} ${JSON.stringify(r.params[0])}`).toBe(READ_TAG);
  });

  it("shows the 24 words again on request, in a window of their own, and changes nothing", async () => {
    const words = await createKey(h);
    expect(await h.click("reveal-words")).toBeNull();
    expect(h.alerts[0]).toContain(`1. ${words[0]}`);
    expect(h.alerts[0]).toContain(`24. ${words[23]}`);
  });

  it("removes the key only after the person approves, and keeps the gas key of 0.2.x; the confirmation opens over the home page, so nothing is shown on it afterwards", async () => {
    holdVectorKey(h, "mldsa65", { gasKey: `0x${"11".repeat(32)}`, level: "mldsa87" });
    h.approve = false;
    expect(await h.click("remove-key")).toBeNull();
    expect(h.state.seed).toBeDefined();
    expect(h.notices).toHaveLength(0);
    h.approve = true;
    expect(await h.click("remove-key")).toBeNull();
    expect(h.homeDeleted).toBe(true);
    expect(h.state.seed).toBeUndefined();
    expect(h.state.level).toBeUndefined();
    expect(h.state.gasKey).toBe(`0x${"11".repeat(32)}`);
    expect(h.notices).toEqual(["Key removed from this Snap."]);
    expect(h.dialogs[0]).toMatch(/24 words bring it back/);
    expect(h.dialogs[0]).toMatch(/gas address/);
    expect(hasButton((await h.app.home()).ui, "new-key")).toBe(true);
  });

  it("opens the home page with a plain message when the network cannot be read, and still shows the account", async () => {
    await createKey(h);
    h.fake.st.failReads = true;
    const s = await h.app.home();
    expect(text(s)).toMatch(/Something went wrong/);
    expect(text(s)).toContain(h.account());
    expect(hasButton(s.ui, "refresh")).toBe(true);
  });
});

describe("the level", () => {
  it("is ML-DSA-65 when the state names none, and the choice of ML-DSA-87 shows that level's account, which the same words give", async () => {
    holdVectorKey(h);
    const first = await h.click("refresh");
    expect(text(first)).toContain(vectorAddress("mldsa65"));
    expect(find(first!.ui as never, (e) => e.type === "Button" && e.props.name === "level-mldsa65")[0]!.props.disabled).toBe(true);
    expect(hasButton(first!.ui, "level-mldsa44")).toBe(false);
    const second = await h.click("level-mldsa87");
    expect(h.state.level).toBe("mldsa87");
    expect(text(second)).toContain(vectorAddress("mldsa87"));
    expect(text(second)).not.toContain(vectorAddress("mldsa65"));
    expect(text(await h.click("level-mldsa65"))).toContain(vectorAddress("mldsa65"));
  });

  it("offers the Snap's own two levels, whatever the template file holds", async () => {
    const { LEVELS_OFFERED } = await import("../src/config.ts");
    expect(LEVELS_OFFERED).toEqual(["mldsa65", "mldsa87"]);
  });
});

describe("a screen never carries a secret", () => {
  it("shows no seed and no 24 words on the account home page", async () => {
    const words = await createKey(h);
    const s = await h.click("refresh");
    expect(text(s)).not.toContain(h.state.seed!);
    expect(text(s)).not.toContain(words[0] + " " + words[1]);
    expect(JSON.stringify(s!.ctx)).not.toContain(h.state.seed!);
  });
});
