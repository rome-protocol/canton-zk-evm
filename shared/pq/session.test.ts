import { afterEach, describe, expect, it } from "vitest";
import { heldKey, holdKey, lockKey, onKeyChange } from "./session.ts";
import { keyFromSeed } from "./signer.ts";

afterEach(() => lockKey());

describe("the held key announces itself", () => {
  const key = keyFromSeed(new Uint8Array(32).fill(9));
  it("tells a listener when a key is held and when it is locked, and stops after unsubscribe", () => {
    const seen: boolean[] = [];
    const off = onKeyChange(() => seen.push(heldKey() !== null));
    holdKey(key);
    lockKey();
    off();
    holdKey(keyFromSeed(new Uint8Array(32).fill(8)));
    expect(seen).toEqual([true, false]);
  });
});
