// A fake Ostia node for the Snap's sandbox tests: the few eth_ reads the Snap makes, answered from a state the test controls.
import { createServer } from "node:http";
import { createHash } from "node:crypto";

const SENDER_CREATOR = "0x09ccb880", GET_NONCE = "0x35567e1a", COMPUTE_ADDRESS = "0xeeb6b70b";
export const CREATOR = "0x1111111111111111111111111111111111111111";

export interface FakeNode { state: { nonce: bigint; deployed: Set<string>; estimate: bigint | null; requests: { method: string; params: unknown[] }[] }; close(): Promise<void> }

export function startFakeNode(port: number): Promise<FakeNode> {
  const state: FakeNode["state"] = { nonce: 0n, deployed: new Set(), estimate: null, requests: [] };
  const server = createServer((req, res) => {
    let body = "";
    req.on("data", (c) => (body += c));
    req.on("end", () => {
      const { id, method, params } = JSON.parse(body) as { id: number; method: string; params: any[] };
      state.requests.push({ method, params });
      const reply = (result: unknown) => res.end(JSON.stringify({ jsonrpc: "2.0", id, result }));
      const fail = (message: string) => res.end(JSON.stringify({ jsonrpc: "2.0", id, error: { code: -32000, message } }));
      res.setHeader("content-type", "application/json");
      if (method === "eth_call") {
        const data: string = params[0].data;
        if (data.startsWith(SENDER_CREATOR)) return reply("0x" + CREATOR.slice(2).padStart(64, "0"));
        // A stand-in for the factory's CREATE2: any fixed function of (creator, key) will do here.
        if (data.startsWith(COMPUTE_ADDRESS)) return reply("0x" + createHash("sha256").update(data.slice(10), "hex").digest("hex").slice(24).padStart(64, "0"));
        if (data.startsWith(GET_NONCE)) return reply("0x" + state.nonce.toString(16).padStart(64, "0"));
        return fail("unexpected call");
      }
      if (method === "eth_getCode") return reply(state.deployed.has(String(params[0]).toLowerCase()) ? "0x6080" : "0x");
      if (method === "eth_estimateGas") return state.estimate === null ? fail("execution reverted") : reply("0x" + state.estimate.toString(16));
      return fail("unexpected method " + method);
    });
  });
  return new Promise((resolve) => server.listen(port, "127.0.0.1", () => resolve({ state, close: () => new Promise<void>((r) => server.close(() => r())) })));
}
