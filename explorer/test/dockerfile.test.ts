import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

describe("the explorer's Dockerfile", () => {
  it("T10: copies the page's frame rule into the image the server runs from, where the indexer reads it", () => {
    const dockerfile = readFileSync(resolve(import.meta.dirname, "../Dockerfile"), "utf8");
    const run = dockerfile.slice(dockerfile.indexOf("AS run"));
    expect(run).toContain("COPY explorer/src/pages/txFrames.ts ./src/pages/txFrames.ts");
  });
});
