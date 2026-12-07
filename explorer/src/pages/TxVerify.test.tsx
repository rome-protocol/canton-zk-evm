// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { cleanup, render, screen } from "@testing-library/react";
import { userEvent } from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { TxVerify } from "./TxVerify.tsx";
import type { Verifier } from "../verify/verifier.ts";

// Block 7777 is proven with the STARK: its record holds the SHA-256 of the proof bytes [1, 2, 3, 4] and no proof; the others hold a PLONK proof.
vi.mock("../api.ts", async (orig) => {
  const { createHash } = await import("node:crypto");
  const starkSha = createHash("sha256").update(new Uint8Array([1, 2, 3, 4])).digest("hex");
  return {
    ...(await orig<typeof import("../api.ts")>()),
    getBlockRecord: async (n: number) => ({ number: n, hash: "0x00", contractId: "c", header: "bb", txs: "cc", proof: n === 7777 ? null : "aa", proofSha256: n === 7777 ? starkSha : null }),
  };
});
afterEach(cleanup);

const AA = "0x" + "aa".repeat(32), CD = "0x" + "cd".repeat(32);
const pins = { programVK: CD, rootC: CD, file: "p.txt", keys: [{ fromBlock: 0, programVK: AA, rootC: AA, zisk: "1.3.1" }, { fromBlock: 500, programVK: CD, rootC: CD, zisk: "1.3.2" }] };

// The program switch to ZisK 1.4.0: key B (1.3.2) for the blocks before the switch block, key C (1.4.0) from it.
const BB = "0x" + "bb".repeat(32), CC = "0x" + "cc".repeat(32);
const switchPins = { programVK: CC, rootC: CC, file: "p.txt", keys: [{ fromBlock: 0, programVK: BB, rootC: BB, zisk: "1.3.2" }, { fromBlock: 1000, programVK: CC, rootC: CC, zisk: "1.4.0" }] };

describe("Verify across the switch to ZisK 1.4.0", () => {
  it.each([[999, BB, "1.3.2"], [1000, CC, "1.4.0"], [1001, CC, "1.4.0"]])("hands the check the key and the ZisK release for block %i", async (number, key, zisk) => {
    const verify = vi.fn<Verifier>(() => "fail the proof does not verify");
    render(<TxVerify number={number} blockHash="0x00" pins={switchPins} final proofBytes={1344} load={async () => ({ verify, bytes: 1 })} />);
    await userEvent.click(screen.getByRole("button", { name: new RegExp(`Verify block ${number}`) }));
    await vi.waitFor(() => expect(verify).toHaveBeenCalled());
    expect(verify.mock.calls[0]![1]).toEqual({ programVK: key, rootC: key, zisk });
  });
});

describe("Verify on a transaction's page picks the module the block's range needs", () => {
  it("loads the PLONK module for a block that is not in a STARK range, and the STARK module for one that is", async () => {
    const withStark = { programVK: CC, rootC: CC, file: "p.txt", keys: [{ fromBlock: 0, programVK: BB, rootC: BB, zisk: "1.3.2", kind: "plonk" as const }, { fromBlock: 7000, programVK: CC, rootC: CC, zisk: "1.4.0", kind: "stark" as const }] };
    for (const [number, module] of [[499, "plonk"], [7777, "stark"]] as const) {
      const verify = Object.assign(vi.fn<Verifier>(() => "no the proof does not verify"), { withKeys: vi.fn(() => "no the proof does not verify") });
      const load = vi.fn(async () => ({ verify, bytes: 1 }));
      vi.stubGlobal("fetch", vi.fn(async () => new Response(new Uint8Array([1, 2, 3, 4]))));
      try {
        render(<TxVerify number={number} blockHash="0x00" pins={withStark} final proofBytes={null} load={load} />);
        await userEvent.click(screen.getByRole("button", { name: new RegExp(`Verify block ${number}`) }));
        await vi.waitFor(() => expect(load).toHaveBeenCalled());
        expect(load.mock.calls).toEqual([[module]]);
      } finally { vi.unstubAllGlobals(); cleanup(); }
    }
  });
});

