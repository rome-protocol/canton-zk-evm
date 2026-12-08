// @vitest-environment jsdom
import { screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { SignatureOperation, TxSignature } from "../api.ts";
import { REST_FIELDS } from "../../server/rest/fields.ts";
import { addr, fakeApi, hash, renderApp, reply, route, tx, type Reply } from "../test-utils.tsx";

const ENTRY_POINT = "0x3727f1a34a72c573f3420713197e5df5e2cf19d2", VALIDATOR = "0x650732b07cdb78ecb0fc10c9040a0dd594a6f15b";
const SIGNATURE = "0xf21dde4b955c6b26ff" + "ab".repeat(3309 - 9);
const R = "0xc9040999951ed12a68b49c29825aba1a98d12ba0f25836445da151cc1a19feed", S = "0x27cf7d06365ac4e2c27586eabe8078acf87a2b306ebc6c205ae8e22141e5737b";

export const operation = (over: Partial<SignatureOperation> = {}): SignatureOperation => ({
  index: 0, sender: addr(0xa1), quantumAccount: true, createdHere: false, scheme: "ML-DSA-65", quantumSafe: true, signatureBytes: 3309, signature: SIGNATURE, userOpHash: hash(0x07), checkedOnChain: true, success: true, ...over,
});
/** The answer of /api/txs/:hash/signature for a bundle with one Quantum Safe operation. */
export const quantumSignature = (over: Partial<TxSignature> = {}): TxSignature => ({
  hash: hash(0xf6), quantumSafe: true,
  transaction: { scheme: "ECDSA (secp256k1)", quantumSafe: false, signer: addr(0x5b), type: 2, yParity: 1, v: "1", r: R, s: S },
  bundle: { entryPoint: ENTRY_POINT, validator: VALIDATOR, through: 21, operationCount: 1, truncated: false, operations: [operation()] },
  ...over,
});
const plainSignature = (): TxSignature => quantumSignature({ quantumSafe: false, bundle: null });

async function open(answer: () => Reply) {
  const calls = fakeApi(route({ tx: () => reply(tx()), txSignature: answer }));
  renderApp(`/tx/${hash(0xf6)}`);
  await screen.findByRole("heading", { name: "Transaction" });
  return calls;
}
const line = () => document.querySelector(".sig-line") as HTMLElement;
const card = async () => within(await screen.findByRole("region", { name: "Signature" }));

describe("the recorded answer", () => {
  it("holds the fields the server's answer names, so that the page is tested on what it will get", () => {
    const q = quantumSignature();
    expect(Object.keys(q).sort()).toEqual([...REST_FIELDS.signature].sort());
    expect(Object.keys(q.transaction).sort()).toEqual([...REST_FIELDS.signatureTransaction].sort());
    expect(Object.keys(q.bundle!).sort()).toEqual([...REST_FIELDS.signatureBundle].sort());
    expect(Object.keys(q.bundle!.operations[0]!).sort()).toEqual([...REST_FIELDS.signatureOperation].sort());
  });
});

describe("the line near the top of a transaction", () => {
  it("says yes when an operation in the bundle is from a Quantum Safe account, and that the bundler's own key is an ordinary one", async () => {
    await open(() => reply(quantumSignature()));
    await waitFor(() => expect(line()).toHaveAttribute("data-state", "read"));
    expect(line()).toHaveTextContent("Quantum-safe signature: Yes");
    expect(within(line()).getByText("Yes").closest("[data-quantum-safe]")).toHaveAttribute("data-quantum-safe", "yes");
    expect(line()).toHaveTextContent("The transaction itself was submitted by the bundler with an ordinary key (ECDSA)");
  });

  it("says no for a transaction signed with ECDSA only, and why", async () => {
    await open(() => reply(plainSignature()));
    await waitFor(() => expect(line()).toHaveAttribute("data-state", "read"));
    expect(line()).toHaveTextContent("Quantum-safe signature: No");
    expect(within(line()).getByText("No").closest("[data-quantum-safe]")).toHaveAttribute("data-quantum-safe", "no");
    expect(line()).toHaveTextContent("a large quantum computer could break");
  });

  it("says no, and that no operation is from a Quantum Safe account, for a bundle of ordinary accounts", async () => {
    await open(() => reply(quantumSignature({ quantumSafe: false, bundle: { ...quantumSignature().bundle!, operations: [operation({ quantumAccount: false, scheme: null, quantumSafe: false, signatureBytes: 65 })] } })));
    await waitFor(() => expect(line()).toHaveAttribute("data-state", "read"));
    expect(line()).toHaveTextContent("Quantum-safe signature: No");
    expect(line()).toHaveTextContent("No operation in this bundle is from a Quantum Safe account");
  });

  it("says not known yet, never no, when an operation's account is not counted yet and none is quantum-safe", async () => {
    await open(() => reply(quantumSignature({ quantumSafe: null, bundle: { ...quantumSignature().bundle!, operations: [operation({ quantumAccount: null, scheme: null, quantumSafe: false, signatureBytes: 65 })] } })));
    await waitFor(() => expect(line()).toHaveAttribute("data-state", "read"));
    expect(line()).toHaveTextContent("Quantum-safe signature: not known yet");
    expect(line()).not.toHaveTextContent("No");
    expect(line().querySelector("[data-quantum-safe]")).toHaveAttribute("data-quantum-safe", "unknown");
    expect(line()).not.toHaveTextContent("No operation in this bundle is from a Quantum Safe account");
  });

  it("says no operation carries an ML-DSA-65 signature, not that no account is quantum safe, for a counted Quantum Safe account whose signature is not that size", async () => {
    await open(() => reply(quantumSignature({ quantumSafe: false, bundle: { ...quantumSignature().bundle!, operations: [operation({ quantumAccount: true, scheme: null, quantumSafe: false, signatureBytes: 64, signature: "0x" + "22".repeat(64) })] } })));
    await waitFor(() => expect(line()).toHaveAttribute("data-state", "read"));
    expect(line()).toHaveTextContent("Quantum-safe signature: No");
    expect(line()).toHaveTextContent("No operation in this bundle carries an ML-DSA-65 signature");
    expect(line()).not.toHaveTextContent("is from a Quantum Safe account");
  });

  it("does not say no operation is from a Quantum Safe account for a bundle that lists only its first operations", async () => {
    const ops = Array.from({ length: 20 }, (_, i) => operation({ index: i, quantumAccount: false, scheme: null, quantumSafe: false, signatureBytes: 65 }));
    await open(() => reply(quantumSignature({ quantumSafe: false, bundle: { ...quantumSignature().bundle!, operationCount: 21, truncated: true, operations: ops } })));
    await waitFor(() => expect(line()).toHaveAttribute("data-state", "read"));
    expect(line()).toHaveTextContent("Quantum-safe signature: No");
    expect(line()).toHaveTextContent("No operation in this bundle carries an ML-DSA-65 signature");
    expect(line()).not.toHaveTextContent("is from a Quantum Safe account");
  });

  it("says that it cannot be read when the answer fails, and does not say no", async () => {
    await open(() => reply({ error: "x" }, 502));
    await waitFor(() => expect(line()).toHaveAttribute("data-state", "failed"));
    expect(line()).toHaveTextContent("cannot be read right now");
    expect(line()).not.toHaveTextContent("No");
  });
});

describe("the Signature section", () => {
  it("shows the transaction's own signature: ECDSA on secp256k1, not quantum-safe, its signer, and yParity, v, r and s", async () => {
    await open(() => reply(plainSignature()));
    const c = await card();
    const value = (label: string) => c.getByText(label, { selector: "dt" }).nextElementSibling as HTMLElement;
    await waitFor(() => expect(value("Scheme")).toHaveTextContent("ECDSA (secp256k1)"));
    expect(value("Quantum-safe")).toHaveTextContent("No");
    expect(value("Quantum-safe")).toHaveTextContent("could forge ECDSA signatures");
    expect(within(value("Signer")).getByRole("link", { name: addr(0x5b) })).toHaveAttribute("href", `/address/${addr(0x5b)}`);
    expect(value("yParity, v")).toHaveTextContent("1, 1");
    expect(value("r")).toHaveTextContent(R);
    expect(value("s")).toHaveTextContent(S);
    expect(screen.queryByText(/Operations in this bundle/)).toBeNull();
  });

  it("lists each operation of a bundle: its account, ML-DSA-65, the signature's size and hex, its hash, that the chain checked it, and its result", async () => {
    await open(() => reply(quantumSignature()));
    const op = within(await screen.findByRole("group", { name: "Operation 1 of 1" }));
    const value = (label: string) => op.getByText(label, { selector: "dt" }).nextElementSibling as HTMLElement;
    expect(within(value("Sender")).getByRole("link", { name: addr(0xa1) })).toHaveAttribute("href", `/address/${addr(0xa1)}`);
    expect(value("Quantum Safe account")).toHaveTextContent("Yes");
    expect(value("Signature scheme")).toHaveTextContent("ML-DSA-65 (FIPS 204) Yes");
    expect(value("Signature size")).toHaveTextContent("3,309 bytes");
    expect(value("Operation hash")).toHaveTextContent(hash(0x07));
    expect(value("Checked on chain")).toHaveTextContent("Yes. The account's validator");
    expect(value("Checked on chain")).toHaveTextContent("ML-DSA-65 precompile 0x13");
    expect(within(value("Checked on chain")).getByRole("link", { name: "0x13" })).toHaveAttribute("href", "/contracts?view=precompiles#0x0000000000000000000000000000000000000013");
    expect(within(value("Checked on chain")).getByRole("link", { name: /0x6507/ })).toHaveAttribute("href", `/address/${VALIDATOR}`);
    expect(value("Result")).toHaveTextContent("Succeeded");
  });

  it("says not known yet, never No, in the scheme row of an operation whose account is not counted yet", async () => {
    await open(() => reply(quantumSignature({ quantumSafe: null, bundle: { ...quantumSignature().bundle!, operations: [operation({ quantumAccount: null, scheme: null, quantumSafe: false })] } })));
    const op = within(await screen.findByRole("group", { name: "Operation 1 of 1" }));
    const row = op.getByText("Signature scheme", { selector: "dt" }).nextElementSibling as HTMLElement;
    expect(row.querySelector("[data-quantum-safe]")).toHaveAttribute("data-quantum-safe", "unknown");
    expect(row).not.toHaveTextContent(/\bNo\b/);
    expect(row).toHaveTextContent("not known yet");
  });

  it("says No in the scheme row of an operation of an account counted as not Quantum Safe", async () => {
    await open(() => reply(quantumSignature({ quantumSafe: false, bundle: { ...quantumSignature().bundle!, operations: [operation({ quantumAccount: false, scheme: null, quantumSafe: false, signatureBytes: 65 })] } })));
    const op = within(await screen.findByRole("group", { name: "Operation 1 of 1" }));
    const row = op.getByText("Signature scheme", { selector: "dt" }).nextElementSibling as HTMLElement;
    expect(row.querySelector("[data-quantum-safe]")).toHaveAttribute("data-quantum-safe", "no");
  });

  it("cuts the signature, shows it all on request and copies the whole of it", async () => {
    const user = userEvent.setup();
    await open(() => reply(quantumSignature()));
    const op = within(await screen.findByRole("group", { name: "Operation 1 of 1" }));
    const hex = () => document.querySelector('[data-hex="signature"]') as HTMLElement;
    expect(hex().textContent).toBe(`${SIGNATURE.slice(0, 74)}…`);
    await user.click(op.getByRole("button", { name: /Show all/ }));
    expect(hex().textContent).toBe(SIGNATURE);
    await user.click(op.getByRole("button", { name: /Show less/ }));
    expect(hex().textContent).toBe(`${SIGNATURE.slice(0, 74)}…`);
    const write = vi.spyOn(navigator.clipboard, "writeText").mockResolvedValue();
    await user.click(op.getByRole("button", { name: "Copy the signature" }));
    expect(write).toHaveBeenCalledWith(SIGNATURE);
  });

  it("says an account made by the transaction itself, an operation that failed, and one that left no event", async () => {
    await open(() => reply(quantumSignature({ bundle: { ...quantumSignature().bundle!, operationCount: 2, operations: [
      operation({ createdHere: true, success: false }),
      operation({ index: 1, sender: addr(0xa2), checkedOnChain: false, success: null, userOpHash: null }),
    ] } })));
    const first = within(await screen.findByRole("group", { name: "Operation 1 of 2" })), second = within(screen.getByRole("group", { name: "Operation 2 of 2" }));
    expect(first.getByText("Quantum Safe account", { selector: "dt" }).nextElementSibling).toHaveTextContent("made by this transaction");
    expect(first.getByText("Result", { selector: "dt" }).nextElementSibling).toHaveTextContent("Failed");
    expect(second.getByText("Checked on chain", { selector: "dt" }).nextElementSibling).toHaveTextContent("No. The EntryPoint wrote no event");
    expect(second.getByText("Result", { selector: "dt" }).nextElementSibling).toHaveTextContent("not known");
    expect(second.queryByText("Operation hash", { selector: "dt" })).toBeNull();
  });

  it("does not call an account ordinary before the explorer has counted to its block, and names no scheme for an account that is not one", async () => {
    await open(() => reply(quantumSignature({ quantumSafe: false, bundle: { ...quantumSignature().bundle!, operationCount: 2, operations: [
      operation({ quantumAccount: null, scheme: null, quantumSafe: false }),
      operation({ index: 1, quantumAccount: false, scheme: null, quantumSafe: false, signatureBytes: 65, signature: "0x" + "11".repeat(65), checkedOnChain: true }),
    ] } })));
    const first = within(await screen.findByRole("group", { name: "Operation 1 of 2" })), second = within(screen.getByRole("group", { name: "Operation 2 of 2" }));
    expect(first.getByText("Quantum Safe account", { selector: "dt" }).nextElementSibling).toHaveTextContent("not counted yet");
    expect(second.getByText("Quantum Safe account", { selector: "dt" }).nextElementSibling).toHaveTextContent("No");
    expect(second.getByText("Signature scheme", { selector: "dt" }).nextElementSibling).toHaveTextContent("not known");
    expect(second.getByText("Checked on chain", { selector: "dt" }).nextElementSibling).toHaveTextContent("the account's own validation");
  });

  it("says the validator checked with the ML-DSA-65 precompile only for an ML-DSA-65 signature: an account's operation with another signature size was accepted by another validator", async () => {
    await open(() => reply(quantumSignature({ quantumSafe: false, bundle: { ...quantumSignature().bundle!, operations: [
      operation({ scheme: null, quantumSafe: false, signatureBytes: 65, signature: "0x" + "11".repeat(65), checkedOnChain: true }),
    ] } })));
    const op = within(await screen.findByRole("group", { name: "Operation 1 of 1" }));
    const checked = op.getByText("Checked on chain", { selector: "dt" }).nextElementSibling as HTMLElement;
    expect(checked).toHaveTextContent("the account's own validation has accepted its signature");
    expect(checked).not.toHaveTextContent("ML-DSA-65 precompile");
    expect(within(checked).queryByRole("link", { name: "0x13" })).toBeNull();
  });

  it("says how many operations there are when it lists only the first ones", async () => {
    await open(() => reply(quantumSignature({ bundle: { ...quantumSignature().bundle!, operationCount: 31, truncated: true } })));
    expect(await screen.findByText(/Showing the first 1 of 31 operations/)).toBeInTheDocument();
  });

  it("says that the signature cannot be read when the answer fails", async () => {
    await open(() => reply({ error: "x" }, 502));
    expect(await screen.findByText("The signature cannot be read right now.")).toBeInTheDocument();
  });
});
