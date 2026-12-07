// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { createHash as nodeCreateHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import { userEvent } from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { VerifyPanel, formatSize, formatTime, type VerifyPanelProps } from "./VerifyPanel.tsx";
import { ProofNotHeld, type BlockFields, type Verifier } from "./verifier.ts";

afterEach(cleanup);

const VK = "0xdb79" + "11".repeat(28) + "6d3f";
const ROOT = "0xc3f1" + "22".repeat(28) + "1ac4";
const HASH = "0x35f4" + "33".repeat(28) + "bbb7";
const block: BlockFields = { proofHex: "aa", headerHex: "bb", txsHex: "cc" };
const pass = (txCount = 1, hash = HASH.slice(2)) => `ok ${VK.slice(2)} ${ROOT.slice(2)} ${hash} ${"0".repeat(64)} 3 ${"1".repeat(64)} 1700000000 30000000 21000 ${txCount}`;

/** A check that answers with `line`, and the clock it is timed by: each reading is 12 ms after the one before. */
function fakes(line: string, bytes = 166_000) {
  const verify = vi.fn<Verifier>(() => line);
  const load = vi.fn(async () => ({ verify, bytes }));
  let t = 1000;
  const now = () => (t += 12);
  return { verify, load, now };
}

function panel(over: Partial<VerifyPanelProps> & { line?: string } = {}) {
  const { line = pass(), ...props } = over;
  const f = fakes(line);
  const all: VerifyPanelProps = {
    block, blockHash: HASH, pins: { programVK: VK, rootC: ROOT, file: "prover/fixtures/session.txt" }, proving: false,
    moduleUrl: "/verify.wasm", moduleSize: 170_260, load: f.load, now: f.now, ...props,
  };
  const view = render(<VerifyPanel {...all} />);
  return { ...f, ...view, all };
}