describe("Verify on a transaction's page with more than one program key", () => {
  it.each([[499, AA, "1.3.1"], [500, CD, "1.3.2"]])("hands the check the key and the ZisK release for block %i", async (number, key, zisk) => {
    const verify = vi.fn<Verifier>(() => "fail the proof does not verify");
    render(<TxVerify number={number} blockHash="0x00" pins={pins} final proofBytes={1344} load={async () => ({ verify, bytes: 1 })} />);
    await userEvent.click(screen.getByRole("button", { name: new RegExp(`Verify block ${number}`) }));
    await vi.waitFor(() => expect(verify).toHaveBeenCalled());
    expect(verify.mock.calls[0]![1]).toEqual({ programVK: key, rootC: key, zisk });
  });
});

describe("Verify on a transaction's page for a block proven with the STARK", () => {
  const stark = { programVK: CC, rootC: CC, file: "p.txt", keys: [{ fromBlock: 0, programVK: BB, rootC: BB, zisk: "1.3.2", kind: "plonk" as const }, { fromBlock: 7000, programVK: CC, rootC: CC, zisk: "1.4.0", kind: "stark" as const }] };
  const mod = (line: string) => {
    const withKeys = vi.fn((_k: unknown, _p: Uint8Array | null, _l: string) => line);
    const verify: Verifier = Object.assign(vi.fn(() => "no the PLONK check must not run"), { withKeys });
    return { verify, withKeys };
  };
  const pass = `ok ${CC.slice(2)} ${CC.slice(2)} ${"00".repeat(32)} ${"11".repeat(32)} 7777 ${"22".repeat(32)} 1 2 3 0`;

  it("reads the record, downloads the proof by its hash, checks its SHA-256 and gives the module the proof and the ranges around the block", async () => {
    const m = mod(pass);
    const fetcher = vi.fn(async () => new Response(new Uint8Array([1, 2, 3, 4])));
    vi.stubGlobal("fetch", fetcher);
    try {
      render(<TxVerify number={7777} blockHash={"0x" + "00".repeat(32)} pins={stark} final proofBytes={null} load={async () => ({ verify: m.verify, bytes: 1 })} />);
      await userEvent.click(screen.getByRole("button", { name: /Verify block 7777/ }));
      expect(await screen.findByText(/Passed\./)).toBeInTheDocument();
      expect(fetcher).toHaveBeenCalledTimes(1);
      expect(String((fetcher.mock.calls[0] as unknown[])[0])).toMatch(/^\/api\/proof\/[0-9a-f]{64}$/);
      const [keys, proof, line] = m.withKeys.mock.calls[0]!;
      expect(proof).toEqual(new Uint8Array([1, 2, 3, 4]));
      expect(line).toBe("bb,cc");
      expect((keys as { kind: string; fromBlock: number }[]).map((k) => [k.kind, k.fromBlock])).toEqual([["plonk", 0], ["stark", 7000]]);
      expect(m.verify).not.toHaveBeenCalled();
    } finally { vi.unstubAllGlobals(); }
  });

  it("fails when the proof that comes is not the one the record's hash names, and says when it cannot be downloaded", async () => {
    const m = mod(pass);
    vi.stubGlobal("fetch", vi.fn(async () => new Response(new Uint8Array([9, 9, 9]))));
    try {
      render(<TxVerify number={7777} blockHash="0x00" pins={stark} final proofBytes={null} load={async () => ({ verify: m.verify, bytes: 1 })} />);
      await userEvent.click(screen.getByRole("button", { name: /Verify block 7777/ }));
      expect(await screen.findByText(/Failed: the proof does not match its hash\./)).toBeInTheDocument();
      expect(m.withKeys).not.toHaveBeenCalled();
    } finally { vi.unstubAllGlobals(); }
    cleanup();
    vi.stubGlobal("fetch", vi.fn(async () => new Response("no", { status: 502 })));
    try {
      render(<TxVerify number={7777} blockHash="0x00" pins={stark} final proofBytes={null} load={async () => ({ verify: m.verify, bytes: 1 })} />);
      await userEvent.click(screen.getByRole("button", { name: /Verify block 7777/ }));
      expect(await screen.findByText(/Could not run the check here: The proof could not be downloaded \(502\)\./)).toBeInTheDocument();
    } finally { vi.unstubAllGlobals(); }
  });

  it("refuses a STARK's hash for a block of the PLONK range, with no download", async () => {
    const fetcher = vi.fn();
    vi.stubGlobal("fetch", fetcher);
    try {
      render(<TxVerify number={7777} blockHash="0x00" pins={{ ...stark, keys: [{ ...stark.keys[0]!, fromBlock: 0 }] }} final proofBytes={null} load={async () => ({ verify: mod(pass).verify, bytes: 1 })} />);
      await userEvent.click(screen.getByRole("button", { name: /Verify block 7777/ }));
      expect(await screen.findByText(/Failed: a plain proof is not accepted for a block in a PLONK range\./)).toBeInTheDocument();
      expect(fetcher).not.toHaveBeenCalled();
    } finally { vi.unstubAllGlobals(); }
  });
});

