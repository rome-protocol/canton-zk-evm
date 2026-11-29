import { describe, expect, it } from "vitest";
import { encodeFunctionData, keccak256, parseAbi, toHex } from "viem";
import { agentsOf, decodeForced, freezesOf, recoveriesOf, registryChanges, TOPIC, type EventRow } from "./replay.ts";

const A = (n: number) => "0x" + n.toString(16).padStart(2, "0").repeat(20);
const word = (a: string) => "0x" + a.slice(2).padStart(64, "0");
const num = (n: bigint) => "0x" + n.toString(16).padStart(64, "0");
const flag = (b: boolean) => num(b ? 1n : 0n);
let at = 0;
const ev = (topic0: string, topics: (string | null)[] = [], data = "0x", block = ++at): EventRow => ({ topic0, topic1: topics[0] ?? null, topic2: topics[1] ?? null, topic3: topics[2] ?? null, data, block, logIndex: block, txHash: "0x" + block.toString(16).padStart(64, "0") });

describe("the topics", () => {
  it("are the hashes of the events T-REX 4.1.3 emits (checked against its compiled ABI)", () => {
    const pinned: [string, string][] = [
      ["AgentAdded(address)", "0xf68e73cec97f2d70aa641fb26e87a4383686e2efacb648f2165aeb02ac562ec5"],
      ["AgentRemoved(address)", "0xed9c8ad8d5a0a66898ea49d2956929c93ae2e8bd50281b2ed897c5d1a6737e0b"],
      ["AddressFrozen(address,bool,address)", "0x7fa523c84ab8d7fc5b72f08b9e46dbbf10c39e119a075b3e317002d14bc9f436"],
      ["TokensFrozen(address,uint256)", "0xa065e63c631c86f1b9f66a4a2f63f2093bf1c2168d23290259dbd969e0222a45"],
      ["TokensUnfrozen(address,uint256)", "0x9bed35cb62ad0dba04f9d5bfee4b5bc91443e77da8a65c4c84834c51bb08b0d6"],
      ["RecoverySuccess(address,address,address)", "0xf0c9129a94f30f1caaceb63e44b9811d0a3edf1d6c23757f346093af5553fed0"],
      ["IdentityRegistered(address,address)", "0x6ae73635c50d24a45af6fbd5e016ac4bed179addbc8bf24e04ff0fcc6d33af19"],
      ["IdentityRemoved(address,address)", "0x59d6590e225b81befe259af056324092801080acbb7feab310eb34678871f327"],
    ];
    for (const [signature, hash] of pinned) expect(keccak256(toHex(signature)), signature).toBe(hash);
    expect(Object.values(TOPIC).sort()).toEqual(pinned.map(([, hash]) => hash).sort());
  });
});

describe("agents", () => {
  it("are the ones added and not removed since, in the order they were added", () => {
    const events = [ev(TOPIC.agentAdded, [word(A(1))]), ev(TOPIC.agentAdded, [word(A(2))]), ev(TOPIC.agentRemoved, [word(A(1))]), ev(TOPIC.agentAdded, [word(A(3))]), ev(TOPIC.agentAdded, [word(A(1))])];
    expect(agentsOf(events)).toEqual([A(2), A(3), A(1)]);
  });
});

describe("freezes", () => {
  it("replay a wallet frozen and unfrozen, and the amounts frozen and unfrozen on it", () => {
    const events = [
      ev(TOPIC.addressFrozen, [word(A(1)), flag(true), word(A(9))]),
      ev(TOPIC.addressFrozen, [word(A(2)), flag(true), word(A(9))]),
      ev(TOPIC.addressFrozen, [word(A(2)), flag(false), word(A(9))]),
      ev(TOPIC.tokensFrozen, [word(A(3))], num(100n)),
      ev(TOPIC.tokensFrozen, [word(A(3))], num(50n)),
      ev(TOPIC.tokensUnfrozen, [word(A(3))], num(120n)),
      ev(TOPIC.tokensFrozen, [word(A(4))], num(10n)),
      ev(TOPIC.tokensUnfrozen, [word(A(4))], num(10n)),
    ];
    expect(freezesOf(events)).toEqual([
      { wallet: A(1), frozen: true, partial: "0" },
      { wallet: A(3), frozen: false, partial: "30" },
    ]);
  });
});

describe("recoveries", () => {
  it("are the RecoverySuccess events, newest first, with their transaction", () => {
    const a = ev(TOPIC.recoverySuccess, [word(A(1)), word(A(2)), word(A(3))]), b = ev(TOPIC.recoverySuccess, [word(A(4)), word(A(5)), word(A(6))]);
    expect(recoveriesOf([a, b])).toEqual([
      { block: b.block, txHash: b.txHash, lost: A(4), wallet: A(5), identity: A(6) },
      { block: a.block, txHash: a.txHash, lost: A(1), wallet: A(2), identity: A(3) },
    ]);
  });
});

describe("registry changes", () => {
  it("are the registrations and removals of wallets, newest first, with the identity", () => {
    const a = ev(TOPIC.identityRegistered, [word(A(1)), word(A(7))]), b = ev(TOPIC.identityRemoved, [word(A(1)), word(A(7))]);
    expect(registryChanges([a, b])).toEqual([
      { block: b.block, txHash: b.txHash, wallet: A(1), identity: A(7), kind: "removed" },
      { block: a.block, txHash: a.txHash, wallet: A(1), identity: A(7), kind: "registered" },
    ]);
  });
});

describe("forced transfers", () => {
  const abi = parseAbi(["function forcedTransfer(address,address,uint256) returns (bool)", "function batchForcedTransfer(address[],address[],uint256[])", "function transfer(address,uint256) returns (bool)"]);
  it("decode a call of forcedTransfer", () => {
    const input = encodeFunctionData({ abi, functionName: "forcedTransfer", args: [A(1) as `0x${string}`, A(2) as `0x${string}`, 500n] });
    expect(decodeForced(input)).toEqual([{ from: A(1), to: A(2), amount: "500" }]);
  });
  it("decode a call of batchForcedTransfer into one forced transfer for each entry", () => {
    const input = encodeFunctionData({ abi, functionName: "batchForcedTransfer", args: [[A(1), A(3)] as `0x${string}`[], [A(2), A(4)] as `0x${string}`[], [5n, 6n]] });
    expect(decodeForced(input)).toEqual([{ from: A(1), to: A(2), amount: "5" }, { from: A(3), to: A(4), amount: "6" }]);
  });
  it("decode nothing for any other call, and for input that is cut short", () => {
    expect(decodeForced(encodeFunctionData({ abi, functionName: "transfer", args: [A(1) as `0x${string}`, 1n] }))).toEqual([]);
    expect(decodeForced("0x")).toEqual([]);
    expect(decodeForced(encodeFunctionData({ abi, functionName: "forcedTransfer", args: [A(1) as `0x${string}`, A(2) as `0x${string}`, 500n] }).slice(0, 60))).toEqual([]);
  });
});