describe("not run", () => {
  it("offers Verify, names the pins and the file, says what the download is, and loads nothing yet", () => {
    const { load } = panel();
    expect(screen.getByRole("heading", { name: "Verify this block in your browser" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Verify" })).toBeEnabled();
    // one short line on the card, the rest behind the small i
    expect(screen.getByText("The same check Canton's confirmers ran, on your own machine.")).toBeInTheDocument();
    expect(screen.getByRole("tooltip")).toHaveTextContent("Verify runs the same check again, here, on your own machine");
    expect(screen.getByText("0xdb79…6d3f")).toBeInTheDocument();
    expect(screen.getByText("0xc3f1…1ac4")).toBeInTheDocument();
    expect(screen.getByText("prover/fixtures/session.txt")).toBeInTheDocument();
    expect(screen.getByText(/downloads once, about 170 KB, when you press Verify/)).toBeInTheDocument();
    expect(load).not.toHaveBeenCalled();
  });
  it("keeps the sentence about the download when the page does not know the size, and leaves out only the size", () => {
    panel({ moduleSize: undefined });
    expect(screen.getByText(/The check downloads once when you press Verify\./)).toBeInTheDocument();
    expect(screen.queryByText(/about/)).not.toBeInTheDocument();
  });
});

describe("running", () => {
  it("shows the moment between: the button off and the line that says what is happening", async () => {
    let release: (v: { verify: Verifier; bytes: number }) => void = () => {};
    const load = vi.fn(() => new Promise<{ verify: Verifier; bytes: number }>((r) => { release = r; }));
    panel({ load });
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    expect(screen.getByRole("button", { name: "Checking…" })).toBeDisabled();
    expect(screen.getByText("Running the check in your browser…")).toBeInTheDocument();
    release({ verify: () => pass(), bytes: 1 });
    await screen.findByText("Passed.");
  });
});

describe("passed", () => {
  it("says passed, gives the time measured in the browser and not the download size, and lists what was checked", async () => {
    const { verify } = panel();
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    expect(await screen.findByText("Passed.")).toBeInTheDocument();
    expect(screen.getByText(/Ran in your browser in 12 ms/)).toBeInTheDocument();
    expect(screen.queryByText(/downloaded/)).not.toBeInTheDocument();
    expect(screen.getByText(/the proof verifies under the program key below/)).toBeInTheDocument();
    expect(screen.getByText(/made it \(this explorer's pins, from/)).toBeInTheDocument();
    expect(screen.getByText(/it commits to block hash/)).toHaveTextContent("it commits to block hash 0x35f4…bbb7, which is this block;");
    expect(screen.getByText(/the header and the 1 transaction are that block's/)).toBeInTheDocument();
    expect(screen.getByText(/Not checked here: the Daml legs, the head and gas-cap checks Daml makes, and that Canton committed the block\./)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Run again" })).toBeEnabled();
    expect(verify).toHaveBeenCalledWith(block, { programVK: VK, rootC: ROOT });
  });
  it("words the transaction count for none, one and many", async () => {
    for (const [n, text] of [[0, "the header is that block's, and it holds no transactions."], [2, "the header and the 2 transactions are that block's."]] as const) {
      const { unmount } = panel({ line: pass(n) });
      await userEvent.click(screen.getByRole("button", { name: "Verify" }));
      expect(await screen.findByText(new RegExp(text.replace(/[.]/g, "\\.")))).toBeInTheDocument();
      unmount();
    }
  });
  it("measures only the check, not the download", async () => {
    // The clock moves 12 ms on each reading. The page reads it twice around the check, whatever the download took.
    const f = fakes(pass());
    const slow = vi.fn(async () => { await new Promise((r) => setTimeout(r, 30)); return { verify: f.verify, bytes: 5 }; });
    panel({ load: slow, now: f.now });
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    expect(await screen.findByText(/Ran in your browser in 12 ms/)).toBeInTheDocument();
  });
});

describe("failed", () => {
  it("shows the check's own reason and says where the check stops", async () => {
    panel({ line: "no the proof does not verify" });
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    expect(await screen.findByText("Failed: the proof does not verify.")).toBeInTheDocument();
    expect(screen.getByText(/That is the check's own answer/)).toBeInTheDocument();
    expect(screen.getByText(/Not checked here/)).toBeInTheDocument();
    expect(screen.queryByText("Passed.")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Run again" })).toBeEnabled();
  });
  it("gives the time, and not the size", async () => {
    panel({ line: "no the proof does not verify" });
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    expect(await screen.findByText(/Ran in your browser in 12 ms/)).toBeInTheDocument();
    expect(screen.queryByText(/downloaded/)).not.toBeInTheDocument();
  });
  it("does not pass a proof that commits to another block than this one, and does not call that the check's own answer", async () => {
    panel({ line: pass(1, "99".repeat(32)) });
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    await screen.findByText(/The check passed, but/);
    expect(screen.getByRole("status")).toHaveTextContent("The check passed, but the proof is for block 0x9999…9999, not this block (0x35f4…bbb7).");
    expect(screen.queryByText("Passed.")).not.toBeInTheDocument();
    expect(screen.queryByText(/Failed:/)).not.toBeInTheDocument();
    expect(screen.queryByText(/check's own answer/)).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Run again" })).toBeEnabled();
  });
  it("shows both full hashes for a proof that is for another block", async () => {
    const { container } = panel({ line: pass(1, "99".repeat(32)) });
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    await screen.findByText(/The check passed, but/);
    const facts = container.querySelector(".v-facts")!;
    expect(facts).toHaveTextContent("The proof is for" + "0x" + "99".repeat(32));
    expect(facts).toHaveTextContent("This block is" + HASH.toLowerCase());
    expect(screen.getByText(/Ran in your browser in 12 ms/)).toBeInTheDocument();
  });
  it("compares the hash without regard to case or the 0x", async () => {
    panel({ line: pass(1, HASH.slice(2).toUpperCase()) });
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    expect(await screen.findByText("Passed.")).toBeInTheDocument();
  });
  it("says so when the check could not be loaded, and tries the download again on the next press", async () => {
    const good = fakes(pass());
    const load = vi.fn().mockRejectedValueOnce(new Error("The check could not be downloaded (404).")).mockImplementation(good.load);
    panel({ load });
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    expect(await screen.findByText(/Could not run the check here: The check could not be downloaded \(404\)\./)).toBeInTheDocument();
    expect(screen.queryByText(/That is the check's own answer/)).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByText("Passed.")).toBeInTheDocument();
    expect(load).toHaveBeenCalledTimes(2);
  });
  it("says so when the answer is not in the check's form", async () => {
    panel({ line: "maybe" });
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    expect(await screen.findByText(/Could not run the check here: .*not in its form/)).toBeInTheDocument();
  });
  it("says so when the pins are not hex", async () => {
    panel({ pins: { programVK: "nope", rootC: ROOT, file: "x" }, load: async () => ({ verify: () => { throw new Error("A pin must be 64 hex digits, with or without 0x."); }, bytes: 1 }) });
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    expect(await screen.findByText(/Could not run the check here: A pin must be 64 hex digits/)).toBeInTheDocument();
  });
});

describe("Checking… is drawn before the check runs", () => {
  it("waits for a frame, then a turn of the event loop, before it calls the check", async () => {
    const order: string[] = [];
    vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => { order.push("frame"); setTimeout(() => cb(0), 5); return 1; });
    try {
      const f = fakes(pass());
      const verify = vi.fn<Verifier>((...a) => { order.push("check"); return f.verify(...a); });
      panel({ load: async () => ({ verify, bytes: 1 }) });
      await userEvent.click(screen.getByRole("button", { name: "Verify" }));
      await screen.findByText("Passed.");
      expect(order).toEqual(["frame", "check"]);
    } finally { vi.unstubAllGlobals(); }
  });
});

describe("downloads once", () => {
  it("loads the module on the first press and reuses it for Run again", async () => {
    const { load, verify } = panel();
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    await userEvent.click(await screen.findByRole("button", { name: "Run again" }));
    await screen.findByText("Passed.");
    expect(load).toHaveBeenCalledTimes(1);
    expect(verify).toHaveBeenCalledTimes(2);
  });
});

describe("while the block is being proven", () => {
  it("is greyed: the button is off, nothing loads, and it says why", async () => {
    const { load, container } = panel({ proving: true, block: null });
    const button = screen.getByRole("button", { name: "Verify" });
    expect(button).toBeDisabled();
    expect(screen.getByText("Verify works on the block record, so it opens once this block is final on Canton.")).toBeInTheDocument();
    expect(container.querySelector(".verify")).toHaveClass("muted-card");
    await userEvent.click(button);
    expect(load).not.toHaveBeenCalled();
    expect(screen.queryByText(/downloads once/)).not.toBeInTheDocument();
  });
  it("is greyed even when a record's fields are passed, and wakes when the block becomes final", async () => {
    const f = fakes(pass());
    const props = (proving: boolean): VerifyPanelProps => ({ block, blockHash: HASH, pins: { programVK: VK, rootC: ROOT, file: "f" }, proving, moduleUrl: "/v.wasm", load: f.load, now: f.now });
    const { rerender } = render(<VerifyPanel {...props(true)} />);
    expect(screen.getByRole("button", { name: "Verify" })).toBeDisabled();
    rerender(<VerifyPanel {...props(false)} />);
    expect(screen.getByRole("button", { name: "Verify" })).toBeEnabled();
  });
});

describe("another block", () => {
  it("goes back to not run, and a late answer for the old block is dropped", async () => {
    let release: (v: { verify: Verifier; bytes: number }) => void = () => {};
    const load = vi.fn(() => new Promise<{ verify: Verifier; bytes: number }>((r) => { release = r; }));
    const { rerender, all } = panel({ load });
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    rerender(<VerifyPanel {...all} blockHash={"0x" + "77".repeat(32)} />);
    expect(screen.getByRole("button", { name: "Verify" })).toBeEnabled();
    release({ verify: () => pass(), bytes: 1 });
    await new Promise((r) => setTimeout(r, 20));
    expect(screen.queryByText("Passed.")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Verify" })).toBeEnabled();
  });
});

describe("formatTime and formatSize", () => {
  it("give milliseconds under a second, then seconds", () => {
    expect(formatTime(0.2)).toBe("under 1 ms");
    expect(formatTime(12.4)).toBe("12 ms");
    expect(formatTime(999.4)).toBe("999 ms");
    expect(formatTime(1250)).toBe("1.3 s");
  });
  it("give kilobytes, then megabytes", () => {
    expect(formatSize(170_260)).toBe("170 KB");
    expect(formatSize(400)).toBe("1 KB");
    expect(formatSize(2_450_000)).toBe("2.5 MB");
  });
});

// The built module, from the explorer's CI job (VERIFY_WASM is the path of the .wasm file): the panel, with its own loader, fetching the real file.
// The page's fetch is answered with the file's bytes. This runs in Node's WebAssembly, in a jsdom page; a browser test is not part of this.
describe.skipIf(!process.env.VERIFY_WASM)("the panel with the built module", () => {
  const fixture = (path: string) => readFileSync(resolve(import.meta.dirname, "../../..", path));
  const wasm = process.env.VERIFY_WASM ? readFileSync(process.env.VERIFY_WASM) : Buffer.alloc(0);
  const other = JSON.parse(fixture("sidecar/tests/fixtures/block.json").toString()) as { header: string; txs: string };
  // The server's own reader of this file cannot load in a page-like environment, so the two lines are read here.
  const line = (key: string) => new RegExp(`^${key}=(.*)$`, "m").exec(fixture("prover/fixtures/session.txt").toString())![1]!.trim();
  const pins = { programVK: line("programVK"), rootC: line("rootC"), file: "prover/fixtures/session.txt", zisk: "1.4.0" };

  it("downloads the file, runs the check on a block that is not the proof's, and shows the check's own reason, the time and the size", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => new Response(wasm, { headers: { "content-type": "application/wasm" } })));
    try {
      render(<VerifyPanel block={{ proofHex: fixture("prover/fixtures/wrapped-proof.hex").toString().trim(), headerHex: other.header, txsHex: other.txs }} blockHash={HASH}
        pins={pins} proving={false} moduleUrl="/verify.wasm" />);
      await userEvent.click(screen.getByRole("button", { name: "Verify" }));
      await waitFor(() => expect(screen.getByText("Failed: the header does not hash to the proven block hash.")).toBeInTheDocument(), { timeout: 10_000 });
      expect(screen.getByText(/Ran in your browser in/)).toBeInTheDocument();
      expect(screen.queryByText(/downloaded/)).not.toBeInTheDocument();
    } finally { vi.unstubAllGlobals(); }
  });
});

describe("a block proven with the STARK", () => {
  const SHA = "ab".repeat(32);
  const PROOF = new Uint8Array([1, 2, 3, 4]);
  const starkBlock: BlockFields = { proofHex: "", proofSha256: SHA, headerHex: "bb", txsHex: "cc" };
  const pins = { programVK: VK, rootC: ROOT, file: "pins.txt", zisk: "1.4.0", kind: "stark" as const, keys: [{ programVK: VK, rootC: ROOT, zisk: "1.4.0", kind: "stark" as const, fromBlock: 5, untilBlock: null }] };
  /** A module whose key-list check answers `line`, and what it was asked. */
  function stark(line: string) {
    const withKeys = vi.fn((_k: unknown, _p: Uint8Array | null, _l: string) => line);
    const verify: Verifier = Object.assign(vi.fn(() => "no the PLONK check must not run"), { withKeys });
    return { verify, withKeys, load: vi.fn(async () => ({ verify, bytes: 200_000 })) };
  }

  it("tells what the press will download: the module and the block's proof, by the hash the record holds, before anything is fetched", () => {
    const { load, verify } = stark(pass());
    const fetchProof = vi.fn(async () => PROOF);
    panel({ block: starkBlock, pins, load, fetchProof });
    expect(screen.getByText(/with the block's proof \(about 400 KB\), which is fetched by the hash the record holds and checked against it/)).toBeInTheDocument();
    expect(load).not.toHaveBeenCalled();
    expect(fetchProof).not.toHaveBeenCalled();
    expect(verify).not.toHaveBeenCalled();
  });

  it("downloads the proof by its hash, shows that step, and on a pass says the proof is the one the record names", async () => {
    const m = stark(pass());
    let release: (b: Uint8Array) => void = () => {};
    const fetchProof = vi.fn(() => new Promise<Uint8Array>((r) => { release = r; }));
    // The hash is worked out in the browser: a real SHA-256, so the stand-in proof's own hash is the record's.
    const { createHash } = await import("node:crypto");
    const hash = createHash("sha256").update(PROOF).digest("hex");
    panel({ block: { ...starkBlock, proofSha256: hash }, pins, load: m.load, fetchProof });
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    expect(await screen.findByText("Downloading the block's proof…")).toBeInTheDocument();
    expect(fetchProof).toHaveBeenCalledWith(hash);
    release(PROOF);
    expect(await screen.findByText("Passed.")).toBeInTheDocument();
    expect(screen.getByText(/the proof you downloaded is the one the record names: its SHA-256, worked out here, is/)).toBeInTheDocument();
    expect(m.withKeys).toHaveBeenCalledTimes(1);
    expect(m.withKeys.mock.calls[0]![1]).toEqual(PROOF);
    expect(m.withKeys.mock.calls[0]![2]).toBe("bb,cc");
    expect(m.verify).not.toHaveBeenCalled();
  });

  it("fails with the check's own reason when the downloaded proof is not the one the record's hash names, and never runs the check", async () => {
    const m = stark(pass());
    panel({ block: starkBlock, pins, load: m.load, fetchProof: async () => PROOF }); // SHA is not the hash of PROOF
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    expect(await screen.findByText(/Failed: the proof does not match its hash\./)).toBeInTheDocument();
    expect(m.withKeys).not.toHaveBeenCalled();
  });

  it("shows the check's refusal of a proof, and says when the proof could not be downloaded", async () => {
    const { createHash } = await import("node:crypto");
    const hash = createHash("sha256").update(PROOF).digest("hex");
    const refused = stark("no the proof does not verify");
    panel({ block: { ...starkBlock, proofSha256: hash }, pins, load: refused.load, fetchProof: async () => PROOF });
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    expect(await screen.findByText(/Failed: the proof does not verify\./)).toBeInTheDocument();
    cleanup();
    const down = stark(pass());
    panel({ block: { ...starkBlock, proofSha256: hash }, pins, load: down.load, fetchProof: async () => { throw new Error("The explorer does not hold this block's proof."); } });
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    expect(await screen.findByText(/Could not run the check here: The explorer does not hold this block's proof\./)).toBeInTheDocument();
    expect(down.withKeys).not.toHaveBeenCalled();
  });

  it("refuses a PLONK proof for a block of the STARK range with the check's own refusal, and a STARK's hash for a PLONK range without a download", async () => {
    const plonkInStark = stark("no a PLONK proof is not accepted for a block in a STARK range");
    panel({ block: { proofHex: "aa", headerHex: "bb", txsHex: "cc" }, pins, load: plonkInStark.load });
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    expect(await screen.findByText(/Failed: a PLONK proof is not accepted for a block in a STARK range\./)).toBeInTheDocument();
    expect(plonkInStark.withKeys.mock.calls[0]![1]).toBeNull();
    expect(plonkInStark.withKeys.mock.calls[0]![2]).toBe("aa,bb,cc");
    cleanup();
    const fetchProof = vi.fn(async () => PROOF);
    const plain = stark(pass());
    panel({ block: starkBlock, pins: { ...pins, kind: "plonk" as const }, load: plain.load, fetchProof });
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    expect(await screen.findByText(/Failed: a plain proof is not accepted for a block in a PLONK range\./)).toBeInTheDocument();
    expect(fetchProof).not.toHaveBeenCalled();
  });

  it("loads the STARK module for a block of a STARK range and the PLONK module for any other, and never both for one block", async () => {
    const m = stark(pass());
    panel({ block: starkBlock, pins, load: m.load, fetchProof: async () => PROOF });
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    await screen.findByText(/Failed|Passed|Could not/);
    expect(m.load.mock.calls).toEqual([["stark"]]);
    cleanup();
    const f = fakes(pass());
    panel({ load: f.load, now: f.now });
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    await screen.findByText("Passed.");
    expect(f.load.mock.calls).toEqual([["plonk"]]);
  });

  it("downloads the file of the module it needs: the STARK file for a STARK range, the PLONK file otherwise", async () => {
    const urls: string[] = [];
    vi.stubGlobal("fetch", vi.fn(async (url: string) => { urls.push(url); return new Response("no", { status: 404 }); }));
    try {
      panel({ block: starkBlock, pins, load: undefined, moduleUrl: "/plonk.wasm", starkModuleUrl: "/stark.wasm" });
      await userEvent.click(screen.getByRole("button", { name: "Verify" }));
      await screen.findByText(/could not be downloaded \(404\)/);
      cleanup();
      panel({ load: undefined, moduleUrl: "/plonk.wasm", starkModuleUrl: "/stark.wasm" });
      await userEvent.click(screen.getByRole("button", { name: "Verify" }));
      await waitFor(() => expect(urls).toHaveLength(2));
      expect(urls).toEqual(["/stark.wasm", "/plonk.wasm"]);
    } finally { vi.unstubAllGlobals(); }
  });

  it("leaves a PLONK block's card as it was: no proof download is announced and the PLONK check runs", async () => {
    const f = fakes(pass());
    const fetchProof = vi.fn(async () => PROOF);
    panel({ load: f.load, now: f.now, fetchProof });
    expect(screen.queryByText(/with the block's proof/)).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    await screen.findByText("Passed.");
    expect(screen.queryByText(/the proof you downloaded/)).not.toBeInTheDocument();
    expect(f.verify).toHaveBeenCalledTimes(1);
    expect(fetchProof).not.toHaveBeenCalled();
  });
});

describe("a block covered by a checkpoint", () => {
  const SHA = "ab".repeat(32);
  const FOLD = "0x" + "33".repeat(32);
  const PROOF = new Uint8Array([1, 2, 3, 4]);
  const hash = nodeCreateHash("sha256").update(PROOF).digest("hex");
  const starkBlock: BlockFields = { proofHex: "", proofSha256: hash, headerHex: "bb", txsHex: "cc" };
  const pins = { programVK: VK, rootC: ROOT, file: "pins.txt", zisk: "1.4.0", kind: "stark" as const, keys: [{ programVK: VK, rootC: ROOT, zisk: "1.4.0", kind: "stark" as const, fromBlock: 5, untilBlock: null }] };
  const ref = { first: 10, last: 12, count: 3, recordTime: "2026-12-07T10:00:00.000Z", contractId: "00cp", programVK: VK, rootC: ROOT, foldRoot: FOLD, proofBytes: 370_000 };
  const cp = { ...ref, proof: "f0".repeat(8), hashes: ["0x" + "aa".repeat(32), HASH, "0x" + "cc".repeat(32)] };
  const okFold = `ok ${VK.slice(2)} ${ROOT.slice(2)} ${FOLD.slice(2)} 10 3`;
  /** A module that passes the block (verify3 through the key list) and answers the fold with `fold`. */
  function module(fold: string, block = pass()) {
    const withKeys = vi.fn((_k: unknown, _p: Uint8Array | null, _l: string) => block);
    const foldCall = vi.fn((_p: unknown, _r: string, _proof: Uint8Array, _l: string) => fold);
    const verify: Verifier = Object.assign(vi.fn(() => "no"), { withKeys, fold: foldCall });
    return { verify, withKeys, fold: foldCall, load: vi.fn(async () => ({ verify, bytes: 5_000_000 })) };
  }
  const press = async () => userEvent.click(screen.getByRole("button", { name: "Verify" }));
  const open = (m: ReturnType<typeof module>, over: Partial<VerifyPanelProps> = {}) => {
    const fetchCheckpoint = vi.fn(async () => cp);
    const view = panel({ block: starkBlock, pins, load: m.load, fetchProof: async () => PROOF, checkpoint: { ref, foldRoot: FOLD }, fetchCheckpoint, ...over });
    return { ...view, fetchCheckpoint };
  };

  it("says before the press that the covering checkpoint's folded proof comes with the block's", () => {
    open(module(okFold));
    expect(screen.getByText(/and the checkpoint's folded proof \(about 370 KB\)/)).toBeInTheDocument();
  });

  it("after the block passes, downloads the checkpoint, runs the fold check under the pins' leaf keys and the pinned fold key, and says the folded proof covers this block's hash", async () => {
    const m = module(okFold);
    const { fetchCheckpoint } = open(m);
    await press();
    expect(await screen.findByText("Passed.")).toBeInTheDocument();
    expect(fetchCheckpoint).toHaveBeenCalledWith(10);
    expect(m.fold).toHaveBeenCalledTimes(1);
    const [leaf, root, proof, line] = m.fold.mock.calls[0]!;
    expect(leaf).toMatchObject({ programVK: VK, rootC: ROOT, zisk: "1.4.0", kind: "stark" });
    expect(root).toBe(FOLD);
    expect([...(proof as Uint8Array)]).toEqual(Array(8).fill(0xf0));
    expect(line).toBe(`10,3,${"aa".repeat(32)}${HASH.slice(2)}${"cc".repeat(32)}`);
    expect(screen.getByText(/The checkpoint of blocks 10 to 12 covers this block/)).toBeInTheDocument();
    expect(screen.getByText(/one folded proof verifies under the fold key/)).toBeInTheDocument();
  });

  it("shows the fold check's refusal beside the block's pass, in the check's own words", async () => {
    const m = module("no the folded proof's count is not the number of blocks");
    open(m);
    await press();
    expect(await screen.findByText("Passed.")).toBeInTheDocument();
    expect(await screen.findByText(/The checkpoint's check failed: the folded proof's count is not the number of blocks/)).toBeInTheDocument();
  });

  it("does not take a checkpoint whose window does not hold this block's hash, or an answer for another window", async () => {
    const m = module(okFold);
    open(m, { fetchCheckpoint: async () => ({ ...cp, hashes: cp.hashes.map(() => "0x" + "dd".repeat(32)) }) });
    await press();
    expect(await screen.findByText(/The checkpoint's check failed: this block's hash is not among the hashes of its window/)).toBeInTheDocument();
    expect(m.fold).not.toHaveBeenCalled();
    cleanup();
    const other = module(`ok ${VK.slice(2)} ${ROOT.slice(2)} ${FOLD.slice(2)} 11 3`);
    open(other);
    await press();
    expect(await screen.findByText(/The checkpoint's check failed: the check answered for another window/)).toBeInTheDocument();
  });

  it("refuses a record folded under other keys than the pins' without running the module, and does not fetch for a block whose own check failed", async () => {
    const m = module(okFold);
    open(m, { fetchCheckpoint: async () => ({ ...cp, foldRoot: "0x" + "00".repeat(32) }) });
    await press();
    expect(await screen.findByText(/The checkpoint's check failed: the checkpoint was folded under keys that are not this explorer's pins/)).toBeInTheDocument();
    expect(m.fold).not.toHaveBeenCalled();
    cleanup();
    const bad = module(okFold, "no the proof does not verify");
    const { fetchCheckpoint } = open(bad);
    await press();
    expect(await screen.findByText(/Failed: the proof does not verify/)).toBeInTheDocument();
    expect(fetchCheckpoint).not.toHaveBeenCalled();
    expect(bad.fold).not.toHaveBeenCalled();
  });

  it("says the checkpoint is not checked here when the pins name no fold key for it, and fetches nothing", async () => {
    const m = module(okFold);
    const { fetchCheckpoint } = open(m, { checkpoint: { ref, foldRoot: null } });
    await press();
    expect(await screen.findByText("Passed.")).toBeInTheDocument();
    expect(screen.getByText(/This explorer's pins have no fold key for these blocks, so the checkpoint is not checked here/)).toBeInTheDocument();
    expect(fetchCheckpoint).not.toHaveBeenCalled();
  });

  it("keeps the block's pass and says so when the checkpoint cannot be downloaded", async () => {
    const m = module(okFold);
    open(m, { fetchCheckpoint: async () => { throw new Error("the checkpoint could not be downloaded (502)"); } });
    await press();
    expect(await screen.findByText("Passed.")).toBeInTheDocument();
    expect(screen.getByText(/The checkpoint could not be checked: the checkpoint could not be downloaded \(502\)/)).toBeInTheDocument();
  });

  it("shows the step of the checkpoint's download while it runs", async () => {
    const m = module(okFold);
    let release: (c: typeof cp) => void = () => {};
    open(m, { fetchCheckpoint: () => new Promise<typeof cp>((r) => { release = r; }) });
    await press();
    expect(await screen.findByText("Downloading the checkpoint…")).toBeInTheDocument();
    release(cp);
    expect(await screen.findByText(/covers this block/)).toBeInTheDocument();
  });

  it("keeps a press made before the block's detail arrived, and checks the checkpoint that came in while it ran", async () => {
    const m = module(okFold);
    let release: (v: { verify: Verifier; bytes: number }) => void = () => {};
    const load = vi.fn(() => new Promise<{ verify: Verifier; bytes: number }>((r) => { release = r; }));
    const { rerender, all, fetchCheckpoint } = open(m, { checkpoint: undefined, load });
    await press();
    expect(screen.getByRole("button", { name: "Checking…" })).toBeDisabled();
    // The detail arrives with the checkpoint while the check is going: the press is not reset.
    rerender(<VerifyPanel {...all} checkpoint={{ ref, foldRoot: FOLD }} />);
    expect(screen.getByRole("button", { name: "Checking…" })).toBeDisabled();
    release({ verify: m.verify, bytes: 1 });
    expect(await screen.findByText("Passed.")).toBeInTheDocument();
    expect(await screen.findByText(/The checkpoint of blocks 10 to 12 covers this block/)).toBeInTheDocument();
    expect(fetchCheckpoint).toHaveBeenCalledWith(10);
  });

  it("keeps a pass when a checkpoint lands after it, and says a new run would check the checkpoint", async () => {
    const m = module(okFold);
    const { rerender, all, fetchCheckpoint } = open(m, { checkpoint: null });
    await press();
    expect(await screen.findByText("Passed.")).toBeInTheDocument();
    rerender(<VerifyPanel {...all} checkpoint={{ ref, foldRoot: FOLD }} />);
    expect(screen.getByText("Passed.")).toBeInTheDocument();
    expect(screen.getByText(/A checkpoint now covers this block/)).toBeInTheDocument();
    expect(fetchCheckpoint).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "Run again" }));
    expect(await screen.findByText(/The checkpoint of blocks 10 to 12 covers this block/)).toBeInTheDocument();
    expect(screen.queryByText(/A checkpoint now covers this block/)).not.toBeInTheDocument();
  });

  it("is as it was for a block no checkpoint covers", async () => {
    const m = module(okFold);
    open(m, { checkpoint: null });
    expect(screen.queryByText(/checkpoint/)).not.toBeInTheDocument();
    await press();
    expect(await screen.findByText("Passed.")).toBeInTheDocument();
    expect(screen.queryByText(/checkpoint/i)).not.toBeInTheDocument();
    expect(m.fold).not.toHaveBeenCalled();
  });
});

describe("a STARK block whose proof the public archive does not hold yet", () => {
  const SHA = "ab".repeat(32);
  const PROOF = new Uint8Array([1, 2, 3, 4]);
  const hash = nodeCreateHash("sha256").update(PROOF).digest("hex");
  const starkBlock: BlockFields = { proofHex: "", proofSha256: hash, headerHex: "bb", txsHex: "cc" };
  const pins = { programVK: VK, rootC: ROOT, file: "pins.txt", zisk: "1.4.0", kind: "stark" as const, keys: [{ programVK: VK, rootC: ROOT, zisk: "1.4.0", kind: "stark" as const, fromBlock: 5, untilBlock: null }] };
  const NOW = Date.parse("2026-12-08T12:00:00.000Z");
  const clock = () => NOW;
  const minutesAgo = (m: number) => new Date(NOW - m * 60_000).toISOString();
  const stark = () => {
    const withKeys = vi.fn((_k: unknown, _p: Uint8Array | null, _l: string) => pass());
    const verify: Verifier = Object.assign(vi.fn(() => "no the PLONK check must not run"), { withKeys });
    return { withKeys, load: vi.fn(async () => ({ verify, bytes: 200_000 })) };
  };
  const SOON = "This block's proof is not in the public archive yet. Proofs reach it a few minutes after the block is final, so try again shortly.";

  it("says the proof is on its way for a block that became final minutes ago, as no fault, and the check does not run", async () => {
    const m = stark();
    const fetchProof = vi.fn(async () => { throw new ProofNotHeld(); });
    const { container } = panel({ block: starkBlock, pins, load: m.load, fetchProof, finalAt: minutesAgo(11), clock, proofRoute: true });
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    expect(await screen.findByText(SOON)).toBeInTheDocument();
    expect(screen.queryByText(/Could not run the check here/)).not.toBeInTheDocument();
    expect(container.querySelector(".v-fail")).toBeNull();
    expect(container.querySelector(".bad-res")).toBeNull();
    expect(screen.getByRole("button", { name: "Try again" })).toBeEnabled();
    expect(m.withKeys).not.toHaveBeenCalled();
  });

  it("Try again fetches the proof again, and a proof that has arrived passes", async () => {
    const m = stark();
    const fetchProof = vi.fn<(h: string) => Promise<Uint8Array>>()
      .mockRejectedValueOnce(new ProofNotHeld())
      .mockResolvedValueOnce(PROOF);
    panel({ block: starkBlock, pins, load: m.load, fetchProof, finalAt: minutesAgo(5), clock, proofRoute: true });
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    await screen.findByText(SOON);
    expect(fetchProof).toHaveBeenCalledTimes(1);
    await userEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByText("Passed.")).toBeInTheDocument();
    expect(fetchProof).toHaveBeenCalledTimes(2);
    expect(fetchProof).toHaveBeenLastCalledWith(hash);
    expect(m.load).toHaveBeenCalledTimes(1); // the module is not downloaded again
    expect(screen.queryByText(SOON)).not.toBeInTheDocument();
  });

  it("Try again that finds the proof still missing says so again", async () => {
    const fetchProof = vi.fn(async () => { throw new ProofNotHeld(); });
    panel({ block: starkBlock, pins, load: stark().load, fetchProof, finalAt: minutesAgo(5), clock, proofRoute: true });
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    await screen.findByText(SOON);
    await userEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(fetchProof).toHaveBeenCalledTimes(2));
    expect(await screen.findByText(SOON)).toBeInTheDocument();
  });

  it("keeps a clear 'the archive does not hold it' message for a block that has been final for over an hour, with no promise of a wait", async () => {
    const m = stark();
    const fetchProof = vi.fn(async () => { throw new ProofNotHeld(); });
    const { container } = panel({ block: starkBlock, pins, load: m.load, fetchProof, finalAt: minutesAgo(61), clock, proofRoute: true });
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    expect(await screen.findByText(/The public archive does not hold this block's proof\. This block has been final for over an hour, so this is a gap in the archive, not a delay\./)).toBeInTheDocument();
    expect(screen.queryByText(/try again shortly/)).not.toBeInTheDocument();
    expect(container.querySelector(".v-fail")).not.toBeNull();
    expect(m.withKeys).not.toHaveBeenCalled();
  });

  it("does not promise a short wait when the page does not know the block's final time", async () => {
    const fetchProof = vi.fn(async () => { throw new ProofNotHeld(); });
    panel({ block: starkBlock, pins, load: stark().load, fetchProof, clock, proofRoute: true });
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    expect(await screen.findByText(/not in the public archive yet\..*if this block is new, try again shortly/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Try again" })).toBeInTheDocument();
  });

  it("on an explorer that does not serve proofs, a 404 is the plain failure and not an archive delay or gap", async () => {
    for (const minutes of [5, 120]) {
      cleanup();
      const m = stark();
      const fetchProof = vi.fn(async () => { throw new ProofNotHeld(); });
      const { container } = panel({ block: starkBlock, pins, load: m.load, fetchProof, finalAt: minutesAgo(minutes), clock, proofRoute: false });
      await userEvent.click(screen.getByRole("button", { name: "Verify" }));
      expect(await screen.findByText(/Could not run the check here: The explorer does not hold this block's proof\./)).toBeInTheDocument();
      expect(screen.queryByText(/public archive/)).not.toBeInTheDocument();
      expect(screen.queryByText(/try again shortly/)).not.toBeInTheDocument();
      expect(container.textContent).not.toMatch(/Nothing is wrong/);
      expect(m.withKeys).not.toHaveBeenCalled();
    }
  });

  it("leaves every other failure of the download as it was", async () => {
    const fetchProof = vi.fn(async () => { throw new Error("The proof could not be downloaded (502)."); });
    panel({ block: starkBlock, pins, load: stark().load, fetchProof, finalAt: minutesAgo(5), clock, proofRoute: true });
    await userEvent.click(screen.getByRole("button", { name: "Verify" }));
    expect(await screen.findByText(/Could not run the check here: The proof could not be downloaded \(502\)\./)).toBeInTheDocument();
    expect(screen.queryByText(/try again shortly/)).not.toBeInTheDocument();
  });
});