describe("Verify on a transaction's page when the archive does not hold the proof", () => {
  const stark = { programVK: CC, rootC: CC, file: "p.txt", keys: [{ fromBlock: 0, programVK: CC, rootC: CC, zisk: "1.4.0", kind: "stark" as const }] };
  const NOW = Date.parse("2026-12-08T12:00:00.000Z");
  const clock = () => NOW;
  const run = async (finalAt: string | null, proofRoute = true) => {
    const verify = Object.assign(vi.fn<Verifier>(() => "no x"), { withKeys: vi.fn(() => "no x") });
    const fetchMock = vi.fn(async () => new Response(JSON.stringify({ error: "No proof is held for that hash." }), { status: 404 }));
    vi.stubGlobal("fetch", fetchMock);
    render(<TxVerify number={7777} blockHash="0x00" pins={stark} final proofBytes={null} load={async () => ({ verify, bytes: 1 })} finalAt={finalAt} clock={clock} proofRoute={proofRoute} />);
    await userEvent.click(screen.getByRole("button", { name: /Verify block 7777/ }));
    return { fetchMock, verify };
  };
  afterEach(() => vi.unstubAllGlobals());

  it("says the proof is on its way for a recent block, offers Try again, and fetches again when it is pressed", async () => {
    const { fetchMock } = await run(new Date(NOW - 4 * 60_000).toISOString());
    expect(await screen.findByText(/This block's proof is not in the public archive yet\. Proofs reach it a few minutes after the block is final, so try again shortly\./)).toBeInTheDocument();
    expect(screen.queryByText(/Could not run the check here/)).not.toBeInTheDocument();
    expect(fetchMock).toHaveBeenCalledTimes(1);
    await userEvent.click(screen.getByRole("button", { name: /Try again/ }));
    await vi.waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(2));
  });

  it("says the archive does not hold it for a block that has been final for over an hour", async () => {
    await run(new Date(NOW - 2 * 3_600_000).toISOString());
    expect(await screen.findByText(/The public archive does not hold this block's proof\./)).toBeInTheDocument();
    expect(screen.queryByText(/try again shortly/)).not.toBeInTheDocument();
  });

  it("on an explorer that does not serve proofs, a 404 is the plain failure and not an archive delay or gap", async () => {
    await run(new Date(NOW - 4 * 60_000).toISOString(), false);
    expect(await screen.findByText(/The explorer does not hold this block's proof\./)).toBeInTheDocument();
    expect(screen.queryByText(/public archive/)).not.toBeInTheDocument();
    expect(screen.queryByText(/try again shortly/)).not.toBeInTheDocument();
  });
});
